//! Regression tests for `P1-1`, `P1-3`, `P1-4` on async topographic import and modal cancellation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gdal::spatial_ref::SpatialRef;
use gdal::vector::{Feature, Geometry, LayerAccess, LayerOptions, OGRwkbGeometryType};
use gdal::DriverManager;
use strata_net::topographic_catalog::{Category, Extent, Record, ScanResult};
use strata_types::crs::WorkCrs;

use super::{
    cancel_topo_import_job, poll_topo_import_job, start_topo_import_async,
    write::topo_output_gpkg_path,
};
use crate::app_state::StrataAppState;
use crate::dialogs_modal::{render_active_modal_dialogs, ActiveModalDialog};

fn write_test_shp(path: &Path, epsg: u32) {
    let mut ds = DriverManager::get_driver_by_name("ESRI Shapefile")
        .unwrap()
        .create_vector_only(path)
        .unwrap();
    let srs = SpatialRef::from_epsg(epsg).unwrap();
    let layer = ds
        .create_layer(LayerOptions {
            name: "A0010000",
            srs: Some(&srs),
            ty: OGRwkbGeometryType::wkbLineString,
            options: None,
        })
        .unwrap();
    let mut f = Feature::new(layer.defn()).unwrap();
    f.set_geometry(Geometry::from_wkt("LINESTRING (200000 500000, 200100 500100)").unwrap())
        .unwrap();
    f.create(&layer).unwrap();
}

#[test]
fn output_gpkg_path_reflects_src_epsg_and_work_epsg_without_row_index() {
    let rec = Record {
        source: "C:/sheets/A0010000.shp".to_owned(),
        layer_name: "A0010000".to_owned(),
        cad_layer: String::new(),
        display_name: "도로".to_owned(),
        crs_auth_id: "EPSG:5187".to_owned(),
        extent: Some(Extent { min_x: 0.0, min_y: 0.0, max_x: 1.0, max_y: 1.0 }),
        category: Category::Road,
        review_reason: None,
        missing_prj: false,
    };
    let p_5187 = topo_output_gpkg_path(Path::new("out"), &rec, 5187, 5187);
    let p_5186 = topo_output_gpkg_path(Path::new("out"), &rec, 5186, 5187);
    assert_ne!(p_5187, p_5186, "different source EPSG must produce distinct stem");
    assert!(p_5187.to_string_lossy().contains("_s5187_w5187.gpkg"));
    assert!(p_5186.to_string_lossy().contains("_s5186_w5187.gpkg"));
}

#[test]
fn async_topo_import_can_be_canceled_and_isolated_across_survey_switch() {
    let dir = tempfile::tempdir().unwrap();
    let shp = dir.path().join("A0010000.shp");
    write_test_shp(&shp, 5187);
    let survey_a = dir.path().join("a").join("a.gpkg");
    let survey_b = dir.path().join("b").join("b.gpkg");
    std::fs::create_dir_all(survey_a.parent().unwrap()).unwrap();
    std::fs::create_dir_all(survey_b.parent().unwrap()).unwrap();

    // 1) Explicit cancellation stops mounting layers.
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.survey_path = Some(survey_a.clone());
    app.modals.rescan_topo_folder(dir.path());
    app.modals.topo_row_checks.fill(true);
    assert!(start_topo_import_async(&mut app));
    cancel_topo_import_job(&mut app);
    assert!(!app.modals.topo_scan_async.import_job.running);
    assert!(app.modals.topo_status_text.contains("취소"));
    assert!(app.left_layers.entries.is_empty());

    // 2) Survey switch mid-import discards stale layers so Survey B is untouched.
    let mut app2 = StrataAppState::new_startup();
    app2.work_crs = WorkCrs::Epsg5187;
    app2.survey_path = Some(survey_a);
    app2.modals.rescan_topo_folder(dir.path());
    app2.modals.topo_row_checks.fill(true);
    assert!(start_topo_import_async(&mut app2));
    app2.survey_path = Some(survey_b);
    for _ in 0..200 {
        if !poll_topo_import_job(&mut app2) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app2.left_layers.entries.is_empty(), "stale topo layers must not mount on new survey");
    assert!(app2.field_error.is_none());
}

#[test]
fn total_failure_preserves_all_individual_error_reasons_in_warn_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.survey_path = Some(dir.path().join("s.gpkg"));
    for (name, ext) in [("first", "ngi"), ("second", "xyz")] {
        app.modals.topo_records.push(Record {
            source: dir.path().join(format!("{name}.{ext}")).to_string_lossy().into_owned(),
            layer_name: name.to_owned(),
            cad_layer: String::new(),
            display_name: name.to_owned(),
            crs_auth_id: "EPSG:5187".to_owned(),
            extent: Some(Extent { min_x: 0.0, min_y: 0.0, max_x: 10.0, max_y: 10.0 }),
            category: Category::Road,
            review_reason: None,
            missing_prj: false,
        });
        app.modals.topo_row_checks.push(true);
        app.modals.topo_row_crs_idx.push(1);
        app.modals.topo_row_already_loaded.push(false);
    }
    app.modals.topo_scan_async.mark_records_changed();
    super::import_selected_topo_records(&mut app);
    assert_eq!(app.modals.topo_imported_count, 0);
    let err_text = app.field_error_text();
    assert!(err_text.contains("first") && err_text.contains("second"), "must keep all errors: {err_text}");
}

#[test]
fn closing_topographic_modal_cancels_active_scan() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    app.modals.active = Some(ActiveModalDialog::TopographicImport);
    app.modals.start_topo_scan_with(dir.path(), |_folder, cancel, _prog| {
        for _ in 0..40 {
            if cancel.load(Ordering::Acquire) {
                return ScanResult { canceled: true, ..Default::default() };
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        ScanResult::default()
    });
    assert!(app.modals.topo_scan_running());
    // Simulate closing via modal close helper path.
    crate::dialogs_modal::cancel_topo_import_modal_jobs(&mut app);
    assert!(!app.modals.topo_scan_running(), "closing TopographicImport modal must cancel active scan");
    let ctx = eframe::egui::Context::default();
    ctx.run_pass(eframe::egui::RawInput::default(), |ctx| {
        render_active_modal_dialogs(&mut app, ctx);
    }).textures_delta.clear();
}
