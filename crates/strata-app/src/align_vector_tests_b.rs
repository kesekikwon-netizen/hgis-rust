//! Regression tests for S3-7-FIX1 (P0-1..P0-4 and P1-1..P1-8).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;
use strata_canvas2d::map_tools::MapToolKind;
use strata_engine::{write_new_table, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_storage::gpkg::GpkgRepository;
use strata_types::crs::WorkCrs;

use crate::app_state::user_files::dxf::DxfCrsChoice;
use crate::app_state::{MainTab, StrataAppState};
use crate::gui_ribbon_bar::AlignPair;

fn new_survey_app(dir: &Path) -> (StrataAppState, std::path::PathBuf) {
    let survey_path = dir.join("site.gpkg");
    GpkgRepository::create_new_survey(&survey_path, WorkCrs::Epsg5187).unwrap();
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("site", &survey_path, WorkCrs::Epsg5187);
    (app, survey_path)
}

fn write_dxf(path: &Path) {
    let text = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n9\n$DWGCODEPAGE\n3\nUTF-8\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n경계\n90\n5\n70\n0\n",
        "10\n0.0\n20\n0.0\n10\n100.0\n20\n0.0\n10\n100.0\n20\n50.0\n10\n0.0\n20\n50.0\n10\n0.0\n20\n0.0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    std::fs::write(path, text).unwrap();
}

fn gcps_5187() -> Vec<AlignPair> {
    [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]
        .into_iter()
        .map(|[x, y]| AlignPair { src: [x, y], map: [200_100.0 + x, 450_200.0 + y] })
        .collect()
}

fn settle_via_poll_align_task(app: &mut StrataAppState, done: impl Fn(&StrataAppState) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let ctx = egui::Context::default();
    while !done(app) && Instant::now() < deadline {
        app.poll_align_task(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(done(app), "poll_align_task did not settle: {}", app.status_left_message());
}

fn settle_vec(app: &mut StrataAppState, done: impl Fn(&StrataAppState) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let ctx = egui::Context::default();
    while !done(app) && Instant::now() < deadline {
        app.poll_align_vector_task(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(done(app), "vector task did not settle: {}", app.status_left_message());
}

#[test]
fn align_fix1_p0_1_survey_map_list_never_leaks_preview_or_hidden_visibility() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, survey_path) = new_survey_app(dir.path());
    let src_gpkg = dir.path().join("parcel.gpkg");
    let cols: &[(&str, ColumnKind)] = &[];
    let layout = TableLayout { table: "parcel", epsg: 5187, kind: ShapeKind::Lines, columns: cols };
    let row = Row { shapes: Shapes::Lines(vec![vec![[0.0, 0.0], [100.0, 50.0]]]), cells: vec![] };
    write_new_table(&src_gpkg, &layout, &mut std::iter::once(row)).unwrap();

    app.open_vector_file(&src_gpkg);
    let key = "user:parcel";
    app.left_layers.entries.iter_mut().find(|e| e.layer_key == key).unwrap().opacity = 0.75;
    app.start_align_session(key);
    app.align.pairs = gcps_5187();
    app.apply_align_move().unwrap();
    settle_vec(&mut app, |a| a.align.applied);

    assert!(app.save_survey_project(), "survey save while aligned preview active");
    let json = std::fs::read_to_string(crate::app_state::survey_map_list::list_path(&survey_path)).unwrap();
    assert!(!json.contains("preview_"), "strata-maps.json leaked temp preview path: {json}");
    assert!(json.contains("parcel.gpkg"), "strata-maps.json must serialize original file: {json}");
    assert!(json.contains("\"visible\": true"), "must serialize original visibility: {json}");
    assert!(json.contains("0.75"), "must serialize original opacity: {json}");
}

#[test]
fn align_fix1_p0_2_switch_work_crs_restores_applied_vector_and_reopens_split() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = new_survey_app(dir.path());
    let dxf = dir.path().join("crs_switch.dxf");
    write_dxf(&dxf);
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).is_ok());
    let key = "user:crs_switch";
    let orig_spec = app.ref_vectors.spec_of(key).unwrap().clone();

    app.start_align_session(key);
    app.align.pairs = gcps_5187();
    app.apply_align_move().unwrap();
    settle_vec(&mut app, |a| a.align.applied);
    assert!(!app.align_split_shown(), "split closes after apply");

    app.switch_work_crs(WorkCrs::Epsg5186);
    assert!(!app.align.applied, "CRS switch must clear applied state");
    assert!(app.align_split_shown(), "CRS switch must reopen split pane without deadlock");
    assert!(app.align.pairs.is_empty(), "CRS switch must clear old-CRS pairs");
    assert_eq!(app.ref_vectors.spec_of(key), Some(&orig_spec), "CRS switch must revert preview to original");
}

