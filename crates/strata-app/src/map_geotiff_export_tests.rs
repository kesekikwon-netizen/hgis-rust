//! Tests for R7 GeoTIFF export (`map_geotiff_export`, `map_offscreen_render`),
//! ported from `target/cpp-ref/tests/test_map_geotiff_export.cpp`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use gdal::Dataset;
use strata_storage::edit_buffer::{FeatureRecord, LayerEditBuffer};
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::WorkCrs;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::map_geotiff_export::{
    build_map_export_snapshot, export_map_geotiff_sync, is_source_raster_path,
};
use crate::left_layer_panel::LayerTreeEntry;

fn sample_app_with_survey_polygon() -> StrataAppState {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.home_map.viewport.center_xy = [200_032.0, 600_032.0];
    app.home_map.viewport.meters_per_pixel = 1.0;
    app.home_map.viewport.screen_size_px = [64.0, 64.0];

    let mut buf = LayerEditBuffer::default();
    let mut attrs = std::collections::BTreeMap::new();
    attrs.insert("name".to_owned(), "조사구역 1".to_owned());
    buf.features.push(FeatureRecord {
        fid: 1,
        wkt_geom: "POLYGON ((200000 600000, 200032 600000, 200032 600064, 200000 600064, 200000 600000))".to_owned(),
        attributes: attrs,
    });
    app.survey_tables.push(SurveyFileTable {
        table: "survey_area".to_owned(),
        geometry_type: "POLYGON".to_owned(),
        srs_id: 5187,
        columns: vec![("name".to_owned(), "TEXT".to_owned())],
        layer: buf,
        baseline: Vec::new(),
    });
    app.left_layers.entries.push(LayerTreeEntry {
        layer_key: "survey_area".to_owned(),
        label_ko: "조사구역".to_owned(),
        group: LegendGroup::SurveyData,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: false,
        snap_enabled: true,
        feature_count: 1,
    });
    app.home_map.real_survey.layer_visible.insert("조사구역".to_owned(), true);
    app
}

#[test]
fn offscreen_sync_export_writes_non_solid_geotiff_without_screen_cache() {
    let dir = tempfile::tempdir().unwrap();
    let app = sample_app_with_survey_polygon();
    let out = dir.path().join("map_5187.tif");

    let snap = build_map_export_snapshot(&app, 96.0).expect("snapshot");
    let cancel = AtomicBool::new(false);
    export_map_geotiff_sync(&snap, &out, &cancel).expect("export geotiff");

    let ds = Dataset::open(&out).expect("open geotiff");
    assert_eq!(ds.raster_size(), (64, 64));
    assert_eq!(ds.raster_count(), 3);
    let gt = ds.geo_transform().unwrap();
    assert!((gt[0] - 200_000.0).abs() < 1e-6);
    assert!((gt[3] - 600_064.0).abs() < 1e-6);
    let r = ds.rasterband(1).unwrap().read_band_as::<u8>().unwrap().into_shape_and_vec().1;
    let g = ds.rasterband(2).unwrap().read_band_as::<u8>().unwrap().into_shape_and_vec().1;
    let b = ds.rasterband(3).unwrap().read_band_as::<u8>().unwrap().into_shape_and_vec().1;
    let has_non_white = r.iter().zip(&g).zip(&b).any(|((r, g), b)| (*r, *g, *b) != (255, 255, 255));
    let has_white = r.iter().zip(&g).zip(&b).any(|((r, g), b)| (*r, *g, *b) == (255, 255, 255));
    assert!(has_non_white && has_white, "rendered map must contain both survey ink and white background");
}

