//! Tests for `more_menu_hygiene` matching `SurveyFileHygiene.cpp:1-147`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use std::time::Duration;

#[test]
fn stale_staging_scans_only_app_temp_entries_and_protects_recovery_and_preserved_generations() {
    let dir = tempfile::tempdir().expect("temp");
    let survey = dir.path().join("survey.gpkg");
    std::fs::write(&survey, b"survey").expect("survey");

    // Qualifiers:
    let stale_gen = dir.path().join(".ka-survey-gen-abc");
    std::fs::create_dir(&stale_gen).expect("gen");
    std::fs::write(stale_gen.join("survey.gpkg"), vec![1_u8; 512]).expect("gen file");

    let stale_copy = dir.path().join(".ka-survey-copy-123");
    std::fs::create_dir(&stale_copy).expect("copy");

    let stale_new = dir.path().join("survey.gpkg.ka-new");
    std::fs::write(&stale_new, b"new").expect("ka-new");

    let stale_writing = dir.path().join("survey.gpkg.ka-writing-99");
    std::fs::write(&stale_writing, b"writing").expect("writing");

    let stale_tif = dir.path().join(".ka-geotiff-tmp.tif");
    std::fs::write(&stale_tif, b"tif").expect("tif");

    // MUST be ignored:
    let recovery = dir.path().join("조사복구_20261101");
    std::fs::create_dir(&recovery).expect("recovery");
    let preserved = dir.path().join(".ka-survey-gen-saved");
    std::fs::create_dir(&preserved).expect("preserved");
    std::fs::write(preserved.join(PRESERVED_MARKER_NAME), b"keep").expect("marker");
    let session_tmp = dir.path().join("ka-hgis-session1");
    std::fs::create_dir(&session_tmp).expect("session");
    let normal = dir.path().join("notes.txt");
    std::fs::write(&normal, b"notes").expect("notes");

    let protected = vec![survey.clone(), stale_copy.join("in_use.gpkg")];
    let items = stale_staging_near(&survey, &protected, Duration::ZERO);
    let names: Vec<String> = items
        .iter()
        .map(|i| i.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();

    assert_eq!(items.len(), 4, "unexpected items: {names:?}");
    for expected in [
        ".ka-survey-gen-abc",
        "survey.gpkg.ka-new",
        "survey.gpkg.ka-writing-99",
        ".ka-geotiff-tmp.tif",
    ] {
        assert!(names.iter().any(|n| n == expected), "missing {expected} in {names:?}");
    }
    for kept in [
        "조사복구_20261101",
        ".ka-survey-gen-saved",
        ".ka-survey-copy-123",
        "ka-hgis-session1",
        "notes.txt",
        "survey.gpkg",
    ] {
        assert!(!names.iter().any(|n| n == kept), "must not list {kept} in {names:?}");
    }

    let (removed, failed) = remove_stale_staging(&items, &protected, Duration::ZERO);
    assert_eq!(removed, 4);
    assert!(failed.is_empty());
    assert!(!stale_gen.exists());
    assert!(recovery.exists());
    assert!(preserved.exists());
    assert!(stale_copy.exists());
    assert!(session_tmp.exists());
    assert!(normal.exists());
    assert!(survey.exists());
}