#[test]
fn align_fix1_p0_3_and_p1_1_save_preserves_notice_and_status_on_non_map_tab() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = new_survey_app(dir.path());
    let dxf = dir.path().join("notice_check.dxf");
    write_dxf(&dxf);
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).is_ok());

    app.start_align_session("user:notice_check");
    app.align.pairs = gcps_5187();
    let _ = app.save_align_result();
    // P1-1: switch away from Map tab and poll via shell_workspace's `poll_align_task`.
    app.active_tab = MainTab::Home;
    settle_via_poll_align_task(&mut app, |a| a.align.target_layer.is_none());

    let expected_notice = "맞춰 두었습니다. 이 도면은 참고용이니 제출할 구역은 그리기로 직접 그리세요.";
    assert_eq!(app.home_map.draw_guide_message.as_deref(), Some(expected_notice), "save notice must not be clobbered");
    assert!(app.status_bar_hint.starts_with("맞춤 저장: "), "status_bar_hint missing saved path: {}", app.status_bar_hint);
}

#[test]
fn align_fix1_p0_4_no_clobber_sibling_and_no_stage_leftovers() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = new_survey_app(dir.path());
    let dxf = dir.path().join("noclobber.dxf");
    write_dxf(&dxf);
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).is_ok());

    let f1 = dir.path().join("noclobber_aligned.gpkg");
    let f2 = dir.path().join("noclobber_aligned_2.gpkg");
    std::fs::write(&f1, b"keep-1").unwrap();
    std::fs::write(&f2, b"keep-2").unwrap();

    app.start_align_session("user:noclobber");
    app.align.pairs = gcps_5187();
    let _ = app.save_align_result();
    settle_vec(&mut app, |a| a.align.target_layer.is_none());

    assert_eq!(std::fs::read(&f1).unwrap(), b"keep-1");
    assert_eq!(std::fs::read(&f2).unwrap(), b"keep-2");
    assert!(dir.path().join("noclobber_aligned_3.gpkg").is_file());
    let stages: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".strata_align_stage_"))
        .collect();
    assert!(stages.is_empty(), "leftover staging files: {stages:?}");

    // Direct atomic no-clobber check: occupied target must return AlreadyExists and stay untouched.
    let staged = dir.path().join(".stage_test.gpkg");
    std::fs::write(&staged, b"new-content").unwrap();
    let err = crate::gui_ribbon_bar::vector::install_no_clobber(&staged, &f1).expect_err("must not overwrite existing file");
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&f1).unwrap(), b"keep-1");
    let _ = std::fs::remove_file(&staged);
}

