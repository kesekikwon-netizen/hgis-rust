//! Tests for loading non-survey GeoPackage vector tables (`MainWindow.cpp:2995-3033`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use gdal::spatial_ref::SpatialRef;
use gdal::vector::{Feature, FieldDefn, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType};
use gdal::DriverManager;
use strata_engine::Transformer;
use strata_types::crs::WorkCrs;

use crate::app_state::StrataAppState;

const IN_5186: [f64; 2] = [400_500.0, 360_500.0];

fn survey(dir: &std::path::Path) -> StrataAppState {
    let path = dir.join("현장.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&path, WorkCrs::Epsg5187).unwrap();
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("현장", &path, WorkCrs::Epsg5187);
    app
}

#[test]
fn loads_non_survey_gpkg_tables_and_reprojects_to_work_crs() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = survey(dir.path());
    let gpkg = dir.path().join("참고자료.gpkg");
    let mut ds = DriverManager::get_driver_by_name("GPKG").unwrap().create_vector_only(&gpkg).unwrap();
    let srs = SpatialRef::from_epsg(5186).unwrap();
    {
        let roads = ds.create_layer(LayerOptions { name: "도로", srs: Some(&srs), ty: OGRwkbGeometryType::wkbLineString, options: None }).unwrap();
        FieldDefn::new("date_col", OGRFieldType::OFTDate).unwrap().add_to_layer(&roads).unwrap();
        let mut f = Feature::new(roads.defn()).unwrap();
        f.set_geometry(Geometry::from_wkt(&format!("LINESTRING ({} {}, {} {})", IN_5186[0], IN_5186[1], IN_5186[0] + 100.0, IN_5186[1])).unwrap()).unwrap();
        f.create(&roads).unwrap();
    }
    let _empty = ds.create_layer(LayerOptions { name: "빈레이어", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPolygon, options: None }).unwrap();
    drop(ds);

    app.drop_paths(std::slice::from_ref(&gpkg));
    assert!(app.left_layers.entries.iter().any(|e| e.layer_key == "user:도로"));
    assert!(app.left_layers.entries.iter().all(|e| e.layer_key != "user:빈레이어"));

    let data = crate::ref_vector::data::load(app.ref_vectors.spec_of("user:도로").unwrap()).unwrap();
    assert_eq!(data.items.len(), 1);
    let carried = Transformer::new(5186, 5187).unwrap().transform(IN_5186).unwrap();
    // Zone convergence turns the horizontal 5186 line ~1.2 deg, so the west end is at (min_x, max_y).
    assert!((data.bbox[0] - carried[0]).abs() < 0.5 && (data.bbox[3] - carried[1]).abs() < 0.5, "{:?} vs {carried:?}", data.bbox);
}
