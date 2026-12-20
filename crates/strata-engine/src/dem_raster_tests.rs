//! Tests for `dem_raster` (`read_float_band`, `read_float_window`, `slope_degrees`),
//! referencing `target/cpp-ref/src/core/DemAnalyzer.cpp:18-45,56-204,243-263` and
//! `target/cpp-ref/tests/test_dem_hillshade.cpp:163-172`.
//!
//! Error-bound derivations (`AGENTS.md` "Numbers"):
//! - Flat plane (`z = 123.5`, exact in `f32`): Horn numerator is identically `0.0`, bound `< 1e-6 deg`.
//! - Linear ramps (`z` in `[100, 1000)` stored in `f32`, 1 ULP <= `2^-14 m`): Horn gradient divides
//!   a sum of 4 positive minus 4 negative samples by `8 * res`, bounding `|delta g| <= 6.1e-5 / res`.
//!   With `d(atan g)/dg <= 1` and `res >= 1 m`, angular error is `<= 3.5e-3` (and for `z < 256 m`,
//!   1 ULP `<= 2^-16 m`, angular error `<= 8.8e-4 deg < 1e-3 deg`).
//! - Window geotransform corner alignment over ~5e5 m: rounding `<= 4 * f64::EPSILON * 5e5 < 1e-6 m`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::{DriverManager, GeoTransformEx};

use super::{read_float_band, read_float_window, slope_degrees, DemGrid, DemRasterInfo};

const METRES_PER_DEGREE: f64 = 111_320.0;

fn write_dem_tif(
    path: &Path,
    w: usize,
    h: usize,
    epsg: u32,
    gt: [f64; 6],
    no_data: Option<f64>,
    value: impl Fn(usize, usize) -> f32,
) {
    let drv = DriverManager::get_driver_by_name("GTiff").expect("GTiff driver");
    let mut ds = drv.create_with_band_type::<f32, _>(path, w, h, 1).unwrap();
    ds.set_geo_transform(&gt).unwrap();
    ds.set_spatial_ref(&SpatialRef::from_epsg(epsg).unwrap()).unwrap();
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            data.push(value(x, y));
        }
    }
    let mut band = ds.rasterband(1).unwrap();
    if let Some(nd) = no_data {
        band.set_no_data_value(Some(nd)).unwrap();
    }
    band.write((0, 0), (w, h), &mut Buffer::new((w, h), data)).unwrap();
}

#[test]
fn read_float_band_reads_projected_and_geographic_metadata_and_values() {
    let dir = tempfile::tempdir().unwrap();
    // EPSG:5187 projected planar ramp z = 100 + 0.5*x_m + 0.25*y_m on 2 m cells.
    let gt_5187 = [200_000.0, 2.0, 0.0, 500_000.0, 0.0, -2.0];
    let proj_path = dir.path().join("ramp_5187.tif");
    write_dem_tif(&proj_path, 12, 8, 5187, gt_5187, Some(-9999.0), |x, y| {
        if x == 3 && y == 4 {
            -9999.0
        } else {
            100.0 + 0.5 * (x as f32 * 2.0) + 0.25 * (y as f32 * 2.0)
        }
    });

    let grid = read_float_band(&proj_path).expect("read projected DEM");
    assert_eq!((grid.info.width, grid.info.height), (12, 8));
    assert_eq!(grid.info.geotransform, gt_5187);
    assert!(!grid.info.projection_wkt.is_empty());
    assert_eq!(grid.info.no_data, Some(-9999.0));
    assert!(!grid.info.is_geographic);
    assert_eq!(grid.values.len(), 12 * 8);
    assert_eq!(grid.values[4 * 12 + 3], -9999.0);
    assert_eq!(grid.values[2 * 12 + 5], 106.0);

    // EPSG:4326 geographic ramp without NoData.
    let gt_4326 = [129.2, 0.001, 0.0, 35.85, 0.0, -0.001];
    let geo_path = dir.path().join("ramp_4326.tif");
    write_dem_tif(&geo_path, 6, 5, 4326, gt_4326, None, |x, _| 20.0 + x as f32 * 3.0);

    let geo_grid = read_float_band(&geo_path).expect("read geographic DEM");
    assert!(geo_grid.info.is_geographic);
    assert_eq!(geo_grid.info.no_data, None);
    assert_eq!(geo_grid.info.geotransform, gt_4326);
    assert_eq!(geo_grid.values[4], 32.0);
    assert!(read_float_band(&dir.path().join("missing.tif")).is_err());
}

