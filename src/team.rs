use crate::{
    release::{self, atomic},
    service::Service,
    store::{self, id, *},
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{self, Ed25519KeyPair, KeyPair},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
mod network;
fn protect(input: &[u8], seal: bool) -> Result<Vec<u8>> {
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    ensure!(input.len() <= 16 * 1024 * 1024, "设备记录过大");
    let data = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr() as _,
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let null = std::ptr::null();
        let blank = std::ptr::null_mut();
        let ok = if seal {
            CryptProtectData(
                &data,
                std::ptr::null(),
                null,
                blank,
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                std::ptr::null_mut(),
                null,
                blank,
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        ensure!(ok != 0, "当前用户无法访问设备身份");
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| anyhow::anyhow!("系统随机源不可用"))?;
    Ok(b)
}
fn verify_signature(peer: &str, body: &[u8], sig: &str) -> Result<()> {
    signature::UnparsedPublicKey::new(&signature::ED25519, B64.decode(peer)?)
        .verify(body, &B64.decode(sig)?)
        .map_err(|_| anyhow::anyhow!("设备签名无效"))
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Grant {
    team: String,
    by: String,
    kind: String,
    key: String,
    parents: Vec<String>,
    nonce: String,
    signature: String,
}
impl Grant {
    fn payload(&self) -> Vec<u8> {
        serde_json::to_vec(&(
            "tongye-rust-auth/1",
            &self.team,
            &self.by,
            &self.kind,
            &self.key,
            &self.parents,
            &self.nonce,
        ))
        .unwrap()
    }
}
#[derive(Serialize, Deserialize, Clone, Default)]
struct Trust {
    team: String,
    founder: String,
    events: BTreeMap<String, Grant>,
}
#[derive(Default, Clone)]
struct Members {
    keys: HashSet<String>,
    banned: HashSet<String>,
    generation: u64,
    epoch: String,
}
impl Trust {
    fn members(&self) -> Result<Members> {
        ensure!(self.events.len() <= 4096, "成员记录过多");
        let mut members = Members::default();
        members.keys.insert(self.founder.clone());
        let mut done = HashSet::new();
        let mut chosen = (0, String::new());
        while done.len() < self.events.len() {
            let n = done.len();
            for (hash, r) in &self.events {
                if done.contains(hash) || !r.parents.iter().all(|p| done.contains(p)) {
                    continue;
                }
                ensure!(
                    r.team == self.team
                        && *hash == sha256(r.signature.as_bytes())
                        && B64.decode(&r.key)?.len() == 32,
                    "授权范围无效"
                );
                verify_signature(&r.by, &r.payload(), &r.signature)?;
                let signed_by_founder = r.by == self.founder;
                let mut ok = signed_by_founder;
                for p in &r.parents {
                    let parent = &self.events[p];
                    if parent.key == r.by && parent.kind == "add" {
                        ok = true;
                    }
                    ensure!(
                        parent.kind != "revoke" || parent.key != r.by,
                        "已撤销签发者"
                    );
                }
                ensure!(ok, "未授权签发者");
                match r.kind.as_str() {
                    "add" => {
                        members.keys.insert(r.key.clone());
                    }
                    "revoke" => {
                        ensure!(r.key != r.by, "不能撤销自己");
                        members.banned.insert(r.key.clone());
                    }
                    "rotate" => {}
                    _ => bail!("无效授权事件"),
                }
                if r.kind != "add" {
                    members.generation += 1;
                    let depth = r
                        .parents
                        .iter()
                        .filter(|p| self.events[*p].kind != "add")
                        .count();
                    chosen = chosen.max((depth, hash.clone()));
                }
                done.insert(hash.clone());
            }
            ensure!(n < done.len(), "授权依赖不完整");
        }
        members.epoch = chosen.1;
        members.keys.retain(|k| !members.banned.contains(k));
        Ok(members)
    }
    fn extend(&mut self, other: &Trust) -> Result<Members> {
        ensure!(
            self.team == other.team && self.founder == other.founder,
            "团队根身份不符"
        );
        let mut next = self.clone();
        next.events.extend(other.events.clone());
        let m = next.members()?;
        *self = next;
        Ok(m)
    }
}
#[derive(Serialize, Deserialize, Clone)]
struct Identity {
    private: Vec<u8>,
    enabled: bool,
    trust: Option<Trust>,
    #[serde(default)]
    names: HashMap<String, String>,
    cert: Vec<u8>,
    tlskey: Vec<u8>,
    issued: i64,
    epoch_key: Vec<u8>,
    epoch: String,
}
impl Identity {
    fn create() -> Result<Self> {
        let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| anyhow::anyhow!("设备密钥生成失败"))?;
        let mut s = Self {
            names: Default::default(),
            private: key.as_ref().into(),
            enabled: false,
            trust: None,
            cert: vec![],
            tlskey: vec![],
            issued: 0,
            epoch_key: vec![],
            epoch: String::new(),
        };
        s.renew()?;
        Ok(s)
    }
    fn renew(&mut self) -> Result<()> {
        let tls = if self.tlskey.is_empty() {
            rcgen::KeyPair::generate()?
        } else {
            rcgen::KeyPair::try_from(self.tlskey.as_slice())?
        };
        let mut params = rcgen::CertificateParams::new(vec!["peer.tongye.invalid".into()])?;
        params.not_before = time::OffsetDateTime::now_utc() - time::Duration::minutes(10);
        params.not_after = time::OffsetDateTime::now_utc() + time::Duration::days(365);
        let cert = params.self_signed(&tls)?;
        self.cert = cert.der().to_vec();
        self.tlskey = tls.serialize_der();
        self.issued = seconds();
        Ok(())
    }
    fn signing(&self) -> Result<Ed25519KeyPair> {
        Ed25519KeyPair::from_pkcs8(&self.private).map_err(|_| anyhow::anyhow!("设备密钥损坏"))
    }
    fn public(&self) -> String {
        B64.encode(self.signing().unwrap().public_key().as_ref())
    }
    fn grant(&mut self, kind: &str, key: &str) -> Result<()> {
        let by = self.public();
        let signer = self.signing()?;
        let trust = self.trust.as_mut().context("尚未加入团队")?;
        let m = trust.members()?;
        ensure!(m.keys.contains(&by), "本机授权已失效");
        ensure!(!m.banned.contains(key), "凭据已经撤销");
        if kind == "revoke" {
            ensure!(by != key && m.keys.contains(key), "撤销目标无效");
        }
        let mut r = Grant {
            by,
            key: key.into(),
            team: trust.team.clone(),
            kind: kind.into(),
            nonce: id(),
            parents: trust.events.keys().cloned().collect(),
            signature: String::new(),
        };
        r.signature = B64.encode(signer.sign(&r.payload()).as_ref());
        let hash = sha256(r.signature.as_bytes());
        trust.events.insert(hash, r);
        if kind != "add" {
            self.epoch = trust.members()?.epoch;
            self.epoch_key = random::<32>()?.to_vec();
        }
        Ok(())
    }
}
type Notify = Arc<dyn Fn(Option<Arc<Board>>, V) + Send + Sync>;
pub struct Node {
    root: PathBuf,
    identity: Identity,
    pub space: Option<Service>,
    invite: Option<(String, i64)>,
    joining: Option<(String, i64)>,
    seen: HashMap<String, i64>,
    downloading: Arc<Mutex<HashSet<PathBuf>>>,
    serving: HashMap<String, usize>,
    notify: Notify,
    last: String,
    pub update: Update,
}
#[derive(Default)]
pub struct Update {
    pub info: V,
    pub path: Option<PathBuf>,
    pub fetch: bool,
    pub seen: String,
}
pub type Shared = Arc<Mutex<Node>>;
impl Node {
    pub fn load(root: &Path, notify: Notify) -> Result<Shared> {
        let file = root.join("device.bin");
        plain(&file)?;
        let mut identity: Identity = if file.is_file() {
            serde_json::from_slice(&protect(&fs::read(file)?, false)?)?
        } else {
            Identity::create()?
        };
        identity.signing()?;
        if identity.issued + 335 * 86400 < seconds() {
            identity.renew()?;
        }
        let mut node = Self {
            root: root.into(),
            identity,
            space: None,
            invite: None,
            joining: None,
            seen: HashMap::new(),
            downloading: Default::default(),
            serving: Default::default(),
            notify,
            last: String::new(),
            update: Update::default(),
        };
        if node.root.join("leave.json").exists() {
            if let Err(e) = node.cleanup() {
                node.last = format!("团队清理未完成，重试后才能重新加入。{e}");
                node.identity.enabled = false;
            }
        } else if let Some(t) = &node.identity.trust {
            let id = t.team.clone();
            let mut store = Store::open(&node.root.join("teams").join(&id))?;
            store.enable_team(&id, None)?;
            node.space = Some(Service::new(store));
        }
        node.persist()?;
        let shared = Arc::new(Mutex::new(node));
        Ok(shared)
    }
    pub fn profile(&mut self, name: &str) -> Result<()> {
        let own = self.identity.public();
        self.member(&own, name)?;
        self.refresh_members();
        Ok(())
    }
    fn member(&mut self, key: &str, name: &str) -> Result<bool> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
            return Ok(false);
        }
        if self.identity.names.get(key).is_some_and(|v| v == name) {
            return Ok(false);
        }
        self.identity.names.insert(key.into(), name.into());
        self.persist()?;
        Ok(true)
    }
    fn refresh_members(&mut self) {
        let Ok(m) = self.active() else {
            return;
        };
        let own = self.identity.public();
        let mut members = m
            .keys
            .iter()
            .map(|key| {
                (
                    key.clone(),
                    self.identity.names.get(key).cloned().unwrap_or_else(|| {
                        if *key == own {
                            "我".into()
                        } else {
                            "成员".into()
                        }
                    }),
                )
            })
            .collect::<Vec<_>>();
        members.sort_by_key(|(k, name)| (k != &own, name.clone(), k.clone()));
        if let Some(s) = &mut self.space {
            let settings = &mut s.store.board.settings;
            if let Some(name) = self.identity.names.get(&own) {
                settings.name.clone_from(name);
            }
            settings.members = members;
        }
    }
    fn persist(&self) -> Result<()> {
        atomic(
            &self.root.join("device.bin"),
            &protect(&serde_json::to_vec(&self.identity)?, true)?,
        )
    }
    fn active(&self) -> Result<Members> {
        let m = self
            .identity
            .trust
            .as_ref()
            .context("未加入团队")?
            .members()?;
        ensure!(m.keys.contains(&self.identity.public()), "本机已被撤销");
        Ok(m)
    }
    pub fn allowed(&self) -> Result<()> {
        self.active()?;
        ensure!(!self.root.join("leave.json").exists(), "退出清理未完成");
        Ok(())
    }
    pub fn status(&self) -> V {
        let own = self.identity.public();
        let trust = self.identity.trust.as_ref();
        let m = trust.and_then(|t| t.members().ok()).unwrap_or_default();
        let list=m.keys.iter().map(|k|json!({"key":k,"name":self.identity.names.get(k),"local":*k==own,"online":*k==own||self.seen.get(k).is_some_and(|at|*at+65>seconds())})).collect::<Vec<_>>();
        json!({"ready":true,"hasTeam":trust.is_some(),"certificateExpiry":self.identity.issued+365*86400,"authorized":m.keys.contains(&own),"enabled":self.identity.enabled,"joined":self.space.is_some()&&m.keys.contains(&own),"teamId":trust.map(|t|&t.team),"deviceKey":own,"keyGeneration":m.generation,"members":list,"joining":self.joining.is_some(),"message":self.last,"teamCleanup":self.root.join("leave.json").exists(),"updates":self.update.info})
    }
    pub fn emit(&self, body: bool) {
        (self.notify)(
            if body {
                self.space.as_ref().map(|s| Arc::new(s.store.board.clone()))
            } else {
                None
            },
            self.status(),
        );
    }
    fn adopt(&mut self, trust: Trust, doc: Option<&[u8]>) -> Result<()> {
        ensure!(
            self.identity.trust.is_none() && !self.root.join("leave.json").exists(),
            "请先退出已有团队"
        );
        ensure!(
            uuid::Uuid::parse_str(&trust.team).is_ok()
                && trust.members()?.keys.contains(&self.identity.public()),
            "未获得团队授权"
        );
        let dir = self.root.join("teams").join(&trust.team);
        let mut s = Store::open(&dir)?;
        s.enable_team(&trust.team, doc)?;
        self.identity.trust = Some(trust);
        self.persist()?;
        self.space = Some(Service::new(s));
        self.refresh_members();
        self.joining = None;
        self.emit(true);
        Ok(())
    }
    fn cleanup(&mut self) -> Result<()> {
        let manifest = self.root.join("leave.json");
        plain(&manifest)?;
        let v: V = serde_json::from_slice(&fs::read(&manifest)?)?;
        ensure!(
            self.downloading.lock().unwrap().is_empty(),
            "正在中止文件传输，请稍后重试清理"
        );
        let key = v["team"].as_str().context("清理清单损坏")?;
        ensure!(uuid::Uuid::parse_str(key).is_ok(), "团队编号错误");
        let dir = self.root.join("teams").join(key);
        plain(&dir)?;
        if let Some(path) = v["external"].as_str() {
            let ext = Path::new(path);
            store::check_storage(ext, key)?;
            for f in v["refs"].as_array().context("缺少附件清单")? {
                let hash = f.as_str().context("附件记录错误")?;
                ensure!(
                    hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
                    "无效摘要"
                );
                let p = ext.join(hash);
                plain(&p)?;
                if p.exists() {
                    fs::remove_file(p)?;
                }
            }
        }
        if dir.exists() {
            let marker = dir.join("tongye-rust.json");
            plain(&marker)?;
            ensure!(
                fs::read(marker)? == br#"{"product":"tongye-rust","schema":1}"#,
                "无法识别团队目录"
            );
            clean_team(&dir, &v)?;
        }
        let me = self.identity.public();
        self.identity.names.retain(|k, _| k == &me);
        self.identity.trust = None;
        self.identity.epoch_key.clear();
        self.identity.epoch.clear();
        self.seen.clear();
        self.persist()?;
        fs::remove_file(manifest)?;
        Ok(())
    }
    pub fn command(&mut self, name: &str, a: &V) -> Result<V> {
        let me = self.identity.public();
        if name != "team.retry_cleanup" {
            ensure!(!self.root.join("leave.json").exists(), "请先重试团队清理");
        }
        match name {
            "team.set_enabled" => {
                self.identity.enabled = a["enabled"] == true;
                if !self.identity.enabled {
                    self.invite = None;
                    self.joining = None;
                    self.seen.clear();
                }
            }
            "team.invite" => {
                ensure!(self.identity.enabled, "请开启局域网");
                if self.identity.trust.is_none() {
                    let t = Trust {
                        team: id(),
                        founder: me.clone(),
                        events: Default::default(),
                    };
                    self.adopt(t, None)?;
                    self.identity.grant("rotate", &me)?;
                }
                self.allowed()?;
                let token = format!(
                    "{}.{}",
                    &sha256(me.as_bytes())[..24],
                    B64.encode(random::<16>()?)
                );
                self.invite = Some((token, seconds() + 600));
            }
            "team.invitation" => {
                self.allowed()?;
                let (code, expires) = self
                    .invite
                    .as_ref()
                    .filter(|(_, at)| *at > seconds())
                    .context("没有有效邀请")?;
                return Ok(json!({"code":code,"expires":expires}));
            }
            "team.join" => {
                ensure!(
                    self.identity.enabled && self.space.is_none(),
                    "请开启局域网并退出原团队"
                );
                let code = a["code"].as_str().context("缺少邀请码")?.trim();
                ensure!(
                    code.split_once('.').is_some_and(
                        |(a, b)| a.len() == 24 && B64.decode(b).is_ok_and(|v| v.len() == 16)
                    ),
                    "邀请码格式错误"
                );
                self.joining = Some((code.into(), seconds() + 600));
            }
            "team.cancel_join" => self.joining = None,
            "team.renew_certificate" => self.identity.renew()?,
            "team.revoke" => {
                ensure!(a["confirm"] == true, "未确认");
                self.identity
                    .grant("revoke", a["key"].as_str().context("成员编号")?)?;
                self.invite = None;
            }
            "team.rotate_key" => {
                ensure!(
                    a["confirm"] == true && a["generation"] == self.active()?.generation,
                    "团队代次已变化"
                );
                self.identity.grant("rotate", &me)?;
                self.invite = None;
            }
            "team.leave" => {
                let s = self.space.as_ref().context("未加入团队")?;
                ensure!(
                    a["teamId"] == s.store.board.settings.space && a["confirmDelete"] == true,
                    "未明确确认当前团队"
                );
                let info = json!({"team":a["teamId"],"external":s.store.board.settings.storage,"refs":s.store.board.refs().into_keys().collect::<Vec<_>>(),"views":s.store.board.tasks.iter().flat_map(|t|t.files.iter().chain(&t.trashed)).flat_map(|f|std::iter::once((&f.sha,&f.name)).chain(f.history.iter().map(|h|(&h.sha,&f.name)))).collect::<Vec<_>>(),"working":s.store.board.tasks.iter().flat_map(|t|t.files.iter().chain(&t.trashed)).map(|f|(&f.id,&f.name)).collect::<Vec<_>>()});
                atomic(&self.root.join("leave.json"), &serde_json::to_vec(&info)?)?;
                self.space = None;
                self.invite = None;
                self.joining = None;
                self.identity.enabled = false;
                if let Err(e) = self.cleanup() {
                    self.last = format!("团队清理未完成，等待重试。{e}");
                    self.emit(true);
                    return Err(e);
                }
            }
            "team.retry_cleanup" => self.cleanup()?,
            "updates.fetch" => {
                ensure!(self.update.info["noticeId"].is_string(), "未发现可信更新");
                ensure!(
                    matches!(
                        self.update.info["state"].as_str(),
                        Some("available" | "failed")
                    ),
                    "更新已在获取或已就绪"
                );
                self.update.fetch = true;
                self.update.info["state"] = json!("pending");
            }
            "updates.acknowledge" => {
                ensure!(self.update.info["noticeId"] == a["noticeId"], "通知已变化");
                self.update.seen = a["noticeId"].as_str().unwrap().into();
                self.update.info["acknowledged"] = json!(true);
            }
            "updates.install" => {
                self.install_update(a)?;
            }
            _ => bail!("未知团队操作"),
        }
        self.persist()?;
        self.last.clear();
        self.refresh_members();
        self.emit(matches!(name, "team.revoke" | "team.invite"));
        Ok(self.status())
    }
    fn install_update(&self, a: &V) -> Result<()> {
        let path = self.update.path.as_ref().context("请先完成更新下载")?;
        let bytes = fs::read(path)?;
        let digest = sha256(&bytes);
        ensure!(
            self.update.info["noticeId"] == a["noticeId"]
                && a["confirmInstall"] == true
                && a["noticeId"] == digest,
            "更新通知不匹配"
        );
        let key = release::trust()?;
        let pkg = release::unpack(&bytes, &key)?;
        let target = self.root.parent().context("安装目录不可用")?;
        ensure!(
            release::newer(
                &pkg.signed.manifest.version,
                &release::current(target, &key)?.manifest.version
            ),
            "无效更新版本"
        );
        let token = id();
        atomic(
            &self.root.join(format!("permit-{token}")),
            &serde_json::to_vec(&json!({"digest":digest,"expires":seconds()+90}))?,
        )?;
        std::process::Command::new(path)
            .arg(format!("--permit={token}"))
            .arg(format!("--target={}", target.display()))
            .spawn()?;
        Ok(())
    }
}
fn clean_team(root: &Path, v: &V) -> Result<()> {
    let remove = |path: PathBuf| -> Result<()> {
        plain(&path)?;
        if path.exists() {
            fs::remove_file(&path).with_context(|| format!("无法清理 {}", path.display()))?;
        }
        Ok(())
    };
    for h in v["refs"].as_array().context("缺少附件清单")? {
        let hash = h.as_str().context("附件编号错误")?;
        ensure!(
            hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
            "无效摘要"
        );
        let file = root.join("attachments").join(hash);
        remove(file.with_extension("part"))?;
        remove(file)?;
    }
    for folder in ["working", "views"] {
        if let Some(rows) = v[folder].as_array() {
            for pair in rows {
                let (key, name): (String, String) = serde_json::from_value(pair.clone())?;
                let valid = if folder == "working" {
                    uuid::Uuid::parse_str(&key).is_ok()
                } else {
                    key.len() == 64 && key.bytes().all(|v| v.is_ascii_hexdigit())
                };
                ensure!(
                    valid
                        && !name.contains(['/', '\\', ':'])
                        && !matches!(name.as_str(), "." | ".."),
                    "工作副本编号错误"
                );
                let dir = root.join(folder).join(key);
                remove(dir.join(name))?;
                let _ = fs::remove_dir(dir);
            }
        }
    }
    for k in [
        "personal.sqlite-wal",
        "personal.sqlite-shm",
        "personal.sqlite-journal",
        "personal.sqlite",
        "session.lock",
        "tongye-rust.json",
    ] {
        remove(root.join(k))?;
    }
    for k in ["attachments", "working", "views"] {
        let _ = fs::remove_dir(root.join(k));
    }
    let _ = fs::remove_dir(root);
    Ok(())
}
pub struct Network(pub Arc<AtomicBool>);
impl Network {
    pub fn start(shared: Shared) -> Self {
        let flag = Arc::new(AtomicBool::new(false));
        network::start(shared, flag.clone());
        Self(flag)
    }
}
impl Drop for Network {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
