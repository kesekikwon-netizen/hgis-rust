//! Regression tests for `soil_library_dir` persistence in `strata-rust.ini`:
//! Korean paths, spaces/`=`, key deletion without creating file, startup reload, and `--snap` isolation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use super::{
    load_soil_library_dir, load_sound_level, save_soil_library_dir, save_sound_level,
    HEADER_COMMENT, KEY_SOIL_LIBRARY_DIR,
};
use crate::app_state::StrataAppState;
use crate::user_settings::rust_settings_ini_from_shared;
use strata_types::theme_display::SoundLevel;

#[test]
fn soil_library_dir_round_trips_korean_spaces_and_clears_without_creating_ini() {
    let dir = tempfile::tempdir().unwrap();
    let rust_ini = dir.path().join("strata-rust.ini");

    // Clearing when absent must not create strata-rust.ini.
    save_soil_library_dir(&rust_ini, None);
    assert!(!rust_ini.exists());
    assert_eq!(load_soil_library_dir(&rust_ini), None);

    // Korean path with spaces and '=' round-trips cleanly while preserving other keys.
    save_sound_level(&rust_ini, SoundLevel::Off);
    let ko_path = PathBuf::from(r"D:\고고학 자료\1. 정밀토양도\경북=대구");
    save_soil_library_dir(&rust_ini, Some(&ko_path));
    assert_eq!(load_soil_library_dir(&rust_ini), Some(ko_path));
    assert_eq!(load_sound_level(&rust_ini), SoundLevel::Off);

    // Path with leading space is JSON-quoted and survives reload verbatim.
    let spaced = PathBuf::from(r" D:\토양 보관함 ");
    save_soil_library_dir(&rust_ini, Some(&spaced));
    assert_eq!(load_soil_library_dir(&rust_ini), Some(spaced));

    // Control characters are rejected without corrupting existing value.
    let bad = PathBuf::from("D:\\bad\ninjected=1");
    save_soil_library_dir(&rust_ini, Some(&bad));
    assert!(!std::fs::read_to_string(&rust_ini).unwrap().contains("injected=1"));

    // Clearing removes only KEY_SOIL_LIBRARY_DIR and keeps sound_level and header comment.
    save_soil_library_dir(&rust_ini, None);
    assert_eq!(load_soil_library_dir(&rust_ini), None);
    assert_eq!(load_sound_level(&rust_ini), SoundLevel::Off);
    let text = std::fs::read_to_string(&rust_ini).unwrap();
    assert!(text.starts_with(HEADER_COMMENT));
    assert!(!text.contains(KEY_SOIL_LIBRARY_DIR));
}

#[test]
fn soil_library_dir_reloads_on_startup_and_respects_snap_isolation() {
    let real_dir = tempfile::tempdir().unwrap();
    let snap_dir = tempfile::tempdir().unwrap();
    let shared_ini = real_dir.path().join("ka-hgis.ini");
    std::fs::write(&shared_ini, "[RecentSurveys]\r\n").unwrap();
    let rust_ini = rust_settings_ini_from_shared(&shared_ini).unwrap();
    let lib = PathBuf::from(r"D:\고고학\토양도_보관함");

    let mut app1 = StrataAppState::new_startup();
    app1.attach_user_settings(Some(shared_ini.clone()));
    app1.set_soil_library_dir(Some(lib.clone()));
    assert_eq!(load_soil_library_dir(&rust_ini), Some(lib.clone()));

    let mut app2 = StrataAppState::new_startup();
    app2.attach_user_settings(Some(shared_ini.clone()));
    app2.load_rust_startup_settings();
    assert_eq!(app2.ref_maps.soil_library_dir, Some(lib.clone()));

    // --snap neither loads nor overwrites real strata-rust.ini.
    let mut snap_app = StrataAppState::new_startup();
    snap_app.snap = Some(crate::snap_shot::SnapRequest::parse(&snap_dir.path().to_string_lossy(), ""));
    snap_app.attach_user_settings_for_snap(Some(shared_ini), snap_dir.path());
    snap_app.load_rust_startup_settings();
    assert_eq!(snap_app.ref_maps.soil_library_dir, None);
    snap_app.clear_soil_library_dir();
    assert_eq!(load_soil_library_dir(&rust_ini), Some(lib));
    assert!(!snap_dir.path().join("strata-rust.ini").exists());
}
