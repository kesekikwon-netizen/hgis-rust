//! Tests (part C) for `S3-EXP5179-FIX2`:
//! - R2-P0-1: `raw_local` on `Layer` survives Delete -> paint frame (`release()`) -> Ctrl+Z undo.
//! - R2-P1-1: `submit_layer_convert` shares `TargetLockGuard` and refuses overwriting loaded files.
//! - R2-P1-2: Reopening a saved survey with a no-`.prj` user shapefile restores `raw_local == true`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Pos2, RawInput, Rect};
use gdal::vector::{Geometry, LayerAccess, LayerOptions, OGRwkbGeometryType};
use gdal::DriverManager;

use crate::app_state::user_files::dxf::DxfCrsChoice;
use crate::app_state::{MainTab, StrataAppState};

use super::export5179_tests::{find_export_row, opened_demo, run_export_and_wait};

#[test]
fn export5179_fix2_raw_local_survives_delete_paint_release_and_ctrl_z_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo.gpkg");

    let raw_dxf = dir.path().join("undo_raw.dxf");
    std::fs::write(
        &raw_dxf,
        "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nL1\n10\n0.0\n20\n0.0\n11\n10.0\n21\n10.0\n0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    assert!(app.add_user_dxf(&raw_dxf, DxfCrsChoice::NoCoordinates).is_ok());
    let key = app
        .left_layers
        .entries
        .iter()
        .find(|e| e.layer_key.starts_with("user:undo_raw"))
        .unwrap()
        .layer_key
        .clone();
    assert!(app.ref_vectors.is_raw_local(&key));

    // Delete the layer, paint a frame so `RefVectorLayers::release()` runs on the removed row,
    // then restore via Ctrl+Z (`undo_map_action`).
    assert!(app.remove_layers(std::slice::from_ref(&key)));
    assert!(!app.left_layers.entries.iter().any(|e| e.layer_key == key));
    let ctx = egui::Context::default();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        ..Default::default()
    };
    ctx.run_pass(raw, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            app.paint_reference_vector_layers(ctx, ui.painter(), ui.max_rect());
        }));
    }).textures_delta.clear();

    app.undo_map_action();
    assert!(app.left_layers.entries.iter().any(|e| e.layer_key == key), "layer restored by Ctrl+Z");
    assert!(app.ref_vectors.is_raw_local(&key), "raw_local must survive delete + release + undo");

    // Both right-click `layer.export5179` and submit-dialog `submit_layer_convert` MUST still refuse!
    let row = find_export_row(&app, &key);
    assert!(!row.enabled && row.tooltip == "좌표계가 없는 레이어는 EPSG:5179로 내보낼 수 없습니다.");
    let out = dir.path().join("should_not_export_after_undo.shp");
    run_export_and_wait(&mut app, &key, &out);
    assert!(!out.exists() && app.status_left_message().contains("좌표계"));

    app.right_inspector.selected_layer_key = Some(key);
    assert!(app.convert_layer_name().is_none(), "submit convert must stay disabled after undo");
    assert!(app.convert_selected_layer_to_5179(&out).is_err());
    assert!(!out.exists());
}

#[test]
fn export5179_fix2_reopen_no_prj_shapefile_and_submit_convert_lock_and_loaded_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let gpkg = dir.path().join("reopen_test.gpkg");
    let mut app = opened_demo(dir.path(), "reopen_test.gpkg");

    // Create a shapefile WITHOUT a `.prj` file so it has no CRS (`raw_local`).
    let no_prj = dir.path().join("no_prj_pts.shp");
    {
        let drv = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap();
        let mut ds = drv.create_vector_only(&no_prj).unwrap();
        let mut layer = ds
            .create_layer(LayerOptions {
                name: "no_prj_pts",
                srs: None,
                ty: OGRwkbGeometryType::wkbPoint,
                options: None,
            })
            .unwrap();
        layer.create_feature(Geometry::from_wkt("POINT(10 20)").unwrap()).unwrap();
    }
    assert!(!no_prj.with_extension("prj").exists());

    app.open_vector_file(&no_prj);
    let key = app
        .left_layers
        .entries
        .iter()
        .find(|e| e.layer_key.starts_with("user:no_prj_pts"))
        .unwrap()
        .layer_key
        .clone();
    assert!(app.ref_vectors.is_raw_local(&key), "no-prj shp must be raw_local on open");
    assert!(app.save_survey_project());

    // Reopen survey from disk (triggers `restore_survey_maps` in `survey_map_list.rs`).
    let mut reopened = StrataAppState::new_startup();
    assert!(reopened.open_survey_gpkg(&gpkg));
    reopened.active_tab = MainTab::Map;
    assert!(reopened.left_layers.entries.iter().any(|e| e.layer_key == key), "user shp restored");
    assert!(reopened.ref_vectors.is_raw_local(&key), "raw_local must survive reopen");
    let row = find_export_row(&reopened, &key);
    assert!(!row.enabled && row.tooltip == "좌표계가 없는 레이어는 EPSG:5179로 내보낼 수 없습니다.");
    reopened.right_inspector.selected_layer_key = Some(key);
    assert!(reopened.convert_layer_name().is_none());

    // R2-P1-1: `submit_layer_convert` refuses both a loaded ref_vector path AND a TargetLockGuard-locked path.
    reopened.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    let orig_no_prj = std::fs::read(&no_prj).unwrap();
    let conflict_err = reopened.convert_selected_layer_to_5179(&no_prj).expect_err("loaded conflict");
    assert!(conflict_err.contains("불러온 원본 레이어"), "{conflict_err}");
    assert_eq!(std::fs::read(&no_prj).unwrap(), orig_no_prj);

    let locked_out = dir.path().join("submit_locked.shp");
    std::fs::write(&locked_out, b"LOCKED-KEEP").unwrap();
    let _guard = strata_engine::TargetLockGuard::acquire(&locked_out).expect("lock");
    let lock_err = reopened.convert_selected_layer_to_5179(&locked_out).expect_err("target locked");
    assert!(lock_err.contains("진행 중"), "{lock_err}");
    assert_eq!(std::fs::read(&locked_out).unwrap(), b"LOCKED-KEEP");
}