#[test]
fn read_float_window_clips_downsamples_and_aligns_geotransform() {
    let dir = tempfile::tempdir().unwrap();
    // EPSG:5187 raster: X in [200_000, 200_128], Y in [499_904, 500_000], 2 m cells.
    let gt = [200_000.0, 2.0, 0.0, 500_000.0, 0.0, -2.0];
    let dem = dir.path().join("window_5187.tif");
    write_dem_tif(&dem, 64, 48, 5187, gt, Some(-9999.0), |x, _| 100.0 + 0.5 * (x as f32 * 2.0));

    // Clips east/south overshoot to cols [10, 64), rows [10, 48).
    let clip_ext = [200_020.0, 499_800.0, 200_200.0, 499_980.0];
    let clipped = read_float_window(&dem, clip_ext, 128).expect("clipped full-res window");
    assert_eq!((clipped.info.width, clipped.info.height), (54, 38));
    assert_eq!(clipped.info.no_data, Some(-9999.0));
    assert!(!clipped.info.is_geographic);
    let (ox, oy) = clipped.info.geotransform.apply(0.0, 0.0);
    assert!((ox - 200_020.0).abs() < 1e-6 && (oy - 499_980.0).abs() < 1e-6);
    assert_eq!(clipped.values[0], 110.0);

    // Downsample the same clipped window to max_edge = 16; world corners align < 1e-6 m.
    let ds = read_float_window(&dem, clip_ext, 16).expect("downsampled window");
    assert!(ds.info.width <= 16 && ds.info.height <= 16);
    assert!(ds.info.width >= 2 && ds.info.height >= 2);
    assert_eq!(ds.info.width.max(ds.info.height), 16);
    assert_eq!(ds.values.len(), ds.info.width * ds.info.height);
    let (src_x0, src_y0) = gt.apply(10.0, 10.0);
    let (src_x1, src_y1) = gt.apply(64.0, 48.0);
    let (out_x0, out_y0) = ds.info.geotransform.apply(0.0, 0.0);
    let (out_x1, out_y1) = ds.info.geotransform.apply(ds.info.width as f64, ds.info.height as f64);
    assert!((out_x0 - src_x0).abs() < 1e-6 && (out_y0 - src_y0).abs() < 1e-6);
    assert!((out_x1 - src_x1).abs() < 1e-6 && (out_y1 - src_y1).abs() < 1e-6);
    // Ported range check from `test_dem_hillshade.cpp:168-171`.
    let min_v = ds.values.iter().copied().fold(f32::INFINITY, f32::min);
    let max_v = ds.values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    assert!(min_v >= 110.0 && max_v <= 163.0 && max_v - min_v >= 45.0);

    // Thin clipped strip (64x4 source) downsampled to max_edge = 16 stays >= 2 rows.
    let strip = read_float_window(&dem, [200_000.0, 499_992.0, 200_128.0, 500_000.0], 16).unwrap();
    assert_eq!(strip.info.width, 16);
    assert!((2..=16).contains(&strip.info.height));
}

#[test]
fn read_float_window_rejects_invalid_disjoint_and_zero_max_edge() {
    let dir = tempfile::tempdir().unwrap();
    let gt = [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0];
    let dem = dir.path().join("bounds.tif");
    write_dem_tif(&dem, 16, 16, 5187, gt, None, |x, _| x as f32);

    assert!(read_float_window(&dem, [200_000.0, 499_984.0, 200_016.0, 500_000.0], 16).is_ok());
    // Disjoint extents (`test_dem_hillshade.cpp:171`).
    assert!(read_float_window(&dem, [0.0, 0.0, 10.0, 10.0], 16).is_err());
    assert!(read_float_window(&dem, [200_000.0, 500_010.0, 200_016.0, 500_020.0], 16).is_err());
    assert!(read_float_window(&dem, [200_100.0, 499_984.0, 200_200.0, 500_000.0], 16).is_err());
    // Inverted, degenerate, non-finite extents, zero max_edge, and < 2px overlap.
    assert!(read_float_window(&dem, [200_010.0, 499_990.0, 200_005.0, 499_998.0], 16).is_err());
    assert!(read_float_window(&dem, [200_000.0, 499_998.0, 200_010.0, 499_998.0], 16).is_err());
    assert!(read_float_window(&dem, [f64::NAN, 499_990.0, 200_010.0, 499_998.0], 16).is_err());
    assert!(read_float_window(&dem, [200_000.0, 499_984.0, 200_016.0, 500_000.0], 0).is_err());
    assert!(read_float_window(&dem, [199_990.0, 499_984.0, 200_000.5, 500_000.0], 16).is_err());
}

