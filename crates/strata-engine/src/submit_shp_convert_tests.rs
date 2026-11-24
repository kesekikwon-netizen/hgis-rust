//! Tests for single-layer EPSG:5179 PROJ conversion (`LayerOps::convertToShp5179`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use gdal::spatial_ref::{AxisMappingStrategy, SpatialRef};
use gdal::vector::{LayerAccess, LayerOptions, OGRwkbGeometryType};
use gdal::DriverManager;

use super::convert_layer_to_shp_5179;
use crate::{read_shapefile, Shapes, SubmitSource, Transformer};

fn gpkg_with_polygon(path: &std::path::Path, epsg: Option<u32>, ring: &[[f64; 2]]) -> SubmitSource {
    let driver = DriverManager::get_driver_by_name("GPKG").expect("GPKG");
    let mut ds = driver.create_vector_only(path).expect("create");
    let srs = epsg.map(|code| {
        let mut s = SpatialRef::from_epsg(code).expect("srs");
        s.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
        s
    });
    let mut layer = ds
        .create_layer(LayerOptions {
            name: "survey_area",
            srs: srs.as_ref(),
            ty: OGRwkbGeometryType::wkbPolygon,
            options: None,
        })
        .expect("layer");
    let coords: Vec<String> = ring.iter().map(|p| format!("{} {}", p[0], p[1])).collect();
    let wkt = format!("POLYGON(({}))", coords.join(","));
    layer
        .create_feature(gdal::vector::Geometry::from_wkt(&wkt).expect("wkt"))
        .expect("feature");
    SubmitSource {
        gpkg: path.to_path_buf(),
        table: "survey_area".to_owned(),
        title: "조사구역".to_owned(),
    }
}

#[test]
fn converts_5187_gpkg_layer_to_5179_matching_proj_within_1e_6_m() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("temp");
    // EPSG:5187 metres near Gyeongju (within EPSG:5187 area of use), clockwise exterior ring
    // per ESRI Shapefile specification so vertex order is preserved on round-trip.
    let ring = [
        [219_800.0, 360_100.0],
        [219_800.0, 360_200.0],
        [219_900.0, 360_200.0],
        [219_900.0, 360_100.0],
        [219_800.0, 360_100.0],
    ];
    let src = gpkg_with_polygon(&dir.path().join("site.gpkg"), Some(5187), &ring);
    // Omit `.shp` to test LayerOps.cpp:2446-2448 automatic suffix.
    let raw_out = dir.path().join("survey_5179");
    let (written, count) = convert_layer_to_shp_5179(&src, &raw_out).expect("convert");
    assert_eq!(written, dir.path().join("survey_5179.shp"));
    assert_eq!(count, 1);
    for ext in ["shp", "shx", "dbf", "prj", "cpg"] {
        assert!(written.with_extension(ext).is_file(), "missing .{ext}");
    }
    assert_eq!(
        std::fs::read_to_string(written.with_extension("cpg")).expect("cpg").trim(),
        "UTF-8"
    );

    // Verify exact coordinates against PROJ Transformer(5187 -> 5179); tolerance 1e-6 m (sub-micrometre).
    let tr = Transformer::new(5187, 5179).expect("proj");
    let expected: Vec<[f64; 2]> = ring.iter().map(|p| tr.transform(*p).expect("pt")).collect();
    let mut got_rings = Vec::new();
    read_shapefile(&written, "UTF-8", &[], &mut |row| {
        if let Shapes::Polygons(polys) = row.shapes {
            got_rings.extend(polys.into_iter().flatten());
        }
        false
    })
    .expect("read");
    assert_eq!(got_rings.len(), 1);
    assert_eq!(got_rings[0].len(), expected.len());
    for (g, e) in got_rings[0].iter().zip(&expected) {
        let err = (g[0] - e[0]).hypot(g[1] - e[1]);
        assert!(err < 1e-6, "PROJ mismatch: got={g:?} expected={e:?} err={err}");
    }
}

#[test]
fn converts_external_shapefile_in_5186_to_5179() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("temp");
    let in_shp = dir.path().join("input_5186.shp");
    {
        let driver = DriverManager::get_driver_by_name("ESRI Shapefile").expect("SHP");
        let mut ds = driver.create_vector_only(&in_shp).expect("create");
        let mut srs = SpatialRef::from_epsg(5186).expect("5186");
        srs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
        let mut layer = ds
            .create_layer(LayerOptions {
                name: "input_5186",
                srs: Some(&srs),
                ty: OGRwkbGeometryType::wkbLineString,
                options: Some(&["ENCODING=UTF-8"]),
            })
            .expect("layer");
        layer
            .create_feature(
                gdal::vector::Geometry::from_wkt("LINESTRING(200000 550000, 200100 550050)")
                    .expect("wkt"),
            )
            .expect("feature");
    }
    let src = SubmitSource {
        gpkg: in_shp,
        table: String::new(),
        title: "외부선".to_owned(),
    };
    let out = dir.path().join("out_5179.shp");
    let (written, count) = convert_layer_to_shp_5179(&src, &out).expect("convert");
    assert_eq!(written, out);
    assert_eq!(count, 1);

    let tr = Transformer::new(5186, 5179).expect("proj");
    let p0 = tr.transform([200_000.0, 550_000.0]).expect("p0");
    let p1 = tr.transform([200_100.0, 550_050.0]).expect("p1");
    let mut lines = Vec::new();
    read_shapefile(&written, "UTF-8", &[], &mut |row| {
        if let Shapes::Lines(ls) = row.shapes {
            lines.extend(ls);
        }
        false
    })
    .expect("read");
    assert_eq!(lines.len(), 1);
    assert!((lines[0][0][0] - p0[0]).hypot(lines[0][0][1] - p0[1]) < 1e-6);
    assert!((lines[0][1][0] - p1[0]).hypot(lines[0][1][1] - p1[1]) < 1e-6);
}

#[test]
fn refuses_layer_without_crs_and_keeps_existing_output_untouched() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("temp");
    let src = gpkg_with_polygon(
        &dir.path().join("nocrs.gpkg"),
        None,
        &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 0.0]],
    );
    let out = dir.path().join("keep.shp");
    std::fs::write(&out, b"original").expect("keep");
    let err = convert_layer_to_shp_5179(&src, &out).expect_err("no crs");
    assert!(err.0.contains("좌표계가 없어 EPSG:5179로 바꿀 수 없습니다"), "{err}");
    assert_eq!(std::fs::read(&out).expect("bytes"), b"original");
}
