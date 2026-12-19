//! Validate the actual prepared installer without registry or Start Menu changes.
use anyhow::{Context, Result, ensure};
use std::{fs, process::Command};
use tongye_rust::{
    release::*,
    store::{Store, id},
};

#[test]
#[ignore = "requires TONGYE_PACKAGE and the matching compiled verification key"]
fn prepared_installer_roundtrip() -> Result<()> {
    let package = std::env::var_os("TONGYE_PACKAGE").context("missing installer path")?;
    let bytes = fs::read(package)?;
    let public = trust()?;
    let verified = unpack(&bytes, &public)?;
    ensure!(verified.signed.manifest.version == VERSION);
    let root = std::env::temp_dir().join(format!("TongYe-distribution-{}", id()));
    ensure!(install(&root, &bytes, &public)? == VERSION);
    for (index, name) in FILES.iter().enumerate() {
        let path = executable(&root, &public, index)?;
        ensure!(path.file_name().is_some_and(|file| file == *name));
        ensure!(fs::read(path)? == verified.files[index]);
    }
    let store = Store::open(&root.join("data"))?;
    let space = store.board.settings.space.clone();
    drop(store);
    let output = Command::new(root.join(ENTRIES[1])).arg("--help").output()?;
    // With no desktop running the bridge must refuse a connection and terminate.
    ensure!(!output.status.success());
    uninstall(&root, &public)?;
    ensure!(!root.join("versions").exists());
    ensure!(!root.join("current.json").exists());
    ensure!(Store::open(&root.join("data"))?.board.settings.space == space);
    fs::remove_dir_all(root)?;
    Ok(())
}
