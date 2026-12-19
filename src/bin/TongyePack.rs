use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{env, fs, io::Write, path::PathBuf};
use tongye_rust::release::*;
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mode = args.next().context("指定 keygen、public 或 pack")?;
    let file = PathBuf::from(args.next().context("指定独立发行密钥路径")?);
    if mode == "keygen" {
        let bytes = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| anyhow::anyhow!("不能生成密钥"))?;
        fs::File::create_new(&file)?.write_all(bytes.as_ref())?;
    }
    let key = Ed25519KeyPair::from_pkcs8(&fs::read(file)?)
        .map_err(|_| anyhow::anyhow!("发行密钥格式错误"))?;
    if mode == "keygen" || mode == "public" {
        println!("{}", B64.encode(key.public_key().as_ref()));
        return Ok(());
    }
    ensure!(
        mode == "pack" && key.public_key().as_ref() == trust()?,
        "签名身份与引导程序不匹配"
    );
    let root = env::current_exe()?.parent().unwrap().to_owned();
    let bytes = pack(
        &fs::read(root.join("TongyeBootstrap.exe"))?,
        [
            &fs::read(root.join(FILES[0]))?,
            &fs::read(root.join(FILES[1]))?,
        ],
        VERSION,
        &key,
    )?;
    unpack(&bytes, &trust()?)?;
    fs::File::create_new(args.next().context("指定全新输出文件")?)?.write_all(&bytes)?;
    Ok(())
}
