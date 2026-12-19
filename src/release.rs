use crate::store::{id, plain, sha256};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::signature::{self, Ed25519KeyPair};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
pub const FILES: [&str; 2] = ["TongyeRust.exe", "TongyeRustMcp.exe"];
pub const ENTRIES: [&str; 3] = [
    "TongyeRust.exe",
    "TongyeRustMcp.exe",
    "TongyeRustUninstall.exe",
];
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAGIC: &[u8; 12] = b"TONGYE-RS-V1";
pub fn trust() -> Result<Vec<u8>> {
    Ok(B64.decode(option_env!("TONGYE_VERIFY_KEY").context("本构建未配置发行公钥")?)?)
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    product: String,
    pub version: String,
    arch: String,
    protocol: u32,
    schema: [u32; 2],
    pub loader: String,
    files: [(String, usize, String); 2],
    size: usize,
    hash: String,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Signed {
    pub manifest: Manifest,
    signature: String,
}
fn version(s: &str) -> Result<[u32; 3]> {
    let fields = s
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()?;
    ensure!(
        fields.len() == 3
            && s.len() < 36
            && fields
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(".")
                == s,
        "无效版本号"
    );
    Ok([fields[0], fields[1], fields[2]])
}
pub fn newer(new: &str, current: &str) -> bool {
    version(new).is_ok_and(|n| version(current).is_ok_and(|old| n > old))
}
impl Signed {
    pub fn verify(&self, public: &[u8]) -> Result<()> {
        let m = &self.manifest;
        signature::UnparsedPublicKey::new(&signature::ED25519, public)
            .verify(&serde_json::to_vec(m)?, &B64.decode(&self.signature)?)
            .map_err(|_| anyhow::anyhow!("无效发行签名"))?;
        version(&m.version)?;
        ensure!(
            m.product == "tongye-rust"
                && m.arch == "windows-x86_64"
                && m.protocol == 1
                && m.schema == [1, 1],
            "安装包与当前产品、平台或数据版本不兼容"
        );
        ensure!(
            m.files
                .iter()
                .zip(FILES)
                .all(|((k, n, h), f)| k == f && *n > 0 && *n <= 250 * 1024 * 1024 && h.len() == 64)
                && m.size == m.files.iter().map(|v| v.1).sum::<usize>(),
            "安装清单无效"
        );
        Ok(())
    }
}
pub fn pack(
    loader: &[u8],
    files: [&[u8]; 2],
    version_str: &str,
    key: &Ed25519KeyPair,
) -> Result<Vec<u8>> {
    version(version_str)?;
    let body = files.concat();
    let m = Manifest {
        product: "tongye-rust".into(),
        version: version_str.into(),
        arch: "windows-x86_64".into(),
        protocol: 1,
        schema: [1, 1],
        loader: sha256(loader),
        files: std::array::from_fn(|i| (FILES[i].into(), files[i].len(), sha256(files[i]))),
        size: body.len(),
        hash: sha256(&body),
    };
    let signature = B64.encode(key.sign(&serde_json::to_vec(&m)?));
    let header = serde_json::to_vec(&Signed {
        manifest: m,
        signature,
    })?;
    Ok([
        loader,
        &body,
        &header,
        &(header.len() as u32).to_le_bytes(),
        MAGIC,
    ]
    .concat())
}
pub struct Package<'a> {
    pub loader: &'a [u8],
    pub signed: Signed,
    pub files: [&'a [u8]; 2],
}
pub fn unpack<'a>(bytes: &'a [u8], key: &[u8]) -> Result<Package<'a>> {
    ensure!(
        bytes.len() > 16 && bytes.ends_with(MAGIC),
        "未找到完整的同页安装包"
    );
    let end = bytes.len() - 16;
    let len = u32::from_le_bytes(bytes[end..end + 4].try_into()?) as usize;
    ensure!(len < 65536 && end > len, "清单越界");
    let start = end - len;
    let signed: Signed = serde_json::from_slice(&bytes[start..end])?;
    ensure!(
        serde_json::to_vec(&signed)? == bytes[start..end],
        "清单附加内容无效"
    );
    signed.verify(key)?;
    let m = &signed.manifest;
    ensure!(start > m.size, "安装包不完整");
    let loader = &bytes[..start - m.size];
    let body = &bytes[start - m.size..start];
    ensure!(
        sha256(loader) == m.loader && sha256(body) == m.hash,
        "安装程序或正文已被篡改"
    );
    let (a, b) = body.split_at(m.files[0].1);
    ensure!(
        sha256(a) == m.files[0].2 && sha256(b) == m.files[1].2,
        "文件摘要不匹配"
    );
    Ok(Package {
        loader,
        signed,
        files: [a, b],
    })
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    plain(path)?;
    let tmp = path.with_file_name(format!("{}.tmp", id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| -> Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn lock(root: &Path) -> Result<Option<fs::File>> {
    let path = root.join("data/session.lock");
    plain(&path)?;
    if path.exists() {
        let f = fs::OpenOptions::new().read(true).write(true).open(path)?;
        f.try_lock().context("请先关闭正在运行的同页")?;
        Ok(Some(f))
    } else {
        Ok(None)
    }
}
/// Read-only preflight. install/uninstall must still take the exclusive lock.
pub fn session_active(root: &Path) -> Result<bool> {
    match lock(root) {
        Ok(_) => Ok(false),
        Err(err)
            if matches!(
                err.downcast_ref::<fs::TryLockError>(),
                Some(fs::TryLockError::WouldBlock)
            ) =>
        {
            Ok(true)
        }
        Err(err) => Err(err),
    }
}

pub fn current(root: &Path, public: &[u8]) -> Result<Signed> {
    let path = root.join("current.json");
    plain(&path)?;
    ensure!(path.metadata()?.len() < 65536, "版本指针无效");
    let signed: Signed = serde_json::from_slice(&fs::read(path)?)?;
    signed.verify(public)?;
    Ok(signed)
}
pub fn executable(root: &Path, public: &[u8], index: usize) -> Result<PathBuf> {
    let m = current(root, public)?.manifest;
    let file = root.join("versions").join(&m.version).join(FILES[index]);
    plain(&file)?;
    ensure!(
        file.metadata()?.len() == m.files[index].1 as u64
            && sha256(&fs::read(&file)?) == m.files[index].2,
        "已安装程序完整性检查失败"
    );
    Ok(file)
}
fn clean_version(dir: &Path, m: &Manifest) {
    for (n, size, hash) in &m.files {
        let p = dir.join(n);
        if plain(&p).is_ok()
            && p.metadata().is_ok_and(|v| v.len() == *size as u64)
            && fs::read(&p).is_ok_and(|v| sha256(&v) == *hash)
        {
            let _ = fs::remove_file(p);
        }
    }
    let _ = fs::remove_dir(dir);
}
pub fn install(root: &Path, package: &[u8], key: &[u8]) -> Result<String> {
    let pack = unpack(package, key)?;
    let m = &pack.signed.manifest;
    plain(root)?;
    fs::create_dir_all(root)?;
    let _lock = lock(root)?;
    let old = if root.join("current.json").exists() {
        let old = current(root, key)?;
        ensure!(
            newer(&m.version, &old.manifest.version),
            "拒绝同版本或降级安装"
        );
        for file in ENTRIES {
            let path = root.join(file);
            plain(&path)?;
            ensure!(
                sha256(&fs::read(path)?) == old.manifest.loader,
                "固定入口不属于原安装"
            );
        }
        Some(old.manifest)
    } else {
        for entry in fs::read_dir(root)? {
            let e = entry?;
            let marker = e.path().join("tongye-rust.json");
            plain(&marker)?;
            ensure!(
                e.file_name() == "data"
                    && fs::read(marker)? == br#"{"product":"tongye-rust","schema":1}"#,
                "仅可安装在空目录或原 Rust 资料根"
            );
        }
        None
    };
    let versions = root.join("versions");
    plain(&versions)?;
    fs::create_dir_all(&versions)?;
    let dir = versions.join(&m.version);
    ensure!(!dir.exists(), "版本目录已存在");
    let temp = versions.join(id());
    fs::create_dir(&temp)?;
    let mut prior = vec![];
    let cache = root.join("versions").join(format!("{}.setup", m.version));
    ensure!(!cache.exists(), "安装源已存在");
    let result = (|| -> Result<()> {
        for (i, n) in FILES.iter().enumerate() {
            let p = temp.join(n);
            atomic(&p, pack.files[i])?;
            ensure!(sha256(&fs::read(p)?) == m.files[i].2, "写入校验失败");
        }
        atomic(&cache, package)?;
        ensure!(
            sha256(&fs::read(&cache)?) == sha256(package),
            "安装源校验失败"
        );
        fs::rename(&temp, &dir)?;
        for file in ENTRIES {
            let p = root.join(file);
            let before = if old.is_some() {
                Some(fs::read(&p)?)
            } else {
                None
            };
            atomic(&p, pack.loader)?;
            prior.push((p, before));
        }
        atomic(
            &root.join("current.json"),
            &serde_json::to_vec(&pack.signed)?,
        )?;
        Ok(())
    })();
    if result.is_err() {
        for (p, before) in prior {
            if let Some(b) = before {
                atomic(&p, &b)?;
            } else {
                let _ = fs::remove_file(p);
            }
        }
        clean_version(&temp, m);
        clean_version(&dir, m);
        let _ = fs::remove_file(cache);
    }
    result?;
    if let Some(old) = old {
        clean_version(&versions.join(&old.version), &old);
        clean_cache(root, &old, key);
    }
    Ok(m.version.clone())
}
fn clean_cache(root: &Path, m: &Manifest, key: &[u8]) {
    let p = root.join("versions").join(format!("{}.setup", m.version));
    if plain(&p).is_ok()
        && fs::read(&p)
            .is_ok_and(|b| unpack(&b, key).is_ok_and(|v| v.signed.manifest.hash == m.hash))
    {
        let _ = fs::remove_file(p);
    }
}
pub fn uninstall(root: &Path, key: &[u8]) -> Result<()> {
    let m = current(root, key)?.manifest;
    let _lock = lock(root)?;
    for n in ENTRIES {
        let path = root.join(n);
        plain(&path)?;
        if path.exists() {
            ensure!(
                sha256(&fs::read(&path)?) == m.loader,
                "入口已改变，保留文件"
            );
        }
    }
    for n in ENTRIES {
        let p = root.join(n);
        if p.exists() {
            fs::remove_file(p)?;
        }
    }
    clean_version(&root.join("versions").join(&m.version), &m);
    clean_cache(root, &m, key);
    let _ = fs::remove_dir(root.join("versions"));
    fs::remove_file(root.join("current.json"))?;
    Ok(())
}
#[test]
fn upgrades_and_tamper() -> Result<()> {
    use ring::{rand::SystemRandom, signature::KeyPair};
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
    let public = key.public_key().as_ref();
    let dir = std::env::temp_dir().join(format!("tongye-setup-{}", id()));
    let one = pack(b"stub", [b"one", b"bridge"], "0.1.0", &key)?;
    let two = pack(b"stub2", [b"two", b"bridge"], "0.1.1", &key)?;
    install(&dir, &one, public)?;
    fs::create_dir(dir.join("data"))?;
    fs::write(dir.join("data/unknown"), b"keep")?;
    for i in [0, 6, 20, two.len() - 1] {
        let mut bad = two.clone();
        bad[i] ^= 1;
        assert!(install(&dir, &bad, public).is_err());
    }
    assert_eq!(fs::read(executable(&dir, public, 0)?)?, b"one");
    install(&dir, &two, public)?;
    assert!(install(&dir, &one, public).is_err());
    assert_eq!(fs::read(executable(&dir, public, 0)?)?, b"two");
    uninstall(&dir, public)?;
    assert_eq!(fs::read(dir.join("data/unknown"))?, b"keep");
    fs::remove_dir_all(dir)?;
    Ok(())
}
