//! Reading a shapefile as Korean public data comes: Korean column names and values in CP949, no `.cpg`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use gdal::spatial_ref::SpatialRef;
use gdal::vector::{Feature, FieldDefn, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType};
use gdal::DriverManager;

use super::{read_shapefile, read_shapefile_within, shapefile_facts};
use crate::{Cell, ColumnKind, ShapeKind, Shapes};

/// Two made-up sites as squares in EPSG:5179, written in CP949; the `.cpg` GDAL writes beside is removed.
fn korean_shapefile(dir: &Path) -> PathBuf {
    let path = dir.join("가상유적.shp");
    let mut file = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap().create_vector_only(&path).unwrap();
    let crs = SpatialRef::from_epsg(5179).unwrap();
    let layer = file.create_layer(LayerOptions { name: "가상유적", srs: Some(&crs), ty: OGRwkbGeometryType::wkbMultiPolygon, options: Some(&["ENCODING=CP949"]) }).unwrap();
    for (name, kind) in [("유적명", OGRFieldType::OFTString), ("유산코드", OGRFieldType::OFTString), ("면적", OGRFieldType::OFTInteger), ("조사일", OGRFieldType::OFTDate)] {
        FieldDefn::new(name, kind).unwrap().add_to_layer(&layer).unwrap();
    }
    for (name, code, area, x) in [("가상 고분군", "A-1", 120, 1_000_000.0), ("가상 산성", "B-2", 3400, 1_000_500.0)] {
        let mut feature = Feature::new(layer.defn()).unwrap();
        feature.set_field_string(0, name).unwrap();
        feature.set_field_string(1, code).unwrap();
        feature.set_field_integer(2, area).unwrap();
        let wkt = format!("MULTIPOLYGON ((({x} 2000000, {} 2000000, {} 2000100, {x} 2000100, {x} 2000000)))", x + 100.0, x + 100.0);
        feature.set_geometry(Geometry::from_wkt(&wkt).unwrap()).unwrap();
        feature.create(&layer).unwrap();
    }
    drop(file);
    let _ = std::fs::remove_file(dir.join("가상유적.cpg"));
    path
}

/// The file's facts: polygons in EPSG:5179 with the Korean column names; a column of a kind these tables do
/// not hold (a date) is left out instead of spoiling the whole file.
#[test]
fn a_korean_shapefile_says_what_it_holds() {
    let dir = tempfile::tempdir().unwrap();
    let facts = shapefile_facts(&korean_shapefile(dir.path()), "CP949").unwrap();
    assert_eq!((facts.kind, facts.epsg, facts.rows), (ShapeKind::Polygons, Some(5179), 2));
    assert_eq!(facts.columns, [("유적명".to_owned(), ColumnKind::Text), ("유산코드".to_owned(), ColumnKind::Text), ("면적".to_owned(), ColumnKind::Integer)]);
}

/// The rows come with the named columns, in the order asked, their Korean text as it was written.
#[test]
fn a_korean_shapefile_is_read_with_its_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut rows = Vec::new();
    read_shapefile(&korean_shapefile(dir.path()), "CP949", &["유산코드", "유적명"], &mut |row| {
        rows.push(row);
        true
    })
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].cells, [Cell::Text("A-1".to_owned()), Cell::Text("가상 고분군".to_owned())]);
    assert_eq!(rows[1].cells, [Cell::Text("B-2".to_owned()), Cell::Text("가상 산성".to_owned())]);
    let Shapes::Polygons(polygons) = &rows[1].shapes else { panic!("polygons") };
    assert_eq!(polygons[0][0][0], [1_000_500.0, 2_000_000.0]);
}

