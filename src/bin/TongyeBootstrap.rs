#![windows_subsystem = "windows"]
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use tongye_rust::{
    ipc::wide,
    release::*,
    store::{id, plain, sha256},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
mod setup;
const REG: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TongyeRust";
fn register(root: &Path, version: &str) -> Result<()> {
    use winreg::{RegKey, enums::*};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(REG)?;
    key.set_value("DisplayName", &"同页 Rust")?;
    key.set_value("DisplayVersion", &version)?;
    key.set_value("InstallLocation", &root.to_string_lossy().to_string())?;
    key.set_value(
        "DisplayIcon",
        &root.join(ENTRIES[0]).to_string_lossy().to_string(),
    )?;
    key.set_value(
        "UninstallString",
        &format!("\"{}\"", root.join(ENTRIES[2]).display()),
    )?;
    let menu = PathBuf::from(env::var_os("APPDATA").context("系统没有应用目录")?)
        .join(r"Microsoft\Windows\Start Menu\Programs\同页 Rust.url");
    atomic(
        &menu,
        format!(
            "[InternetShortcut]\r\nURL=file:///{}\r\nIconFile={}\r\nIconIndex=0\r\n",
            root.join(ENTRIES[0])
                .display()
                .to_string()
                .replace('\\', "/"),
            root.join(ENTRIES[0]).display()
        )
        .as_bytes(),
    )?;
    Ok(())
}
fn registered_location() -> Option<PathBuf> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(REG)
        .ok()?
        .get_value::<String, _>("InstallLocation")
        .ok()
        .map(PathBuf::from)
}

fn installed_version(root: &Path, public: &[u8]) -> Option<String> {
    plain(root).ok()?;
    Some(current(root, public).ok()?.manifest.version)
}

fn install_target(
    explicit: Option<&str>,
    registered: Option<PathBuf>,
    public: &[u8],
) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path.into());
    }
    // The registry is a hint. Only reuse installations signed by this publisher.
    if let Some(root) = registered.filter(|p| installed_version(p, public).is_some()) {
        return Ok(root);
    }
    Ok(PathBuf::from(env::var_os("LOCALAPPDATA").context("未取得应用目录")?).join("TongyeRust"))
}

fn deregister(root: &Path) -> Result<()> {
    use winreg::{RegKey, enums::*};
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if registered_location().as_deref() == Some(root) {
        user.delete_subkey(REG)?;
        if let Some(dir) = env::var_os("APPDATA") {
            let p = PathBuf::from(dir).join(r"Microsoft\Windows\Start Menu\Programs\同页 Rust.url");
            if fs::read_to_string(&p)
                .is_ok_and(|s| s.contains(&root.join(ENTRIES[0]).display().to_string()))
            {
                fs::remove_file(p)?;
            }
        }
        if let Ok(run) = user.open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_READ | KEY_WRITE,
        ) && run
            .get_value::<String, _>("TongyeRust")
            .is_ok_and(|v| v == format!("\"{}\" --background", root.join(ENTRIES[0]).display()))
        {
            run.delete_value("TongyeRust")?;
        }
    }
    Ok(())
}
fn run() -> Result<()> {
    let exe = env::current_exe()?;
    let dir = exe.parent().unwrap();
    let name = exe.file_name().unwrap().to_string_lossy();
    let public = trust()?;
    let argv = env::args().skip(1).collect::<Vec<_>>();
    let param = |k: &str| argv.iter().find_map(|v| v.strip_prefix(k));
    if let Some(i) = FILES.iter().position(|n| n.eq_ignore_ascii_case(&name)) {
        let path = executable(dir, &public, i)?;
        let mut cmd = Command::new(path);
        cmd.args(argv);
        if i == 0 {
            cmd.spawn()?;
        } else {
            std::process::exit(cmd.status()?.code().unwrap_or(1));
        }
        return Ok(());
    }
    if name.eq_ignore_ascii_case(ENTRIES[2]) {
        current(dir, &public)?;
        {
            let helper = env::temp_dir().join(format!("Tongye-{}.exe", id()));
            fs::copy(&exe, &helper)?;
            Command::new(helper)
                .arg(format!("--remove={}", dir.display()))
                .spawn()?;
        }
        return Ok(());
    }
    if let Some(target) = param("--remove=") {
        let root = Path::new(target);
        plain(root)?;
        let m = current(root, &public)?.manifest;
        ensure!(sha256(&fs::read(&exe)?) == m.loader, "卸载入口无效");
        return setup::run(
            root.to_owned(),
            m.version,
            setup::Mode::Remove,
            move |dir| {
                uninstall(dir, &public)?;
                deregister(dir)
            },
        );
    }
    let bytes = fs::read(&exe)?;
    let package = unpack(&bytes, &public)?;
    let explicit = param("--target=");
    let registered = if explicit.is_none() && param("--permit=").is_none() {
        registered_location()
    } else {
        None
    };
    let target = install_target(explicit, registered, &public)?;
    if let Some(token) = param("--permit=") {
        ensure!(uuid::Uuid::parse_str(token).is_ok(), "更新授权无效");
        let marker = target.join("data").join(format!("permit-{token}"));
        plain(&marker)?;
        let permit: serde_json::Value = serde_json::from_slice(&fs::read(&marker)?)?;
        ensure!(
            permit["digest"] == sha256(&bytes)
                && permit["expires"].as_i64().unwrap_or(0) >= tongye_rust::store::seconds(),
            "授权已过期"
        );
        current(&target, &public)?;
        fs::remove_file(marker)?;
        for _ in 0..100 {
            if tongye_rust::ipc::connect(&target.join("data")).is_err() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let version = install(&target, &bytes, &public)?;
        register(&target, &version)?;
        Command::new(target.join(ENTRIES[0])).spawn()?;
        return Ok(());
    }
    let version = package.signed.manifest.version;
    let mode = setup::Mode::for_target(&target, &version, &public);
    setup::run(target, version, mode, move |dir| {
        let version = install(dir, &bytes, &public)?;
        register(dir, &version)
    })
}
fn main() {
    if let Err(e) = run() {
        if setup::error(format!("{e:#}")).is_err() {
            // Last resort if the system cannot create the installer surface.
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    wide(&format!("{e:#}")).as_ptr(),
                    wide("同页").as_ptr(),
                    MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}