#[test]
fn slope_degrees_matches_analytical_flat_ramp_tilted_and_z_factor() {
    let dir = tempfile::tempdir().unwrap();
    let gt1 = [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0];

    // Flat plane -> 0.0 deg (< 1e-6 deg) interior, NaN borders.
    let flat_path = dir.path().join("flat.tif");
    write_dem_tif(&flat_path, 8, 8, 5187, gt1, Some(-9999.0), |_, _| 123.5);
    let flat_slope = slope_degrees(&read_float_band(&flat_path).unwrap(), 1.0).unwrap();
    for y in 0..8 {
        for x in 0..8 {
            let v = flat_slope[y * 8 + x];
            if x == 0 || y == 0 || x == 7 || y == 7 {
                assert!(v.is_nan(), "border ({x},{y}) must be NaN");
            } else {
                assert!(v.abs() < 1e-6, "flat ({x},{y}) got {v}");
            }
        }
    }

    // 45 deg ramp (dz/dx = 1.0): z_factor=1 -> 45.0 deg, z_factor=2 -> atan(2) deg (< 1e-3 deg).
    let ramp_path = dir.path().join("ramp45.tif");
    write_dem_tif(&ramp_path, 10, 10, 5187, gt1, Some(-9999.0), |x, _| 100.0 + x as f32);
    let ramp = read_float_band(&ramp_path).unwrap();
    let (s1, s2) = (slope_degrees(&ramp, 1.0).unwrap(), slope_degrees(&ramp, 2.0).unwrap());
    let expected_z2 = 2.0_f64.atan().to_degrees();
    for y in 1..9 {
        for x in 1..9 {
            assert!((f64::from(s1[y * 10 + x]) - 45.0).abs() < 1e-3);
            assert!((f64::from(s2[y * 10 + x]) - expected_z2).abs() < 1e-3);
        }
    }

    // Tilted plane z = 100 + 0.3*x_m + 0.4*y_m on 2 m EPSG:5187 cells -> atan(0.5) deg (< 1e-3 deg).
    let gt2 = [200_000.0, 2.0, 0.0, 500_000.0, 0.0, -2.0];
    let tilt_path = dir.path().join("tilted.tif");
    write_dem_tif(&tilt_path, 10, 10, 5187, gt2, None, |x, y| {
        (100.0 + 0.3 * (x as f64 * 2.0) + 0.4 * (y as f64 * 2.0)) as f32
    });
    let st = slope_degrees(&read_float_band(&tilt_path).unwrap(), 1.0).unwrap();
    let expected_tilt = 0.5_f64.atan().to_degrees();
    for y in 1..9 {
        for x in 1..9 {
            assert!((f64::from(st[y * 10 + x]) - expected_tilt).abs() < 1e-3);
        }
    }

    // Non-finite or non-positive z_factor must fail closed.
    assert!(slope_degrees(&ramp, 0.0).is_err());
    assert!(slope_degrees(&ramp, -1.0).is_err());
    assert!(slope_degrees(&ramp, f64::NAN).is_err());
    assert!(slope_degrees(&ramp, f64::INFINITY).is_err());
}

#[test]
fn slope_degrees_masks_nodata_nan_and_eight_neighbours() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("nodata_hole.tif");
    let gt = [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0];
    write_dem_tif(&dem, 14, 10, 5187, gt, Some(-9999.0), |x, y| {
        if x == 5 && y == 5 {
            -9999.0
        } else if x == 10 && y == 5 {
            f32::NAN
        } else {
            100.0 + x as f32
        }
    });
    let slope = slope_degrees(&read_float_band(&dem).unwrap(), 1.0).unwrap();
    for y in 0..10 {
        for x in 0..14 {
            let v = slope[y * 14 + x];
            let masked = x == 0
                || y == 0
                || x == 13
                || y == 9
                || (x.abs_diff(5) <= 1 && y.abs_diff(5) <= 1)
                || (x.abs_diff(10) <= 1 && y.abs_diff(5) <= 1);
            if masked {
                assert!(v.is_nan(), "masked ({x},{y}) expected NaN, got {v}");
            } else {
                assert!((f64::from(v) - 45.0).abs() < 1e-3, "valid ({x},{y}) got {v}");
            }
        }
    }

    // Mismatched grid length fails cleanly; 2x2 grid returns all-NaN without underflow.
    let info = DemRasterInfo {
        width: 2,
        height: 2,
        geotransform: gt,
        projection_wkt: String::new(),
        no_data: None,
        is_geographic: false,
    };
    let bad = DemGrid { values: vec![0.0; 3], info: info.clone() };
    assert!(slope_degrees(&bad, 1.0).is_err());
    let tiny = DemGrid { values: vec![1.0; 4], info };
    assert!(slope_degrees(&tiny, 1.0).unwrap().iter().all(|v| v.is_nan()));
}

#[test]
fn slope_degrees_geographic_scales_by_latitude_cosine() {
    let dir = tempfile::tempdir().unwrap();
    let deg = 0.001_f64;
    let gt = [129.2, deg, 0.0, 35.85, 0.0, -deg];
    let dem = dir.path().join("geo_4326.tif");
    write_dem_tif(&dem, 10, 10, 4326, gt, Some(-9999.0), |x, y| {
        100.0 + x as f32 * 50.0 + y as f32 * 30.0
    });
    let grid = read_float_band(&dem).unwrap();
    assert!(grid.info.is_geographic);
    let slope = slope_degrees(&grid, 1.0).unwrap();

    for y in 1..9 {
        let lat_rad = (gt[3] + gt[5] * (y as f64 + 0.5)).to_radians();
        let xres = deg * METRES_PER_DEGREE * lat_rad.cos().abs();
        let yres = deg * METRES_PER_DEGREE;
        let expected = (50.0 / xres).hypot(30.0 / yres).atan().to_degrees();
        for x in 1..9 {
            let err = (f64::from(slope[y * 10 + x]) - expected).abs();
            assert!(err < 1e-3, "geo ({x},{y}) err={err}");
        }
    }
}
