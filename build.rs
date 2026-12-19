use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/tongye.ico");
    println!("cargo:rerun-if-changed=assets/tongye.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let target = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("tongye.res");
    let status = Command::new("rc.exe")
        .args(["/nologo", "/fo"])
        .arg(&target)
        .arg("assets/tongye.rc")
        .status()
        .expect("需要 Windows SDK rc.exe");
    assert!(status.success(), "无法编译同页图标");
    for bin in ["TongyeRust", "TongyeBootstrap"] {
        println!("cargo:rustc-link-arg-bin={bin}={}", target.display());
    }
}
