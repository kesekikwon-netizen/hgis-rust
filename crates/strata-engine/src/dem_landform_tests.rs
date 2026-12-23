//! Unit tests for offline DEM landform classification (`dem_landform.rs`, `dem_landform_poly.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::path::Path;

use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;

use super::{build_dem_landform_gpkg, poly};
use crate::{polygon_area, polygon_is_valid, read_table, Cell, Scope, Shapes};

fn write_dem_tif(path: &Path, epsg: Option<u32>, geom: poly::GridGeom, vals: Vec<f32>) {
    let driver = DriverManager::get_driver_by_name("GTiff").unwrap();
    let mut ds = driver.create_with_band_type::<f32, _>(path, geom.width, geom.height, 1).unwrap();
    ds.set_geo_transform(&[geom.left, geom.cell, 0.0, geom.top, 0.0, -geom.cell]).unwrap();
    if let Some(code) = epsg {
        let srs = SpatialRef::from_epsg(code).unwrap();
        ds.set_spatial_ref(&srs).unwrap();
    }
    let mut band = ds.rasterband(1).unwrap();
    band.set_no_data_value(Some(-9999.0)).unwrap();
    let mut buf = Buffer::new((geom.width, geom.height), vals);
    band.write((0, 0), (geom.width, geom.height), &mut buf).unwrap();
    ds.flush_cache().unwrap();
}

#[test]
fn polygonizer_handles_diagonal_holes_and_nested_island_with_exact_area() {
    // 9x9 grid: outer class-1 block with two diagonally touching class-0 holes AND a nested island.
    let (w, h, cell) = (9, 9, 10.0);
    let mut g = vec![1_u8; w * h];
    g[w + 1] = 0;
    g[2 * w + 2] = 0; // diagonal touching hole
    for y in 4..=6 {
        for x in 4..=6 {
            g[y * w + x] = 0;
        }
    }
    g[5 * w + 5] = 1; // nested class-1 island inside the 3x3 hole
    let expected_cells = g.iter().filter(|&&c| c == 1).count() as f64;
    let geom = poly::GridGeom { width: w, height: h, left: 200_000.0, top: 400_000.0, cell };
    let polys = poly::extract_class_polygons(&g, geom, 1, None, &|| false).unwrap();
    assert!(polys.len() >= 2, "must include outer block and nested island: {}", polys.len());
    let mut area_sum = 0.0;
    for p in &polys {
        assert!(polygon_is_valid(p).unwrap(), "polygon must be OGC valid");
        area_sum += polygon_area(p).unwrap();
    }
    let expected_area = expected_cells * cell * cell;
    assert!((area_sum - expected_area).abs() < 1e-3, "area {area_sum} != expected {expected_area}");
}

#[test]
fn synthetic_dem_classifies_valley_plain_slope_ridge_and_clips_to_scope() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("terrain.tif");
    let (w, h, cell) = (64, 64, 50.0); // 3200m x 3200m in EPSG:5186
    let (left, top) = (200_000.0, 400_000.0);
    let mut vals = vec![0.0_f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let fx = x as f64 / w as f64;
            let z = if fx < 0.25 {
                // Flat alluvial plain (z = 20m)
                20.0
            } else if fx < 0.42 {
                // Incised valley trough
                let d = ((fx - 0.335) / 0.085).abs().min(1.0);
                20.0 - 45.0 * (1.0 - d * d)
            } else if fx < 0.65 {
                // Steep mountain slope (~24 deg -> tan 24 ~= 0.445)
                20.0 + (x as f64 - 0.42 * w as f64) * cell * 0.45
            } else {
                // Sharp ridge crest peaking at fx = 0.82
                let d = ((fx - 0.82) / 0.18).abs().min(1.0);
                360.0 + 90.0 * (1.0 - d * d)
            };
            vals[y * w + x] = z as f32;
        }
    }
    write_dem_tif(&dem, Some(5186), poly::GridGeom { width: w, height: h, left, top, cell }, vals);

    let scope = Scope::around(&["POLYGON ((200600 398000, 202600 398000, 202600 399200, 200600 399200, 200600 398000))".to_owned()], 200.0).unwrap().unwrap();
    let out = dir.path().join("landform.gpkg");
    let count = build_dem_landform_gpkg(&[dem], Some(&scope), &out, "landform_dem_map", &|| false).unwrap();
    assert!(count > 0);

    let mut legends = BTreeSet::new();
    read_table(&out, "landform_dem_map", &["ka_legend", "ka_color", "ka_rank"], &mut |row| {
        if let Shapes::Polygons(polys) = &row.shapes {
            for p in polys {
                assert!(polygon_is_valid(p).unwrap(), "output GPKG polygon must be valid");
            }
        }
        if let Some(Cell::Text(leg)) = row.cells.first() {
            legends.insert(leg.clone());
        }
        true
    })
    .unwrap();
    assert!(legends.contains("곡간·저지"), "valley missing: {legends:?}");
    assert!(legends.contains("평탄지"), "plain missing: {legends:?}");
    assert!(legends.contains("능선·정상"), "ridge missing: {legends:?}");
}

