//! TDD regression tests for P1 #3 (`app_state_erase.rs` multi-select CRS area & Fail-Closed).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use strata_engine::Transformer;
use strata_storage::gpkg::GpkgRepository;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;

use crate::app_state::{MainTab, StrataAppState};

fn new_survey(dir: &std::path::Path) -> StrataAppState {
    let path = dir.join("erase_resolve.gpkg");
    let crs = WorkCrs::Epsg5187;
    GpkgRepository::create_new_survey(&path, crs).expect("create");
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("erase_resolve", &path, crs);
    app.active_tab = MainTab::Map;
    app
}

fn add_poly(app: &mut StrataAppState, table: &str, wkt: String, srs_id: i32) -> i64 {
    let key = DomainLayerKey::from_id(table).expect("domain table");
    app.left_layers.ensure_domain_layer(key);
    let t = app.survey_tables.iter_mut().find(|t| t.table == table).expect("table");
    t.srs_id = srs_id;
    t.layer.add_unsaved_feature(wkt, BTreeMap::new())
}

fn rect_wkt(x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!("POLYGON (({x0} {y0}, {x1} {y0}, {x1} {y1}, {x0} {y1}, {x0} {y0}))")
}

/// Multi-select `erase_plan` must fail closed on `srs_id <= 0` and on unknown CRS transform failure,
/// and compare areas in `work_crs` m² rather than raw CRS units (e.g., EPSG:4326 deg² vs EPSG:5187 m²).
#[test]
fn erase_multi_select_cross_crs_area_and_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_survey(dir.path());

    // 1. srs_id <= 0 must fail closed with an explicit CRS error, not silent skip.
    let a = add_poly(&mut app, "survey_area", rect_wkt(200_000.0, 450_000.0, 200_100.0, 450_100.0), 5187);
    let b = add_poly(&mut app, "feature_poly", rect_wkt(200_040.0, 450_040.0, 200_060.0, 450_060.0), 0);
    let sel = vec![("survey_area".to_owned(), a), ("feature_poly".to_owned(), b)];
    let err = app.erase_plan(&sel).expect_err("srs_id <= 0 must fail closed");
    assert!(
        err.contains("좌표계"),
        "expected CRS fail-closed error, got: {err}"
    );

    // 2. Unknown srs_id (cannot build PROJ transformer) must fail closed with CRS error.
    app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap().srs_id = 999_999;
    let err_bad = app.erase_plan(&sel).expect_err("unknown srs_id must fail closed");
    assert!(
        err_bad.contains("좌표계"),
        "expected CRS fail-closed error for unknown srs_id, got: {err_bad}"
    );

    // 3. Cross-CRS area comparison: 100m x 100m outer polygon in EPSG:4326 (raw area ~1e-6 deg^2)
    //    vs 20m x 20m inner cutter in EPSG:5187 (raw area 400 m^2).
    //    In work_crs (EPSG:5187 m^2), outer (~10,000 m^2) > cutter (400 m^2), so outer is target.
    let to_4326 = Transformer::new(5187, 4326).expect("5187->4326");
    let corners_5187 = [
        [200_000.0, 450_000.0],
        [200_100.0, 450_000.0],
        [200_100.0, 450_100.0],
        [200_000.0, 450_100.0],
        [200_000.0, 450_000.0],
    ];
    let corners_4326 = to_4326.transform_all(&corners_5187).expect("transform");
    let ring = corners_4326
        .iter()
        .map(|p| format!("{} {}", p[0], p[1]))
        .collect::<Vec<_>>()
        .join(", ");
    let outer_4326_wkt = format!("POLYGON (({ring}))");
    {
        let t = app.survey_tables.iter_mut().find(|t| t.table == "survey_area").unwrap();
        t.srs_id = 4326;
        t.layer.features[0].wkt_geom = outer_4326_wkt;
    }
    app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap().srs_id = 5187;

    let (cutters, targets) = app
        .erase_plan(&sel)
        .expect("outer 100x100m in EPSG:4326 must be chosen as target over 20x20m EPSG:5187 cutter");
    assert_eq!(targets, vec![("survey_area".to_owned(), a)]);
    assert_eq!(cutters, vec![("feature_poly".to_owned(), b)]);
}
