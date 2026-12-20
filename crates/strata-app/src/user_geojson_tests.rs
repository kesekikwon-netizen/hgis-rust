//! Tests for RFC 7946 GeoJSON user-file loading (EPSG:4326 -> work CRS via PROJ).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use strata_engine::Transformer;
use strata_types::crs::WorkCrs;

use crate::app_state::StrataAppState;

fn survey(dir: &std::path::Path) -> StrataAppState {
    let path = dir.join("현장.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&path, WorkCrs::Epsg5187).unwrap();
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("현장", &path, WorkCrs::Epsg5187);
    app
}

#[test]
fn loads_feature_collection_in_4326_and_transforms_to_work_crs() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = survey(dir.path());
    let gj = dir.path().join("유구.geojson");
    let body = r#"{
      "type": "FeatureCollection",
      "features": [
        { "type": "Feature", "properties": {"name": "지점1"}, "geometry": { "type": "Point", "coordinates": [129.21, 35.84] } },
        { "type": "Feature", "properties": {}, "geometry": { "type": "LineString", "coordinates": [[129.21, 35.84], [129.22, 35.85]] } },
        { "type": "Feature", "properties": {}, "geometry": { "type": "Polygon", "coordinates": [[[129.21, 35.84], [129.22, 35.84], [129.22, 35.85], [129.21, 35.85], [129.21, 35.84]]] } },
        { "type": "Feature", "properties": {}, "geometry": { "type": "MultiPoint", "coordinates": [[129.215, 35.845], [129.216, 35.846]] } }
      ]
    }"#;
    std::fs::write(&gj, body).unwrap();
    let before: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();

    app.drop_paths(std::slice::from_ref(&gj));
    let keys: Vec<String> = app.left_layers.entries.iter().filter(|e| e.layer_key.starts_with("user:")).map(|e| e.layer_key.clone()).collect();
    assert_eq!(keys.len(), 3, "point, line, and polygon layers expected: {keys:?}");
    let after: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(before.len(), after.len(), "nothing written beside user GeoJSON");

    let want = Transformer::new(4326, 5187).unwrap().transform([129.21, 35.84]).unwrap();
    let pt_key = keys.iter().find(|k| matches!(app.ref_vectors.look_of(k), Some(crate::ref_vector::data::Look::Points { .. }))).unwrap();
    let pt_data = crate::ref_vector::data::load(app.ref_vectors.spec_of(pt_key).unwrap()).unwrap();
    assert_eq!(pt_data.items.len(), 3, "Point + 2 MultiPoint items");
    assert!((pt_data.bbox[0] - want[0]).abs() < 0.5 && (pt_data.bbox[1] - want[1]).abs() < 0.5, "{:?} vs {want:?}", pt_data.bbox);
}

#[test]
fn rejects_invalid_geojson_and_unknown_crs_without_panicking() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = survey(dir.path());
    let rows = app.left_layers.entries.len();

    let bad = dir.path().join("broken.geojson");
    std::fs::write(&bad, b"{not json").unwrap();
    app.open_vector_file(&bad);
    assert_eq!(app.left_layers.entries.len(), rows);

    let unknown = dir.path().join("bad_crs.json");
    std::fs::write(&unknown, r#"{"type":"Point","crs":{"type":"name","properties":{"name":"EPSG:999999"}},"coordinates":[129.0,35.0]}"#).unwrap();
    app.open_vector_file(&unknown);
    assert_eq!(app.left_layers.entries.len(), rows);

    // Valid Point followed by unclosed Polygon must leave zero partial layers.
    let partial = dir.path().join("partial.geojson");
    std::fs::write(
        &partial,
        r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":{"type":"Point","coordinates":[129.21,35.84]}},
            {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[129.21,35.84],[129.22,35.84],[129.22,35.85],[129.23,35.86]]]}}
        ]}"#,
    )
    .unwrap();
    app.open_vector_file(&partial);
    assert_eq!(app.left_layers.entries.len(), rows);
}

#[test]
fn zoom_box_unions_all_geometry_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = survey(dir.path());
    let gj = dir.path().join("union.geojson");
    // Point at west (129.20, 35.84), Line extending east (129.24, 35.84)
    let body = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","geometry":{"type":"Point","coordinates":[129.20,35.84]}},
        {"type":"Feature","geometry":{"type":"LineString","coordinates":[[129.23,35.84],[129.24,35.84]]}}
    ]}"#;
    std::fs::write(&gj, body).unwrap();
    app.drop_paths(&[gj]);
    let t = Transformer::new(4326, 5187).unwrap();
    let w = t.transform([129.20, 35.84]).unwrap();
    let e = t.transform([129.24, 35.84]).unwrap();
    let cx = app.home_map.viewport.center_xy[0];
    let mid = (w[0] + e[0]) * 0.5;
    assert!((cx - mid).abs() < 200.0, "center {cx} should lie near union midpoint {mid} (west={}, east={})", w[0], e[0]);
}
