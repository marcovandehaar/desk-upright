//! The Settings file (spec §10): what the app starts with, and what survives a restart.

use desk_upright_core::device::DeviceId;
use desk_upright_core::store::{Settings, Store};

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("desk-upright-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn first_run_starts_with_windows_off_and_connects_automatically() {
    let s = Store::new(scratch("first-run")).load_settings();
    assert!(!s.start_with_windows);
    assert!(s.connect_automatically);
    assert_eq!(s.remembered_device, None);
}

#[test]
fn settings_survive_a_restart() {
    let dir = scratch("restart");
    let chosen = Settings {
        start_with_windows: true,
        connect_automatically: false,
        remembered_device: Some(DeviceId("GO2".into())),
        ..Settings::default()
    };
    Store::new(&dir).save_settings(&chosen).unwrap();
    assert_eq!(Store::new(&dir).load_settings(), chosen);

    // Forgetting the Device is saved too.
    let forgotten = Settings { remembered_device: None, ..chosen };
    Store::new(&dir).save_settings(&forgotten).unwrap();
    assert_eq!(Store::new(&dir).load_settings(), forgotten);
    let _ = std::fs::remove_dir_all(&dir);
}
