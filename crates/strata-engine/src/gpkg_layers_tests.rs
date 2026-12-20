//! Tests for listing non-survey GeoPackage vector tables (`MainWindow.cpp:2995-3005`).

use gdal::spatial_ref::SpatialRef;
use gdal::vector::{Feature, FieldDefn, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType};
use gdal::DriverManager;

use super::*;

#[test]
fn lists_non_empty_tables_and_skips_empty_when_multiple() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("multi.gpkg");
    let mut ds = DriverManager::get_driver_by_name("GPKG").expect("gpkg driver").create_vector_only(&path).expect("create");
    let srs = SpatialRef::from_epsg(5187).expect("5187");

    {
        let lines = ds.create_layer(LayerOptions { name: "도로", srs: Some(&srs), ty: OGRwkbGeometryType::wkbLineString, options: None }).expect("roads");
        FieldDefn::new("built_on", OGRFieldType::OFTDate).expect("date").add_to_layer(&lines).expect("add");
        let mut f = Feature::new(lines.defn()).expect("feat");
        f.set_geometry(Geometry::from_wkt("LINESTRING (219800 360300, 219900 360350)").expect("wkt")).expect("set");
        f.create(&lines).expect("insert");
    }
    let _empty = ds.create_layer(LayerOptions { name: "빈표", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPolygon, options: None }).expect("empty");
    drop(ds);

    let listed = list_gpkg_layers(&path).expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "도로");
    assert_eq!(listed[0].epsg, Some(5187));
    assert_eq!(listed[0].kind, ShapeKind::Lines);
    assert_eq!(listed[0].rows, 1);
    assert_eq!(listed[0].extent, Some([219_800.0, 360_300.0, 219_900.0, 360_350.0]));

    // table_facts must succeed even when the table has a Date column (OFTDate).
    let facts = crate::table_facts(&path, "도로").expect("facts");
    assert_eq!(facts.epsg, Some(5187));
    assert_eq!(facts.kind, ShapeKind::Lines);
    assert_eq!(facts.rows, 1);
}

#[test]
fn keeps_single_empty_table() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("single_empty.gpkg");
    let mut ds = DriverManager::get_driver_by_name("GPKG").expect("gpkg").create_vector_only(&path).expect("create");
    let srs = SpatialRef::from_epsg(5186).expect("5186");
    ds.create_layer(LayerOptions { name: "단독", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPoint, options: None }).expect("layer");
    drop(ds);

    let listed = list_gpkg_layers(&path).expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "단독");
    assert_eq!(listed[0].rows, 0);
}

#[test]
fn rejects_missing_or_invalid_gpkg() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert!(list_gpkg_layers(&dir.path().join("missing.gpkg")).is_err());
    let bad = dir.path().join("bad.gpkg");
    std::fs::write(&bad, b"not a gpkg").expect("write");
    assert!(list_gpkg_layers(&bad).is_err());
}
