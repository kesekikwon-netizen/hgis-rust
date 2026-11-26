//! Tests for Bundle 2: async topo scan cancel/generation token, row cache,
//! real SHP/DXF/GPKG import with dynamic `work_crs`, and real extent preview.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gdal::spatial_ref::SpatialRef;
use gdal::vector::{Feature, Geometry, LayerAccess, LayerOptions, OGRwkbGeometryType};
use gdal::DriverManager;
use strata_net::topographic_catalog::{Extent, Record, ScanResult};
use strata_types::crs::WorkCrs;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ModalDialogController;
use crate::dlg_topographic_import::topo_import_load::import_selected_topo_records;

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
    f.set_geometry(Geometry::from_wkt("LINESTRING (200000 500000, 200100 500100)").unwrap()).unwrap();
    f.create(&layer).unwrap();
}

#[test]
fn async_scan_cancel_clears_list_and_discards_stale_revision() {
    let mut ctrl = ModalDialogController::default();
    let dir = tempfile::tempdir().unwrap();
    let (tx_old, rx_old) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(Some(rx_old)));

    // Start scan rev 1 that waits on gate.
    let gate_clone = Arc::clone(&gate);
    ctrl.start_topo_scan_with(dir.path(), move |_folder, cancel, _prog| {
        if let Some(rx) = gate_clone.lock().unwrap().take() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
        ScanResult {
            files_read: 1,
            records: vec![Record {
                source: "stale.shp".to_owned(),
                layer_name: "A0010000".to_owned(),
                cad_layer: String::new(),
                display_name: "도로".to_owned(),
                crs_auth_id: "EPSG:5186".to_owned(),
                extent: Some(Extent { min_x: 0.0, min_y: 0.0, max_x: 10.0, max_y: 10.0 }),
                category: strata_net::topographic_catalog::Category::Road,
                review_reason: None,
                missing_prj: false,
            }],
            canceled: cancel.load(Ordering::Acquire),
            ..Default::default()
        }
    });
    assert!(ctrl.topo_scan_running());

    // Start scan rev 2 (supersedes rev 1).
    ctrl.start_topo_scan_with(dir.path(), |_folder, _cancel, _prog| ScanResult {
        files_read: 1,
        records: vec![Record {
            source: "fresh.shp".to_owned(),
            layer_name: "B0010000".to_owned(),
            cad_layer: String::new(),
            display_name: "건물".to_owned(),
            crs_auth_id: "EPSG:5187".to_owned(),
            extent: Some(Extent { min_x: 1.0, min_y: 1.0, max_x: 2.0, max_y: 2.0 }),
            category: strata_net::topographic_catalog::Category::Building,
            review_reason: None,
            missing_prj: false,
        }],
        ..Default::default()
    });
    let _ = tx_old.send(());
    for _ in 0..100 {
        if !ctrl.poll_topo_scan() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(ctrl.topo_records.len(), 1);
    assert_eq!(ctrl.topo_records[0].source, "fresh.shp", "stale rev 1 must be discarded");

    // Canceling clears list and sets status text.
    ctrl.cancel_topo_scan();
    assert!(ctrl.topo_records.is_empty());
    assert_eq!(ctrl.topo_status_text, "색인을 취소했습니다. 기존 지도는 유지됩니다.");
}

#[test]
fn topo_table_row_cache_avoids_per_frame_reallocation() {
    let mut ctrl = ModalDialogController::default();
    let dir = tempfile::tempdir().unwrap();
    write_test_shp(&dir.path().join("A0010000.shp"), 5186);
    ctrl.rescan_topo_folder(dir.path());

    let before = ctrl.topo_rows_rebuild_count();
    let _ = ctrl.cached_topo_table_rows().len();
    let after_first = ctrl.topo_rows_rebuild_count();
    for _ in 0..10 {
        let _ = ctrl.cached_topo_table_rows().len();
    }
    assert_eq!(after_first, before + 1);
    assert_eq!(ctrl.topo_rows_rebuild_count(), after_first, "no rebuild across unchanged frames");
}

