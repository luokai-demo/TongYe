use super::*;
use crate::install_target;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use tongye_rust::{
    release::{install, pack, uninstall},
    store::id,
};

fn ready_setup(target: PathBuf, mode: Mode) -> Setup {
    Setup {
        target,
        version: tongye_rust::release::VERSION.into(),
        mode,
        screen: Screen::Ready,
        hover: None,
        down: None,
        focus: None,
    }
}

#[test]
fn only_reuse_an_installation_with_the_same_identity() -> Result<()> {
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap();
    let public = key.public_key().as_ref();
    let root = std::env::temp_dir().join(format!("同页 位置 {}", id()));
    let bytes = pack(b"stub", [b"app", b"bridge"], "0.1.2", &key)?;
    let choose = |explicit, identity: &[u8]| install_target(explicit, Some(root.clone()), identity);
    let default = install_target(None, None, public)?;
    assert_eq!(choose(None, public)?, default);
    install(&root, &bytes, public)?;
    assert_eq!(choose(None, public)?, root);
    assert_eq!(folder_target(root.clone()), root);
    assert_eq!(choose(None, &[0; 32])?, default);
    let other = root.with_file_name("custom");
    assert_eq!(choose(other.to_str(), public)?, other);
    assert_eq!(
        Mode::for_target(&root, "0.1.10", public),
        Mode::Update("0.1.2".into())
    );
    for version in ["0.1.2", "0.1.1"] {
        assert_eq!(
            Mode::for_target(&root, version, public),
            Mode::Current("0.1.2".into())
        );
    }
    uninstall(&root, public)?;
    assert_eq!(choose(None, public)?, default);
    std::fs::remove_dir(root)?;
    Ok(())
}

#[test]
fn picker_does_not_nest_existing_directory() {
    let path = std::env::temp_dir().join(id());
    assert_eq!(folder_target(path.clone()), path.join("TongyeRust"));
    let selected = path.join("tongyerust");
    assert_eq!(folder_target(selected.clone()), selected);
}

#[test]
fn running_desktop_requires_explicit_confirmation() -> Result<()> {
    let root = std::env::temp_dir().join(id());
    let data = root.join("data");
    std::fs::create_dir_all(&data)?;
    let path = data.join("session.lock");
    let lock = std::fs::File::create(&path)?;
    for mode in [Mode::Update("0.1.0".into()), Mode::Remove] {
        let mut ui = ready_setup(root.clone(), mode);
        assert!(!ui.confirm_exit()?);
        lock.try_lock()?;
        assert!(ui.confirm_exit()?);
        assert!(matches!(ui.screen, Screen::ConfirmExit));
        assert!(ui.focus == Some(Cancel) && ui.default_action() == Cancel);
        assert!(matches!(
            ui.buttons().as_slice(),
            [Button(Cancel, _, _), Button(Accept, _, _)]
        ));
        lock.unlock()?;
    }
    drop(lock);
    std::fs::remove_file(path)?;
    std::fs::remove_dir(data)?;
    std::fs::remove_dir(root)?;
    Ok(())
}

#[test]
fn button_edges_follow_the_rendered_pixels() {
    let ui = ready_setup(PathBuf::new(), Mode::Install);
    for dpi in [96, 120, 144, 168, 192] {
        for button in ui.buttons() {
            let area = bounds(button.2, dpi);
            let hit = |x, y| ui.hit((x | (y << 16)) as LPARAM, dpi);
            assert!(hit(area.left, area.top) == Some(button.0));
            assert!(hit(area.right - 1, area.bottom - 1) == Some(button.0));
            assert!(hit(area.right, area.top).is_none());
            assert!(hit(area.left, area.bottom).is_none());
        }
    }
}
