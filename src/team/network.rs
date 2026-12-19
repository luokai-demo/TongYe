use super::*;
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    server::WebPkiClientVerifier,
};
use std::{
    io::{Read, Seek, SeekFrom, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    thread,
    time::{Duration, Instant},
};
const FRAME: usize = 32 * 1024 * 1024;
const MAX: usize = 96 * 1024 * 1024;
const BLOCK: usize = 256 * 1024;
#[derive(Serialize, Deserialize, Clone)]
struct Hello {
    version: u8,
    round: u64,
    key: String,
    cert: String,
    sig: String,
    port: u16,
    team: String,
}
impl Hello {
    fn new(i: &Identity, port: u16) -> Result<Self> {
        let mut h = Self {
            version: 2,
            round: u64::from_le_bytes(random()?),
            key: i.public(),
            cert: B64.encode(&i.cert),
            sig: String::new(),
            port,
            team: i
                .trust
                .as_ref()
                .map_or_else(String::new, |t| t.team.clone()),
        };
        h.sig = B64.encode(i.signing()?.sign(&h.payload()).as_ref());
        Ok(h)
    }
    fn payload(&self) -> Vec<u8> {
        serde_json::to_vec(&(
            "tongye-rust/2",
            self.version,
            self.round,
            &self.key,
            &self.cert,
            self.port,
            &self.team,
        ))
        .unwrap()
    }
    fn roots(&self) -> Result<RootCertStore> {
        ensure!(
            self.version == 2 && self.cert.len() < 3500 && self.key.len() < 64,
            "无法识别的团队协议"
        );
        verify_signature(&self.key, &self.payload(), &self.sig)?;
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(B64.decode(&self.cert)?))?;
        Ok(roots)
    }
}
fn send(stream: &mut impl Write, v: &impl Serialize) -> Result<()> {
    let body = serde_json::to_vec(v)?;
    ensure!(body.len() <= MAX, "同步消息过大");
    for (index, chunk) in body.chunks(FRAME).enumerate() {
        let more = if (index + 1) * FRAME < body.len() {
            1u32 << 31
        } else {
            0
        };
        stream.write_all(&(chunk.len() as u32 | more).to_be_bytes())?;
        stream.write_all(chunk)?;
    }
    stream.flush()?;
    Ok(())
}
fn read<T: serde::de::DeserializeOwned>(stream: &mut impl Read, limit: usize) -> Result<T> {
    let mut bytes = Vec::new();
    loop {
        let mut head = [0u8; 4];
        stream.read_exact(&mut head)?;
        let n = u32::from_be_bytes(head);
        let more = (n >> 31) != 0;
        let size = (n & 0x7fff_ffff) as usize;
        ensure!(
            size > 0 && size <= FRAME && (!more || size == FRAME) && bytes.len() + size <= limit,
            "消息超限"
        );
        let at = bytes.len();
        bytes.resize(at + size, 0);
        stream.read_exact(&mut bytes[at..])?;
        if !more {
            break;
        }
    }
    Ok(serde_json::from_slice(&bytes)?)
}
fn configure(stream: &TcpStream) -> Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    stream.set_write_timeout(Some(Duration::from_secs(8)))?;
    Ok(())
}
#[derive(Clone, Serialize, Deserialize)]
struct Offer {
    signed: release::Signed,
    digest: String,
    size: u64,
}
fn offered(root: &Path) -> Option<(Offer, PathBuf)> {
    let parent = root.parent()?;
    let key = release::trust().ok()?;
    let signed = release::current(parent, &key).ok()?;
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(Offer, PathBuf)>>> =
        std::sync::OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().ok()?;
    let path = parent
        .join("versions")
        .join(format!("{}.setup", signed.manifest.version));
    plain(&path).ok()?;
    if let Some((ref data, ref source)) = *cache
        && *source == path
        && data.signed.manifest.version == signed.manifest.version
    {
        return cache.clone();
    }
    let b = fs::read(&path).ok()?;
    release::unpack(&b, &key).ok()?;
    *cache = Some((
        Offer {
            signed,
            digest: sha256(&b),
            size: b.len() as u64,
        },
        path,
    ));
    cache.clone()
}
fn scoped(n: &Node, peer: &str) -> Result<Members> {
    ensure!(n.identity.enabled, "局域网已关闭");
    let auth = n.active()?;
    ensure!(auth.keys.contains(peer), "未授权的设备");
    Ok(auth)
}
fn authorize(n: &mut Node, peer: &str, claim: &V) -> Result<()> {
    ensure!(n.identity.enabled, "局域网已关闭");
    n.allowed()?;
    if let Some(code) = claim["code"].as_str() {
        let (active, expires) = n.invite.as_ref().context("未开放邀请")?;
        ensure!(
            expires > &seconds() && code == active && !n.active()?.keys.contains(peer),
            "无效邀请"
        );
        n.identity.grant("add", peer)?;
        n.invite = None;
        n.persist()?;
    } else {
        let trust: Trust = serde_json::from_value(claim["trust"].clone())?;
        let existing = n.identity.trust.as_ref().context("无团队")?;
        ensure!(
            trust.founder == existing.founder
                && trust.team == existing.team
                && trust.members()?.keys.contains(peer),
            "未授权"
        );
        let mut updated = existing.clone();
        let m = updated.extend(&trust)?;
        ensure!(m.keys.contains(peer), "已撤销");
        if updated.events.len() != existing.events.len() {
            n.identity.trust = Some(updated);
            n.persist()?;
        }
    }
    scoped(n, peer)?;
    Ok(())
}
struct Serving<'a>(&'a Shared, &'a str);
impl<'a> Serving<'a> {
    fn start(node: &'a Shared, peer: &'a str) -> Result<Self> {
        let mut n = node.lock().unwrap();
        let count = n.serving.entry(peer.to_owned()).or_default();
        ensure!(*count < 2, "该成员的同步通道已满");
        *count += 1;
        Ok(Self(node, peer))
    }
}
impl Drop for Serving<'_> {
    fn drop(&mut self) {
        let mut n = self.0.lock().unwrap();
        if let Some(count) = n.serving.get_mut(self.1) {
            *count -= 1;
            if *count == 0 {
                n.serving.remove(self.1);
            }
        }
    }
}
fn serve(mut sock: TcpStream, node: &Shared) -> Result<()> {
    configure(&sock)?;
    let client: Hello = read(&mut sock, 4096)?;
    let identity = {
        let n = node.lock().unwrap();
        ensure!(n.identity.enabled, "未启用");
        n.identity.clone()
    };
    let verifier = WebPkiClientVerifier::builder(Arc::new(client.roots()?)).build()?;
    let config = ServerConfig::builder()
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![identity.cert.into()],
            PrivatePkcs8KeyDer::from(identity.tlskey).into(),
        )?;
    let mut tls = StreamOwned::new(ServerConnection::new(Arc::new(config))?, sock);
    let mut claim: V = read(&mut tls, 4 * 1024 * 1024)?;
    let history: Vec<String> = serde_json::from_value(claim["history"].take())?;
    let peer = &client.key;
    let _channel = Serving::start(node, peer)?;
    let (response, offer, epoch) = {
        let mut n = node.lock().unwrap();
        authorize(&mut n, peer, &claim)?;
        let member = n.member(peer, claim["name"].as_str().unwrap_or_default())?;
        n.refresh_members();
        if member {
            n.emit(true);
        }
        let m = n.active()?;
        if claim["epoch"] == m.epoch && n.identity.epoch == m.epoch && !m.epoch.is_empty() {
            let tag = B64.decode(claim["proof"].as_str().context("需要当前代次的密钥证明")?)?;
            let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &n.identity.epoch_key);
            ring::hmac::verify(&key, &client.payload(), &tag)
                .map_err(|_| anyhow::anyhow!("团队密钥不一致"))?;
        }
        let svc = n.space.as_ref().context("未加载空间")?;
        let offer = offered(&n.root);
        let response = json!({"name":svc.store.board.settings.name,"history":svc.store.history(),"trust":n.identity.trust,"epoch":n.identity.epoch,"secret":B64.encode(&n.identity.epoch_key),"doc":B64.encode(svc.store.changes_for(&history)?),"offer":offer.as_ref().map(|v|&v.0)});
        (response, offer, m.epoch)
    };
    send(&mut tls, &response)?;
    let (history, payload): (Vec<String>, String) = read(&mut tls, MAX)?;
    {
        let mut n = node.lock().unwrap();
        ensure!(scoped(&n, peer)?.epoch == epoch, "代次已改变");
        let changed = !payload.is_empty()
            && n.space.as_mut().context("已退出团队")?.store.sync_doc(
                &B64.decode(payload)?,
                &history,
                peer,
                &epoch,
            )?;
        n.seen.insert(peer.clone(), seconds());
        n.emit(changed);
    }
    loop {
        let req: V = read(&mut tls, 512)?;
        if req.is_null() {
            break;
        }
        let key = req["hash"].as_str().context("摘要无效")?;
        let offset = req["offset"].as_u64().context("偏移无效")?;
        let source = {
            let n = node.lock().unwrap();
            ensure!(scoped(&n, peer)?.epoch == epoch, "成员权限已变化");
            let store = &n.space.as_ref().context("已退出团队")?.store;
            if req["update"] == true {
                let (offer, path) = offer.as_ref().context("没有可用安装源")?;
                ensure!(offer.digest == key, "安装源已变化");
                path.clone()
            } else {
                ensure!(store.board.refs().contains_key(key), "未引用的内容");
                store.board.blobs(&store.root).join(key)
            }
        };
        plain(&source)?;
        if !source.is_file() {
            send(&mut tls, &V::Null)?;
            continue;
        }
        let mut file = fs::File::open(&source)?;
        ensure!(offset <= file.metadata()?.len(), "请求偏移越界");
        file.seek(SeekFrom::Start(offset))?;
        let mut chunk = Vec::new();
        file.take(BLOCK as u64).read_to_end(&mut chunk)?;
        send(
            &mut tls,
            &json!({"offset":offset,"bytes":B64.encode(chunk)}),
        )?;
    }
    Ok(())
}
struct Transfer {
    active: Arc<Mutex<HashSet<PathBuf>>>,
    file: PathBuf,
}
impl Transfer {
    fn start(node: &Shared, file: &Path) -> Option<Self> {
        let n = node.lock().unwrap();
        if !n.identity.enabled {
            return None;
        }
        let active = n.downloading.clone();
        let mut slots = active.lock().unwrap();
        if slots.len() >= 2 || !slots.insert(file.to_owned()) {
            return None;
        }
        drop(slots);
        Some(Self {
            active,
            file: file.to_owned(),
        })
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.active.lock().unwrap().remove(&self.file);
    }
}
fn receive(
    stream: &mut (impl Read + Write),
    node: &Shared,
    peer: &str,
    hash: &str,
    size: u64,
    dest: &Path,
    update: bool,
) -> Result<()> {
    ensure!(
        hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
        "摘要不合法"
    );
    plain(dest)?;
    if dest.exists() && store::verify(dest, hash, size).is_ok() {
        return Ok(());
    }
    let Some(_slot) = Transfer::start(node, dest) else {
        ensure!(!update, "已有文件传输中，等待下次同步");
        return Ok(());
    };
    fs::create_dir_all(dest.parent().unwrap())?;
    let temp = dest.with_extension("part");
    plain(&temp)?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&temp)?;
    file.try_lock().context("其他成员正在传输同一内容")?;
    let mut offset = file.metadata()?.len();
    if offset > size {
        file.set_len(0)?;
        offset = 0;
    }
    file.seek(SeekFrom::Start(offset))?;
    let epoch = scoped(&node.lock().unwrap(), peer)?.epoch;
    let mut next = offset;
    let mut inflight = 0;
    loop {
        ensure!(
            scoped(&node.lock().unwrap(), peer)?.epoch == epoch,
            "传输因授权变化取消"
        );
        while inflight < 4 && (next < size || inflight == 0) {
            send(stream, &json!({"hash":hash,"offset":next,"update":update}))?;
            inflight += 1;
            next = next.saturating_add(BLOCK as u64);
        }
        inflight -= 1;
        let response: V = read(stream, 2 * BLOCK)?;
        if response.is_null() && !update {
            // Discard already requested replies before continuing with the next file.
            for _ in 0..inflight {
                let _: V = read(stream, 2 * BLOCK)?;
            }
            return Ok(());
        }
        ensure!(response["offset"] == offset, "远端缺失内容或偏移不符");
        let bytes = B64.decode(response["bytes"].as_str().context("传输中断")?)?;
        ensure!(
            bytes.len() == (size - offset).min(BLOCK as u64) as usize,
            "分片长度错误"
        );
        file.write_all(&bytes)?;
        offset += bytes.len() as u64;
        if update && (offset == size || offset % ((4 * BLOCK) as u64) < BLOCK as u64) {
            let mut n = node.lock().unwrap();
            ensure!(n.update.info["noticeId"] == hash, "更新来源已改变");
            n.update.info["received"] = json!(offset);
            n.update.info["state"] = json!(if offset == size {
                "verifying"
            } else {
                "downloading"
            });
            n.emit(false);
        }
        if offset == size {
            break;
        }
    }
    file.sync_all()?;
    drop(file);
    if let Err(e) = store::verify(&temp, hash, size) {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    let n = node.lock().unwrap();
    ensure!(scoped(&n, peer)?.epoch == epoch, "代次变化");
    if !update {
        let store = &n.space.as_ref().context("团队已退出")?.store;
        ensure!(
            store.board.blobs(&store.root).join(hash) == dest
                && store.board.refs().get(hash) == Some(&size),
            "附件目标变化"
        );
    }
    fs::rename(temp, dest)?;
    Ok(())
}
fn exchange(addr: SocketAddr, peer: &Hello, node: &Shared) -> Result<()> {
    let (identity, join, history) = {
        let n = node.lock().unwrap();
        ensure!(n.identity.enabled, "局域网已关闭");
        let join = n
            .joining
            .as_ref()
            .filter(|(_, at)| *at > seconds())
            .map(|v| v.0.clone());
        if let Some(code) = &join {
            ensure!(
                code.starts_with(&sha256(peer.key.as_bytes())[..24]),
                "邀请不匹配"
            );
        } else {
            scoped(&n, &peer.key)?;
        }
        (
            n.identity.clone(),
            join,
            n.space
                .as_ref()
                .map(|s| s.store.history().to_vec())
                .unwrap_or_default(),
        )
    };
    let local = identity
        .names
        .get(&identity.public())
        .cloned()
        .unwrap_or_else(|| "我".into());
    let roots = peer.roots()?;
    let mut sock = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    configure(&sock)?;
    let hello = Hello::new(&identity, 0)?;
    let proof = ring::hmac::sign(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &identity.epoch_key),
        &hello.payload(),
    );
    send(&mut sock, &hello)?;
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_client_auth_cert(
            vec![identity.cert.into()],
            PrivatePkcs8KeyDer::from(identity.tlskey).into(),
        )?;
    let mut tls = StreamOwned::new(
        ClientConnection::new(Arc::new(config), "peer.tongye.invalid".try_into()?)?,
        sock,
    );
    send(
        &mut tls,
        &json!({"epoch":identity.epoch,"proof":B64.encode(proof.as_ref()),"name":local,"code":join,"trust":identity.trust,"history":history}),
    )?;
    let mut reply: V = read(&mut tls, MAX)?;
    let trust: Trust = serde_json::from_value(reply["trust"].take())?;
    let history: Vec<String> = serde_json::from_value(reply["history"].take())?;
    let remote = B64.decode(reply["doc"].as_str().context("无效文档")?)?;
    let (doc, missing, base) = {
        let mut n = node.lock().unwrap();
        ensure!(n.identity.enabled, "已取消");
        let mut changed = join.is_some();
        if let Some(invite) = join {
            ensure!(
                n.joining
                    .as_ref()
                    .is_some_and(|(s, at)| *s == invite && *at > seconds())
                    && trust.members()?.keys.contains(&peer.key),
                "邀请已取消"
            );
            n.adopt(trust, Some(&remote))?;
        } else {
            let t = n.identity.trust.as_mut().context("已退出团队")?;
            let count = t.events.len();
            t.extend(&trust)?;
            if t.events.len() != count {
                n.persist()?;
            }
            let epoch = scoped(&n, &peer.key)?.epoch;
            if !remote.is_empty() {
                changed = n
                    .space
                    .as_mut()
                    .context("团队不可用")?
                    .store
                    .sync_doc(&remote, &history, &peer.key, &epoch)?;
            }
        }
        let m = scoped(&n, &peer.key)?;
        if m.epoch == reply["epoch"] && n.identity.epoch != m.epoch {
            let key = B64.decode(reply["secret"].as_str().context("代次密钥缺失")?)?;
            ensure!(key.len() == 32, "密钥长度错误");
            n.identity.epoch_key = key;
            n.identity.epoch = m.epoch;
            n.persist()?;
        }
        changed |= n.member(&peer.key, reply["name"].as_str().unwrap_or_default())?;
        n.refresh_members();
        n.seen.insert(peer.key.clone(), seconds());
        n.last.clear();
        let store = &n.space.as_ref().unwrap().store;
        let base = store.board.blobs(&store.root);
        let refs = store
            .board
            .refs()
            .into_iter()
            .filter(|(hash, size)| !base.join(hash).metadata().is_ok_and(|m| m.len() == *size))
            .collect::<Vec<_>>();
        n.emit(changed);
        (
            (
                store.history().to_vec(),
                B64.encode(store.changes_for(&history)?),
            ),
            refs,
            base,
        )
    };
    send(&mut tls, &doc)?;
    for (hash, size) in missing {
        receive(
            &mut tls,
            node,
            &peer.key,
            &hash,
            size,
            &base.join(&hash),
            false,
        )?;
    }
    if !reply["offer"].is_null()
        && let Ok(key) = release::trust()
    {
        let offer: Offer = serde_json::from_value(reply["offer"].take())?;
        offer.signed.verify(&key)?;
        let v = &offer.signed.manifest.version;
        if release::newer(v, release::VERSION) && offer.size <= 600 * 1024 * 1024 {
            let (fetch, path) = {
                let mut n = node.lock().unwrap();
                ensure!(
                    n.update.info["version"] != *v || n.update.info["noticeId"] == offer.digest,
                    "同版本更新来源冲突"
                );
                if n.update.info["version"]
                    .as_str()
                    .is_some_and(|old| release::newer(old, v))
                {
                    drop(n);
                    send(&mut tls, &V::Null)?;
                    return Ok(());
                }
                if n.update.info["noticeId"] != offer.digest {
                    n.update.fetch = false;
                    n.update.info = json!({"version":v,"noticeId":offer.digest,"state":"available","size":offer.size});
                    n.update.path = None;
                    n.emit(false);
                }
                let path = n.root.join("updates").join(format!("{}.exe", offer.digest));
                let fetch = (n.update.fetch || path.is_file())
                    && n.update.path.is_none()
                    && matches!(
                        n.update.info["state"].as_str(),
                        Some("available" | "failed" | "pending")
                    );
                if fetch {
                    n.update.info["state"] = json!("downloading");
                    n.emit(false);
                }
                (fetch, path)
            };
            if fetch {
                let result = (|| -> Result<()> {
                    receive(
                        &mut tls,
                        node,
                        &peer.key,
                        &offer.digest,
                        offer.size,
                        &path,
                        true,
                    )?;
                    let bytes = fs::read(&path)?;
                    let package = release::unpack(&bytes, &key)?;
                    ensure!(
                        package.signed.manifest.version == *v,
                        "公告和更新包版本不符"
                    );
                    Ok(())
                })();
                let mut n = node.lock().unwrap();
                ensure!(n.update.info["noticeId"] == offer.digest, "已有更新版本");
                if let Err(e) = result {
                    n.update.info["state"] = json!("failed");
                    n.emit(false);
                    return Err(e);
                }
                n.update.path = Some(path);
                n.update.fetch = false;
                n.update.info["state"] = json!("ready");
                n.emit(false);
            }
        }
    }
    send(&mut tls, &V::Null)?;
    Ok(())
}
fn private(addr: SocketAddr) -> bool {
    matches!(addr.ip(),IpAddr::V4(v) if v.is_private()||v.is_link_local()||v.is_loopback())
}
#[derive(Default)]
struct DialBudget {
    since: Option<Instant>,
    attempts: u8,
    candidates: HashSet<SocketAddr>,
    active: HashSet<SocketAddr>,
    completed: Option<u64>,
}
impl DialBudget {
    fn begin(&mut self, addr: SocketAddr, round: u64, now: Instant) -> bool {
        if self.completed == Some(round) || self.active.len() >= 2 || self.active.contains(&addr) {
            return false;
        }
        if self
            .since
            .is_none_or(|start| now.duration_since(start) >= Duration::from_secs(30))
        {
            self.since = Some(now);
            self.attempts = 0;
            self.candidates.clear();
        }
        if self.attempts >= 6 || self.candidates.len() >= 4 && !self.candidates.contains(&addr) {
            return false;
        }
        self.candidates.insert(addr);
        self.active.insert(addr);
        self.attempts += 1;
        true
    }
    fn finish(&mut self, addr: SocketAddr, round: u64, success: bool) {
        self.active.remove(&addr);
        if success {
            self.completed = Some(round);
            self.since = None;
        }
    }
}
fn run(node: &Shared, stop: &AtomicBool) -> Result<()> {
    let udp = (48460..48466)
        .find_map(|port| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).ok())
        .context("局域网发现端口被占用")?;
    udp.set_broadcast(true)?;
    udp.set_read_timeout(Some(Duration::from_millis(500)))?;
    let server = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    let port = server.local_addr()?.port();
    server.set_nonblocking(true)?;
    let mut last = Instant::now() - Duration::from_secs(21);
    let mut prior = String::new();
    let mut buf = [0; 4096];
    let mut connected = HashMap::<String, Arc<Mutex<DialBudget>>>::new();
    let mut repeats: Option<(Vec<u8>, Instant, u8)> = None;
    let mut jobs: Vec<thread::JoinHandle<()>> = vec![];
    while !stop.load(Ordering::Acquire) {
        {
            let mut n = node.lock().unwrap();
            if !n.identity.enabled {
                return Ok(());
            }
            if n.joining.as_ref().is_some_and(|(_, at)| *at <= seconds()) {
                n.joining = None;
                n.last = "邀请码已过期".into();
                n.emit(false);
            }
            let version = n
                .space
                .as_ref()
                .map(|s| s.store.sequence)
                .unwrap_or_default();
            let state = format!(
                "{version}-{}-{}-{}",
                n.identity.trust.as_ref().map_or(0, |t| t.events.len()),
                n.identity.issued,
                n.invite.is_some()
            );
            let state_changed = state != prior;
            if last.elapsed().as_secs() >= 20 || state_changed {
                prior = state;
                if n.identity.issued + 335 * 86400 < seconds() {
                    n.identity.renew()?;
                    n.persist()?;
                }
                if n.space.is_some() {
                    repeats = Some((
                        serde_json::to_vec(&Hello::new(&n.identity, port)?)?,
                        Instant::now(),
                        if state_changed { 3 } else { 1 },
                    ));
                } else {
                    repeats = None;
                }
                last = Instant::now();
            }
        }
        if let Some((bytes, at, left)) = repeats.as_mut()
            && Instant::now() >= *at
            && *left > 0
        {
            for p in 48460..48466 {
                for ip in [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] {
                    let _ = udp.send_to(bytes, (ip, p));
                }
            }
            *left -= 1;
            *at = Instant::now()
                + Duration::from_millis(350 + u16::from_le_bytes(random()?) as u64 % 800);
        }
        jobs.retain(|j| !j.is_finished());
        if let Ok((sock, addr)) = server.accept()
            && private(addr)
            && jobs.len() < 12
        {
            let peer = node.clone();
            jobs.push(thread::spawn(move || {
                let _ = serve(sock, &peer);
            }));
        }
        if let Ok((size, mut addr)) = udp.recv_from(&mut buf)
            && private(addr)
            && let Ok(peer) = serde_json::from_slice::<Hello>(&buf[..size])
        {
            let n = node.lock().unwrap();
            if peer.key == n.identity.public() || peer.port == 0 {
                continue;
            }
            let eligible = n
                .joining
                .as_ref()
                .is_some_and(|(code, _)| code.starts_with(&sha256(peer.key.as_bytes())[..24]))
                || n.identity.trust.as_ref().is_some_and(|t| {
                    t.team == peer.team && t.members().is_ok_and(|m| m.keys.contains(&peer.key))
                });
            if !eligible || jobs.len() >= 12 {
                continue;
            }
            drop(n);
            if peer.roots().is_err() {
                continue;
            }
            addr.set_port(peer.port);
            let budget = connected.entry(peer.key.clone()).or_default().clone();
            if !budget
                .lock()
                .unwrap()
                .begin(addr, peer.round, Instant::now())
            {
                continue;
            }
            let client = node.clone();
            jobs.push(thread::spawn(move || {
                let result = exchange(addr, &peer, &client);
                let mut b = budget.lock().unwrap();
                b.finish(addr, peer.round, result.is_ok());
                if let Err(e) = result
                    && b.active.is_empty()
                    && b.completed != Some(peer.round)
                {
                    drop(b);
                    let mut n = client.lock().unwrap();
                    n.last = format!("连接中断，等待重新发现 · {e}");
                    n.emit(false);
                }
            }));
        }
    }
    Ok(())
}
pub(super) fn start(node: Shared, stop: Arc<AtomicBool>) {
    thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            let enabled = node.lock().unwrap().identity.enabled;
            if enabled && let Err(e) = run(&node, &stop) {
                let mut n = node.lock().unwrap();
                n.last = e.to_string();
                n.identity.enabled = false;
                n.emit(false);
            }
            thread::park_timeout(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    fn make(base: &Path, name: &str) -> Result<Shared> {
        let dir = base.join(name);
        fs::create_dir_all(&dir)?;
        let n = Node::load(&dir, Arc::new(|_, _| {}))?;
        n.lock()
            .unwrap()
            .command("team.set_enabled", &json!({"enabled":true}))?;
        Ok(n)
    }
    fn sync(server: &Shared, client: &Shared) -> Result<()> {
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = tcp.local_addr()?;
        let hello = Hello::new(&server.lock().unwrap().identity, addr.port())?;
        let server = server.clone();
        let t = thread::spawn(move || -> Result<()> {
            let (sock, _) = tcp.accept()?;
            serve(sock, &server)
        });
        let res = exchange(addr, &hello, client);
        let server = t.join().unwrap();
        if let Err(e) = &res {
            eprintln!("client {e:#}");
        }
        server.context("server")?;
        res.context("client")
    }
    fn invite(server: &Shared, client: &Shared) -> Result<V> {
        let code = {
            let mut n = server.lock().unwrap();
            n.command("team.invite", &json!({}))?;
            n.command("team.invitation", &json!({}))?
        };
        client.lock().unwrap().command("team.join", &code)?;
        sync(server, client)?;
        Ok(code)
    }
    #[test]
    fn discovery_budget_and_file_slots() -> Result<()> {
        let addr = |p| SocketAddr::from((Ipv4Addr::LOCALHOST, p));
        let mut d = DialBudget::default();
        let now = Instant::now();
        assert!(d.begin(addr(1), 1, now));
        assert!(!d.begin(addr(1), 1, now));
        assert!(d.begin(addr(2), 1, now));
        assert!(!d.begin(addr(3), 1, now));
        d.finish(addr(1), 1, false);
        d.finish(addr(2), 1, false);
        for p in [3, 4, 1, 2] {
            assert!(d.begin(addr(p), 1, now));
            d.finish(addr(p), 1, false);
            if p == 4 {
                assert!(!d.begin(addr(5), 1, now));
            }
        }
        assert!(!d.begin(addr(2), 1, now));
        assert!(d.begin(addr(2), 2, now + Duration::from_secs(30)));
        d.finish(addr(2), 2, true);
        assert!(!d.begin(addr(1), 2, now + Duration::from_secs(31)));
        let root = std::env::temp_dir().join(format!("tongye-test-{}", id()));
        let n = make(&root, "下载")?;
        let first = Serving::start(&n, "sender")?;
        let second = Serving::start(&n, "sender")?;
        assert!(Serving::start(&n, "sender").is_err());
        drop((first, second));
        assert!(Serving::start(&n, "sender").is_ok());
        let a = Transfer::start(&n, Path::new("a")).unwrap();
        assert!(Transfer::start(&n, Path::new("a")).is_none());
        let b = Transfer::start(&n, Path::new("b")).unwrap();
        assert!(Transfer::start(&n, Path::new("c")).is_none());
        drop(a);
        assert!(Transfer::start(&n, Path::new("c")).is_some());
        drop((b, n));
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    #[ignore = "requires a pinned temporary key"]
    fn signed_update_resumes_from_another_member() -> Result<()> {
        let root = std::env::temp_dir().join(format!("tongye-transfer-{}", id()));
        let p = std::env::var_os("TONGYE_TEST_KEY").context("test key")?;
        let key = Ed25519KeyPair::from_pkcs8(&fs::read(p)?).unwrap();
        let public = release::trust()?;
        ensure!(key.public_key().as_ref() == public, "测试签名不一致");
        let bytes = release::pack(
            b"test-loader",
            [&vec![71; 33 * 1024 * 1024], b"bridge"],
            "99.0.1",
            &key,
        )?;
        let digest = sha256(&bytes);
        for name in ["a", "c"] {
            release::install(&root.join(name), &bytes, &public)?;
        }
        let a = make(&root, "a/data")?;
        let c = make(&root, "c/data")?;
        let b = make(&root, "b/data")?;
        invite(&a, &b).context("invite b")?;
        invite(&a, &c).context("invite c")?;
        sync(&a, &b).context("refresh")?;
        let updates = root.join("b/data/updates");
        fs::create_dir_all(&updates)?;
        fs::write(updates.join(format!("{digest}.part")), &bytes[..13657])?;
        {
            let mut n = b.lock().unwrap();
            assert_eq!(n.update.info["noticeId"], digest);
            n.command("updates.acknowledge", &json!({"noticeId":digest}))?;
            assert_eq!(n.update.info["acknowledged"], true);
            n.command("updates.fetch", &json!({}))?;
        }
        sync(&c, &b).context("other source")?;
        {
            let n = b.lock().unwrap();
            assert_eq!(n.update.info["state"], "ready");
            assert_eq!(sha256(&fs::read(n.update.path.as_ref().unwrap())?), digest);
        }
        drop((a, b, c));
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    fn three_peers_tls_and_revocation() -> Result<()> {
        let root = std::env::temp_dir().join(format!("tongye-peer-{}", id()));
        let a = make(&root, "甲")?;
        let b = make(&root, "乙")?;
        let c = make(&root, "丙")?;
        let code = invite(&a, &b)?;
        assert!(
            a.lock()
                .unwrap()
                .command("team.invitation", &json!({}))
                .is_err()
        );
        c.lock().unwrap().command("team.join", &code)?;
        assert!(sync(&a, &c).is_err());
        c.lock().unwrap().command("team.cancel_join", &json!({}))?;
        invite(&b, &c)?;
        sync(&a, &b)?;
        let task = {
            let mut n = a.lock().unwrap();
            let store = &mut n.space.as_mut().unwrap().store;
            let col = &store.board.settings.columns[0];
            let data = (0..1000)
                .map(|i| Item::new(col, &format!("任务{i}")))
                .collect::<Vec<_>>();
            let key = data[0].id.clone();
            store.execute(Command::Import(data))?;
            key
        };
        sync(&a, &b)?;
        sync(&a, &c)?;
        for (i, peer) in [&a, &b, &c].iter().enumerate() {
            let mut n = peer.lock().unwrap();
            let s = &mut n.space.as_mut().unwrap().store;
            let mut t = s.board.item(&task)?.clone();
            match i {
                0 => t.notes = "独立编辑".into(),
                1 => t.done = true,
                _ => t.tags = vec!["跨机".into()],
            }
            t.comments
                .push((format!("成员{i}"), now(), format!("讨论{i}")));
            s.execute(Command::Save(Box::new(t), vec![]))?;
        }
        sync(&c, &b)?;
        sync(&b, &a)?;
        sync(&a, &c)?;
        for peer in [&a, &b, &c] {
            let n = peer.lock().unwrap();
            let s = &n.space.as_ref().unwrap().store;
            assert_eq!(s.board.tasks.len(), 1000);
            let t = s.board.item(&task)?;
            assert!(t.done && t.notes == "独立编辑" && t.tags == ["跨机"] && t.comments.len() == 3);
        }
        let blob = vec![47u8; BLOCK * 2 + 19];
        let hash = sha256(&blob);
        let original = root.join("原稿.dat");
        fs::write(&original, &blob)?;
        let empty = root.join("空白.dat");
        fs::write(&empty, [])?;
        {
            let mut n = a.lock().unwrap();
            let s = &mut n.space.as_mut().unwrap().store;
            let item = s.board.item(&task)?.clone();
            s.execute(Command::Save(Box::new(item), vec![original, empty]))?;
        }
        let base = {
            let n = b.lock().unwrap();
            let s = &n.space.as_ref().unwrap().store;
            s.board.blobs(&s.root)
        };
        fs::create_dir_all(&base)?;
        fs::write(base.join(&hash).with_extension("part"), &blob[..731])?;
        let source = {
            let n = a.lock().unwrap();
            let s = &n.space.as_ref().unwrap().store;
            s.board.blobs(&s.root).join(&hash)
        };
        fs::remove_file(&source)?;
        sync(&a, &b)?;
        assert!(!base.join(&hash).exists());
        assert_eq!(
            fs::read(base.join(&hash).with_extension("part"))?,
            blob[..731]
        );
        assert_eq!(fs::metadata(base.join(sha256(&[])))?.len(), 0);
        fs::write(&source, &blob)?;
        sync(&a, &b)?;
        assert_eq!(fs::read(base.join(&hash))?, blob);
        assert_eq!(fs::metadata(base.join(sha256(&[])))?.len(), 0);
        let key = c.lock().unwrap().identity.public();
        for (i, peer) in [&a, &b].iter().enumerate() {
            let mut n = peer.lock().unwrap();
            let store = &mut n.space.as_mut().unwrap().store;
            let file = store
                .board
                .item(&task)?
                .files
                .iter()
                .find(|f| f.sha == hash)
                .unwrap();
            let path = file.local(&store.root);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, [i as u8; 15])?;
            store.execute(Command::File(file.id.clone(), store::FileOp::Publish(path)))?;
        }
        sync(&a, &b)?;
        sync(&b, &a)?;
        for peer in [&a, &b] {
            let n = peer.lock().unwrap();
            let s = &n.space.as_ref().unwrap().store;
            let f = s
                .board
                .item(&task)?
                .files
                .iter()
                .find(|f| f.name == "原稿.dat")
                .unwrap();
            assert_eq!(f.history.len(), 2);
            for v in &f.history {
                store::verify(&s.board.blobs(&s.root).join(&v.sha), &v.sha, v.size)?;
            }
        }
        let before = b.lock().unwrap().active()?.epoch;
        let generation = b.lock().unwrap().active()?.generation;
        b.lock().unwrap().command(
            "team.rotate_key",
            &json!({"generation":generation,"confirm":true}),
        )?;
        assert_ne!(before, b.lock().unwrap().active()?.epoch);
        b.lock()
            .unwrap()
            .command("team.revoke", &json!({"key":key,"confirm":true}))?;
        sync(&a, &b)?;
        assert!(sync(&a, &c).is_err());
        let tid = c.lock().unwrap().status()["teamId"].clone();
        let extra = root
            .join("丙/teams")
            .join(tid.as_str().unwrap())
            .join("用户文件");
        fs::write(&extra, b"private")?;
        let stream = Transfer::start(&c, Path::new("transfer")).unwrap();
        assert!(
            c.lock()
                .unwrap()
                .command("team.leave", &json!({"teamId":tid,"confirmDelete":true}))
                .is_err()
        );
        assert!(root.join("丙/leave.json").is_file());
        drop(stream);
        c.lock()
            .unwrap()
            .command("team.retry_cleanup", &json!({}))?;
        assert!(!root.join("丙/leave.json").exists());
        assert_eq!(fs::read(extra)?, b"private");
        drop((a, b, c));
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