#[test]
fn real_shp_and_dxf_import_loads_layers_into_dynamic_work_crs() {
    let dir = tempfile::tempdir().unwrap();
    let shp = dir.path().join("A0010000.shp");
    write_test_shp(&shp, 5187);
    let dxf = dir.path().join("F0010000.dxf");
    std::fs::write(
        &dxf,
        "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nF0010000\n10\n200000.0\n20\n500000.0\n11\n200100.0\n21\n500100.0\n0\nENDSEC\n0\nEOF\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("F0010000.prj"),
        "PROJCS[\"Korea 2000 / East Belt\",AUTHORITY[\"EPSG\",\"5187\"]]",
    )
    .unwrap();

    let mut app = StrataAppState::new_startup();
    // Use EPSG:5186 to verify dynamic work_crs (never hardcoded EPSG:5187!).
    app.work_crs = WorkCrs::Epsg5186;
    app.modals.rescan_topo_folder(dir.path());
    assert_eq!(app.modals.topo_records.len(), 2);
    app.modals.topo_row_checks.fill(true);

    import_selected_topo_records(&mut app);
    assert_eq!(app.modals.topo_imported_count, 2);
    assert!(app.modals.topo_status_text.contains("EPSG:5186"), "must display dynamic work_crs: {}", app.modals.topo_status_text);
    assert!(!app.modals.topo_status_text.contains("EPSG:5187"), "must not hardcode EPSG:5187: {}", app.modals.topo_status_text);
    assert!(app.left_layers.entries.len() >= 2, "real reference vector layers must be added");
    let has_ref_file = app
        .left_layers
        .entries
        .iter()
        .filter_map(|e| app.ref_vectors.file_of(&e.layer_key))
        .all(Path::is_file);
    assert!(has_ref_file, "imported GPKG files must exist on disk");
    let _ = AtomicBool::new(false);
}

#[test]
fn reimporting_same_record_and_after_crs_change_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let shp = dir.path().join("A0010000.shp");
    write_test_shp(&shp, 5187);

    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.survey_path = Some(dir.path().join("survey.gpkg"));
    app.modals.rescan_topo_folder(dir.path());
    app.modals.topo_row_checks.fill(true);

    import_selected_topo_records(&mut app);
    assert_eq!(app.modals.topo_imported_count, 1);

    // Re-import the exact same item with the same CRS.
    import_selected_topo_records(&mut app);
    assert_eq!(app.modals.topo_imported_count, 1, "re-import failed: {}", app.modals.topo_status_text);

    // Change source CRS in combo and re-import again.
    let choices = app.modals.cached_topo_table_rows()[0].choices.len();
    let other_idx = (1..choices)
        .find(|&i| i != app.modals.topo_row_crs_idx[0])
        .expect("alternate CRS choice");
    app.modals.topo_row_crs_idx[0] = other_idx;
    import_selected_topo_records(&mut app);
    assert_eq!(app.modals.topo_imported_count, 1, "re-import after CRS change failed: {}", app.modals.topo_status_text);
}

#[test]
fn partial_failure_preserves_individual_error_reasons_in_warn_field() {
    let dir = tempfile::tempdir().unwrap();
    let shp = dir.path().join("A0010000.shp");
    write_test_shp(&shp, 5187);

    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.survey_path = Some(dir.path().join("survey.gpkg"));
    app.modals.rescan_topo_folder(dir.path());
    // Inject a second broken NGI record to trigger partial failure.
    app.modals.topo_records.push(Record {
        source: dir.path().join("broken.ngi").to_string_lossy().into_owned(),
        layer_name: "BROKEN".to_owned(),
        cad_layer: String::new(),
        display_name: "손상도엽".to_owned(),
        crs_auth_id: "EPSG:5187".to_owned(),
        extent: Some(Extent { min_x: 0.0, min_y: 0.0, max_x: 10.0, max_y: 10.0 }),
        category: strata_net::topographic_catalog::Category::Road,
        review_reason: None,
        missing_prj: false,
    });
    app.modals.topo_row_checks.push(true);
    app.modals.topo_row_crs_idx.push(1);
    app.modals.topo_row_already_loaded.push(false);
    app.modals.topo_scan_async.mark_records_changed();
    app.modals.topo_row_checks.fill(true);

    import_selected_topo_records(&mut app);
    assert_eq!(app.modals.topo_imported_count, 1);
    let err_text = app.field_error_text();
    assert!(
        err_text.contains("NGI"),
        "partial failure must preserve specific error reason in warn_field, got: {err_text:?}"
    );
}