/// Only the rows whose box meets the rectangle are handed over (`QgsFeatureRequest::setFilterRect`, as
/// `CadastralImport.cpp:170` reads the parcels of a whole county); the facts stay those of the whole file.
#[test]
fn a_shapefile_is_read_within_a_rectangle() {
    let dir = tempfile::tempdir().unwrap();
    let file = korean_shapefile(dir.path());
    let mut names = Vec::new();
    let facts = read_shapefile_within(&file, "CP949", &["유적명"], [999_900.0, 1_999_900.0, 1_000_200.0, 2_000_200.0], &mut |row| {
        names.push(row.cells[0].clone());
        true
    })
    .unwrap();
    assert_eq!(names, [Cell::Text("가상 고분군".to_owned())]);
    assert_eq!(facts.rows, 2);
    let mut met = 0;
    read_shapefile_within(&file, "CP949", &[], [0.0, 0.0, 10.0, 10.0], &mut |_| {
        met += 1;
        true
    })
    .unwrap();
    assert_eq!(met, 0, "a rectangle that meets no shape brings no row");
}

/// A column that is not there, and a file that is no shapefile, are refused.
#[test]
fn what_cannot_be_read_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let file = korean_shapefile(dir.path());
    assert!(read_shapefile(&file, "CP949", &["없는 열"], &mut |_| true).is_err());
    assert!(shapefile_facts(&dir.path().join("없음.shp"), "CP949").is_err());
    let text = dir.path().join("note.shp");
    std::fs::write(&text, "not a shapefile").unwrap();
    assert!(shapefile_facts(&text, "CP949").is_err());
}

/// Point shapefiles (used by heritage survey point layers, HeritageStyle.cpp:66-73) must be readable
/// instead of failing with "holds neither lines nor polygons".
#[test]
fn point_shapefile_is_read_without_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("지표유적점.shp");
    {
        let mut file = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap().create_vector_only(&path).unwrap();
        let crs = SpatialRef::from_epsg(5179).unwrap();
        let layer = file.create_layer(LayerOptions { name: "지표유적점", srs: Some(&crs), ty: OGRwkbGeometryType::wkbPoint, options: Some(&["ENCODING=CP949"]) }).unwrap();
        FieldDefn::new("유적명", OGRFieldType::OFTString).unwrap().add_to_layer(&layer).unwrap();
        let mut feature = Feature::new(layer.defn()).unwrap();
        feature.set_field_string(0, "가상 유물산포지").unwrap();
        feature.set_geometry(Geometry::from_wkt("POINT (1000100 2000100)").unwrap()).unwrap();
        feature.create(&layer).unwrap();
    }
    let facts = shapefile_facts(&path, "CP949").expect("point shapefile facts");
    assert_eq!((facts.epsg, facts.rows), (Some(5179), 1));
    let mut count = 0usize;
    read_shapefile(&path, "CP949", &["유적명"], &mut |row| {
        assert_eq!(row.cells, [Cell::Text("가상 유물산포지".to_owned())]);
        count += 1;
        true
    })
    .expect("point shapefile rows");
    assert_eq!(count, 1);
}

/// H-02: ESRI `.prj` files from Korean public agencies omit `AUTHORITY["EPSG",...]`.
/// `auto_identify_epsg()` must recover the EPSG code instead of returning `None`.
#[test]
fn esri_prj_without_epsg_authority_is_identified() {
    let dir = tempfile::tempdir().unwrap();
    let path = korean_shapefile(dir.path());
    // Replace `.prj` with pure ESRI WKT (morphed to ESRI, stripped of AUTHORITY).
    let esri_5186 = r#"PROJCS["Korea_2000_Korea_Central_Belt_2010",GEOGCS["GCS_Korea_2000",DATUM["D_Korea_2000",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",200000.0],PARAMETER["False_Northing",600000.0],PARAMETER["Central_Meridian",127.0],PARAMETER["Scale_Factor",1.0],PARAMETER["Latitude_Of_Origin",38.0],UNIT["Meter",1.0]]"#;
    std::fs::write(path.with_extension("prj"), esri_5186).unwrap();

    let facts = shapefile_facts(&path, "CP949").expect("shapefile facts");
    assert_eq!(facts.epsg, Some(5186), "ESRI WKT without AUTHORITY must resolve to EPSG:5186");
}