#[test]
fn align_fix1_p1_2_p1_3_p1_4_remove_undo_delete_and_clean_close() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = new_survey_app(dir.path());
    let dxf = dir.path().join("lifecycle.dxf");
    write_dxf(&dxf);
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).is_ok());
    let key = "user:lifecycle";
    let orig_spec = app.ref_vectors.spec_of(key).unwrap().clone();

    // P1-4: closing without applying must not dirty a clean survey.
    app.is_dirty = false;
    app.start_align_session(key);
    app.stop_align_session();
    assert!(!app.is_dirty, "closing unapplied vector align must not dirty survey");

    // P1-3: undo (Ctrl+Z) after apply must revert preview and reopen split pane.
    app.start_align_session(key);
    app.align.pairs = gcps_5187();
    app.apply_align_move().unwrap();
    settle_vec(&mut app, |a| a.align.applied);
    app.undo_map_action();
    assert!(!app.align.applied && app.align_split_shown());
    assert_eq!(app.ref_vectors.spec_of(key), Some(&orig_spec), "undo after apply must restore original spec");

    // P1-3: delete_selected_align_point after apply must also revert preview.
    app.align.pairs = gcps_5187();
    app.apply_align_move().unwrap();
    settle_vec(&mut app, |a| a.align.applied);
    app.delete_selected_align_point();
    assert!(!app.align.applied && app.align_split_shown());
    assert_eq!(app.ref_vectors.spec_of(key), Some(&orig_spec), "delete point after apply must restore original spec");

    // P1-2: removing active align target stops the session cleanly.
    assert!(app.remove_layers(&[key.to_owned()]));
    assert!(app.align.target_layer.is_none(), "removing target layer must stop align session");
    assert_eq!(app.active_tool, MapToolKind::Pan);
}

#[test]
fn align_fix1_p1_7_saved_aligned_gpkg_persists_across_survey_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, survey_path) = new_survey_app(dir.path());
    let dxf = dir.path().join("reopen_cad.dxf");
    write_dxf(&dxf);
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).is_ok());

    let key = "user:reopen_cad";
    app.start_align_session(key);
    app.align.pairs = gcps_5187();
    let _ = app.save_align_result();
    settle_vec(&mut app, |a| a.align.target_layer.is_none());
    let saved = dir.path().join("reopen_cad_aligned.gpkg");
    assert!(saved.is_file());
    assert!(app.save_survey_project());

    let mut reopened = StrataAppState::new_startup();
    assert!(reopened.open_survey_gpkg(&survey_path));
    assert_eq!(reopened.ref_vectors.file_of(key), Some(saved.as_path()), "saved aligned GPKG must persist across reopen");
    let data = crate::ref_vector::data::load(reopened.ref_vectors.spec_of(key).unwrap()).unwrap();
    assert!((data.bbox[0] - 200_100.0).abs() < 1e-3 && (data.bbox[1] - 450_200.0).abs() < 1e-3, "reopened bbox mismatch: {:?}", data.bbox);
}

#[test]
fn align_fix2_retired_previews_survive_start_align_session_and_unapplied_crs_switch_stays_clean() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = new_survey_app(dir.path());
    let dxf = dir.path().join("keep_retired.dxf");
    write_dxf(&dxf);
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).is_ok());

    let locked_path = dir.path().join("still_locked_preview.gpkg");
    // A directory causes `remove_file` to fail deterministically on every OS, simulating a locked preview.
    std::fs::create_dir(&locked_path).unwrap();
    app.align.retired_previews.push(locked_path.clone());
    // Starting a new vector session must retain still-locked retired preview entries.
    app.start_align_session("user:keep_retired");
    assert_eq!(app.align.retired_previews, vec![locked_path.clone()], "retired_previews must survive start_align_session");

    // Starting a raster session must also preserve retired_previews.
    let png = dir.path().join("scan.png");
    image::save_buffer(&png, &[240; 16 * 16 * 3], 16, 16, image::ColorType::Rgb8).unwrap();
    app.add_raster_from_path(&png).unwrap();
    let pic_key = app.pictures.layers[0].key.clone();
    app.start_align_session(&pic_key);
    assert_eq!(app.align.retired_previews, vec![locked_path.clone()], "retired_previews must survive raster start_align_session");

    // Toggling work_crs during an unapplied vector session on a clean survey must not dirty on close.
    app.stop_align_session();
    app.is_dirty = false;
    app.start_align_session("user:keep_retired");
    app.switch_work_crs(WorkCrs::Epsg5186);
    app.stop_align_session();
    assert!(!app.is_dirty, "unapplied CRS toggle + close must not dirty a clean survey");
}