#[test]
fn canonical_source_raster_overwrite_is_blocked() {
    let dir = tempfile::tempdir().unwrap();
    let tif = dir.path().join("source.tif");
    let drv = gdal::DriverManager::get_driver_by_name("GTiff").unwrap();
    let mut ds = drv.create_with_band_type::<u8, _>(&tif, 8, 8, 3).unwrap();
    ds.set_geo_transform(&[200_000.0, 1.0, 0.0, 600_008.0, 0.0, -1.0]).unwrap();
    ds.set_spatial_ref(&gdal::spatial_ref::SpatialRef::from_epsg(5187).unwrap()).unwrap();
    drop(ds);

    let mut app = sample_app_with_survey_polygon();
    assert!(app.add_raster_from_path(&tif).is_some());
    assert!(is_source_raster_path(&app, &tif));
    let same_via_dot = dir.path().join(".").join("source.tif");
    assert!(is_source_raster_path(&app, &same_via_dot));
    assert!(!is_source_raster_path(&app, &dir.path().join("other.tif")));

    let snap = build_map_export_snapshot(&app, 96.0).expect("snapshot");
    let err = export_map_geotiff_sync(&snap, &tif, &AtomicBool::new(false)).unwrap_err();
    assert!(err.contains("원본"), "{err}");
}

#[test]
fn cancel_leaves_no_output_or_temp_files() {
    let dir = tempfile::tempdir().unwrap();
    let app = sample_app_with_survey_polygon();
    let out = dir.path().join("canceled.tif");
    let snap = build_map_export_snapshot(&app, 96.0).expect("snapshot");
    let err = export_map_geotiff_sync(&snap, &out, &AtomicBool::new(true)).unwrap_err();
    assert!(err.contains("취소"), "{err}");
    assert!(!out.exists());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert!(leftovers.is_empty(), "temp files must be cleaned up");
}

#[test]
fn zero_or_non_finite_viewport_fails_closed() {
    for bad_size in [[0.0, 64.0], [64.0, 0.0], [-10.0, 64.0], [f64::NAN, 64.0], [64.0, f64::INFINITY]] {
        let mut app = sample_app_with_survey_polygon();
        app.home_map.viewport.screen_size_px = bad_size;
        let err = build_map_export_snapshot(&app, 96.0).unwrap_err();
        assert!(
            err.contains("화면 크기"),
            "viewport {bad_size:?} must fail closed on screen size before clamping, got: {err}"
        );
    }
}

#[test]
fn survey_switch_during_geotiff_export_discards_stale_completion() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = sample_app_with_survey_polygon();
    app.survey_path = Some(dir.path().join("survey_a.gpkg"));
    app.start_geotiff_export_job(dir.path().join("no_such_dir").join("a.tif"), 96.0);
    app.survey_path = Some(dir.path().join("survey_b.gpkg"));
    for _ in 0..100 {
        if !app.poll_geotiff_export_job() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.field_error.is_none(), "stale failure from survey A must not warn in survey B");
    assert!(!app.modals.geotiff_export.running);
}

#[test]
fn export_failure_shows_warn_field_while_cancel_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = sample_app_with_survey_polygon();
    // Snapshot failure (invalid DPI) triggers 3-part warn_field.
    app.start_geotiff_export_job(dir.path().join("bad_dpi.tif"), 0.0);
    assert!(app.field_error.is_some(), "snapshot failure must call warn_field");

    // Worker failure (missing parent dir) triggers 3-part warn_field.
    app.field_error = None;
    app.start_geotiff_export_job(dir.path().join("no_such_dir").join("fail.tif"), 96.0);
    for _ in 0..200 {
        if !app.poll_geotiff_export_job() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.field_error.is_some(), "worker export failure must call warn_field");

    // User cancellation must NOT trigger warn_field.
    app.field_error = None;
    app.start_geotiff_export_job(dir.path().join("cancel_ok.tif"), 96.0);
    app.modals.geotiff_export.cancel.store(true, std::sync::atomic::Ordering::Release);
    for _ in 0..200 {
        if !app.poll_geotiff_export_job() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.field_error.is_none(), "user cancellation must not trigger warn_field: {:?}", app.field_error);
}