#[test]
fn flat_plain_and_coarse_dem_gt_90m_classify_cleanly_without_panic() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("coarse_flat.tif");
    // native_cell = 120m (> 90m: tests no clamp panic!) and completely flat z = 15m (sd = 0)
    write_dem_tif(&dem, Some(5186), poly::GridGeom { width: 16, height: 16, left: 200_000.0, top: 400_000.0, cell: 120.0 }, vec![15.0_f32; 16 * 16]);
    let out = dir.path().join("flat.gpkg");
    let count = build_dem_landform_gpkg(&[dem], None, &out, "landform_dem_map", &|| false).unwrap();
    assert_eq!(count, 1, "flat plain must yield 1 clean 평탄지 polygon");
    let mut legends = Vec::new();
    read_table(&out, "landform_dem_map", &["ka_legend"], &mut |row| {
        if let Some(Cell::Text(s)) = row.cells.first() {
            legends.push(s.clone());
        }
        true
    })
    .unwrap();
    assert_eq!(legends, vec!["평탄지".to_owned()]);
}

#[test]
fn missing_crs_dem_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("nocrs.tif");
    write_dem_tif(&dem, None, poly::GridGeom { width: 12, height: 12, left: 200_000.0, top: 400_000.0, cell: 30.0 }, vec![10.0_f32; 144]);
    let out = dir.path().join("fail.gpkg");
    assert!(build_dem_landform_gpkg(&[dem], None, &out, "landform_dem_map", &|| false).is_err());
    assert!(!out.exists());
}

#[test]
fn multiband_float64_dem_canonicalizes_extreme_nodata_without_corruption() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("f64_2band.tif");
    let (w, h) = (16, 16);
    let drv = DriverManager::get_driver_by_name("GTiff").unwrap();
    let mut ds = drv.create_with_band_type::<f64, _>(&dem, w, h, 2).unwrap();
    ds.set_geo_transform(&[200_000.0, 40.0, 0.0, 400_000.0, 0.0, -40.0]).unwrap();
    ds.set_spatial_ref(&SpatialRef::from_epsg(5186).unwrap()).unwrap();
    let nd = -1.797_693_134_862_315_7e308_f64;
    let mut vals = vec![30.0_f64; w * h];
    vals[0] = nd;
    vals[1] = nd;
    let mut b1 = ds.rasterband(1).unwrap();
    b1.set_no_data_value(Some(nd)).unwrap();
    b1.write((0, 0), (w, h), &mut Buffer::new((w, h), vals)).unwrap();
    ds.flush_cache().unwrap();
    drop(ds);
    let out = dir.path().join("f64_out.gpkg");
    let rows = build_dem_landform_gpkg(&[dem], None, &out, "landform_dem_map", &|| false).unwrap();
    assert_eq!(rows, 1, "canonicalized flat f64 DEM with extreme NoData must yield 1 평탄지 polygon");
}
