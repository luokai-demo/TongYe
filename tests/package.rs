//! Tests a pinned development build without registering or changing a real installation.
use anyhow::{Context, Result, ensure};
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tongye_rust::{
    ipc,
    release::*,
    store::{Store, id},
};
struct Stop(Child);
impl Drop for Stop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
#[test]
#[ignore = "requires a matching temporary TONGYE_TEST_KEY"]
fn signed_desktop_and_bridge() -> Result<()> {
    let key = Ed25519KeyPair::from_pkcs8(&fs::read(
        std::env::var_os("TONGYE_TEST_KEY").context("missing development key")?,
    )?)
    .unwrap();
    let public = trust()?;
    ensure!(public == key.public_key().as_ref(), "test key differs");
    let root = std::env::temp_dir().join(format!("同页 安装回归 {}", id()));
    let stub = fs::read(env!("CARGO_BIN_EXE_TongyeBootstrap"))?;
    let body = fs::read(env!("CARGO_BIN_EXE_TongyeRust"))?;
    let bridge = fs::read(env!("CARGO_BIN_EXE_TongyeRustMcp"))?;
    let bytes = pack(&stub, [&body, &bridge], VERSION, &key)?;
    let old = pack(&stub, [&body, &bridge], "0.0.1", &key)?;
    install(&root, &old, &public)?;
    let data = root.join("data");
    let store = Store::open(&data)?;
    let sid = store.board.settings.space.clone();
    assert!(session_active(&root)?);
    assert!(install(&root, &bytes, &public).is_err());
    drop(store);
    assert!(!session_active(&root)?);
    let mut desktop = Stop(
        Command::new(executable(&root, &public, 0)?)
            .arg("--background")
            .creation_flags(0x08000000)
            .spawn()?,
    );
    for _ in 0..200 {
        if ipc::connect(&data).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(session_active(&root)?);
    ipc::quit_and_wait(&data)?;
    ensure!(
        desktop.0.wait()?.success(),
        "desktop failed to quit cleanly"
    );
    assert!(!session_active(&root)?);
    drop(desktop);
    install(&root, &bytes, &public)?;
    assert!(!root.join("versions/0.0.1").exists());
    let status = Command::new(root.join(ENTRIES[0]))
        .arg("--background")
        .creation_flags(0x08000000)
        .status()?;
    ensure!(status.success(), "launcher failed");
    for _ in 0..200 {
        if ipc::connect(&data).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut child = Stop(
        Command::new(root.join(ENTRIES[1]))
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let mut output = BufReader::new(child.0.stdout.take().unwrap());
    let input = child.0.stdin.as_mut().unwrap();
    let mut result = String::new();
    for (i, name) in ["workspaces.list", "app.quit"].iter().enumerate() {
        writeln!(
            input,
            "{}",
            serde_json::json!({"jsonrpc":"2.0","id":i+1,"method":"tools/call","params":{"name":name,"arguments":{}}})
        )?;
        input.flush()?;
        output.read_line(&mut result)?;
    }
    assert!(result.contains(&sid), "{result}");
    for _ in 0..200 {
        if child.0.try_wait()?.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    ensure!(child.0.try_wait()?.is_some(), "bridge still active");
    drop(child);
    for _ in 0..50 {
        if uninstall(&root, &public).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    ensure!(
        !root.join("current.json").exists() && !root.join("versions").exists(),
        "uninstall incomplete"
    );
    assert_eq!(Store::open(&data)?.board.settings.space, sid);
    fs::remove_dir_all(root)?;
    Ok(())
}
