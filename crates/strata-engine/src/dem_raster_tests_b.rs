//! Hardening & edge-case tests for `dem_raster` (S3-3-FIX1): Float64 NoData clamping,
//! fail-closed geotransforms, compound geographic/projected CRS, linear units, affine variants,
//! multi-degree latitude scaling, and pixel-cap bounds.
//!
//! Error-bound derivations (`AGENTS.md` "Numbers"):
//! - For `z` stored as `f32` in `[0, 256)`, 1 ULP <= `2^-16` (~1.53e-5 m). The Horn 3x3 gradient
//!   sums 4 positive and 4 negative cells divided by `8 * res`, so `|delta g| <= 1.53e-5 / res`.
//!   Since `d(atan g)/dg <= 1`, angular error is `<= (1.53e-5 / res) * 180 / pi < 1e-3 deg` for
//!   `res >= 1 m`. For `z ~ 24_000 m` on 0.25 deg geographic cells (`res > 21_000 m`), 1 ULP <=
//!   `2^-8 m`, giving `|delta g| < 2e-7` and angular error `< 2e-5 deg << 1e-3 deg`.
//! - Affine world corner alignment over ~5e5 m has rounding `<= 4 * f64::EPSILON * 5e5 < 1e-6 m`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::{DriverManager, GeoTransformEx};

use super::{
    checked_pixel_count, read_float_band, read_float_window, slope_degrees, DemGrid, DemRasterInfo,
};

const METRES_PER_DEGREE: f64 = 111_320.0;

fn write_f32_tif(
    path: &Path,
    w: usize,
    h: usize,
    srs: Option<&SpatialRef>,
    gt: Option<[f64; 6]>,
    no_data: Option<f64>,
    value: impl Fn(usize, usize) -> f32,
) {
    let drv = DriverManager::get_driver_by_name("GTiff").expect("GTiff driver");
    let mut ds = drv.create_with_band_type::<f32, _>(path, w, h, 1).unwrap();
    if let Some(gt) = gt {
        ds.set_geo_transform(&gt).unwrap();
    }
    if let Some(srs) = srs {
        ds.set_spatial_ref(srs).unwrap();
    }
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        data.extend((0..w).map(|x| value(x, y)));
    }
    let mut band = ds.rasterband(1).unwrap();
    if let Some(nd) = no_data {
        band.set_no_data_value(Some(nd)).unwrap();
    }
    band.write((0, 0), (w, h), &mut Buffer::new((w, h), data)).unwrap();
}

#[test]
fn float64_neg_max_nodata_canonicalizes_to_nan_and_masks_slope_halo() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("f64_neg_max.tif");
    let gt = [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0];
    let srs = SpatialRef::from_epsg(5187).unwrap();
    {
        let drv = DriverManager::get_driver_by_name("GTiff").expect("GTiff driver");
        let mut ds = drv.create_with_band_type::<f64, _>(&dem, 10, 10, 1).unwrap();
        ds.set_geo_transform(&gt).unwrap();
        ds.set_spatial_ref(&srs).unwrap();
        let mut data = Vec::with_capacity(100);
        for y in 0..10 {
            data.extend((0..10).map(|x| if x == 5 && y == 5 { -f64::MAX } else { 100.0 + x as f64 }));
        }
        let mut band = ds.rasterband(1).unwrap();
        band.set_no_data_value(Some(-f64::MAX)).unwrap();
        band.write((0, 0), (10, 10), &mut Buffer::new((10, 10), data)).unwrap();
    }

    let grid = read_float_band(&dem).expect("read Float64 DEM");
    assert!(grid.values[5 * 10 + 5].is_nan(), "Float64 -f64::MAX NoData must canonicalize to NaN");
    assert_eq!(grid.info.no_data, None);

    let win = read_float_window(&dem, [200_000.0, 499_990.0, 200_010.0, 500_000.0], 10).unwrap();
    assert!(win.values[5 * 10 + 5].is_nan());
    assert_eq!(win.info.no_data, None);

    let slope = slope_degrees(&grid, 1.0).unwrap();
    for y in 1..9 {
        for x in 1..9 {
            let v = slope[y * 10 + x];
            if x.abs_diff(5) <= 1 && y.abs_diff(5) <= 1 {
                assert!(v.is_nan(), "halo ({x},{y}) around -f64::MAX NoData must be NaN, got {v}");
            } else {
                assert!((f64::from(v) - 45.0).abs() < 1e-3, "valid ({x},{y}) got {v}");
            }
        }
    }
}

#[test]
fn signed_zero_and_infinite_nodata_are_masked() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("zero_inf_nd.tif");
    let gt = [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0];
    let srs = SpatialRef::from_epsg(5187).unwrap();
    write_f32_tif(&dem, 16, 10, Some(&srs), Some(gt), Some(0.0), |x, y| {
        if x == 3 && y == 5 {
            -0.0_f32
        } else if x == 8 && y == 5 {
            f32::INFINITY
        } else if x == 12 && y == 5 {
            f32::NEG_INFINITY
        } else {
            10.0 + x as f32
        }
    });
    let grid = read_float_band(&dem).unwrap();
    let slope = slope_degrees(&grid, 1.0).unwrap();
    for (cx, cy) in [(3_usize, 5_usize), (8, 5), (12, 5)] {
        for dy in (cy - 1)..=(cy + 1) {
            for dx in (cx - 1)..=(cx + 1) {
                assert!(slope[dy * 16 + dx].is_nan(), "({dx},{dy}) near ({cx},{cy}) must be NaN");
            }
        }
    }
    assert!((f64::from(slope[2 * 16 + 2]) - 45.0).abs() < 1e-3);

    // Direct DemGrid with no_data = Some(-0.0) also matches +0.0 cells.
    let mut neg_zero_grid = grid.clone();
    neg_zero_grid.info.no_data = Some(-0.0_f32);
    neg_zero_grid.values[5 * 16 + 3] = 0.0_f32;
    let slope2 = slope_degrees(&neg_zero_grid, 1.0).unwrap();
    assert!(slope2[5 * 16 + 3].is_nan());
}

#[test]
fn compound_geographic_crs_detected_and_projected_linear_units_applied() {
    let dir = tempfile::tempdir().unwrap();
    let deg = 0.001_f64;
    let gt = [129.2, deg, 0.0, 35.85, 0.0, -deg];

    // Compound geographic + vertical CRS (Copernicus DEM EPSG:4326+3855 & WKT1 COMPD_CS).
    let comp_geo = SpatialRef::from_definition("EPSG:4326+3855").expect("EPSG:4326+3855");
    let comp_path = dir.path().join("copernicus_4326_3855.tif");
    write_f32_tif(&comp_path, 8, 8, Some(&comp_geo), Some(gt), Some(-9999.0), |x, _| {
        100.0 + x as f32 * 50.0
    });
    let grid = read_float_band(&comp_path).unwrap();
    assert!(grid.info.is_geographic, "EPSG:4326+3855 must be detected as geographic");
    let win = read_float_window(&comp_path, [129.2, 35.842, 129.208, 35.85], 8).unwrap();
    assert!(win.info.is_geographic);

    let comp_wkt = r#"COMPD_CS["WGS 84 + EGM96",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]],VERT_CS["EGM96 height",VERT_DATUM["EGM96 geoid",2005],UNIT["metre",1]]]"#;
    let comp_wkt_srs = SpatialRef::from_definition(comp_wkt).unwrap();
    let comp_wkt_path = dir.path().join("comp_wkt.tif");
    write_f32_tif(&comp_wkt_path, 6, 6, Some(&comp_wkt_srs), Some(gt), None, |x, _| x as f32);
    assert!(read_float_band(&comp_wkt_path).unwrap().info.is_geographic);

    let slope = slope_degrees(&grid, 1.0).unwrap();
    let lat_rad = (gt[3] + gt[5] * 4.5).to_radians();
    let expected = (50.0 / (deg * METRES_PER_DEGREE * lat_rad.cos().abs())).atan().to_degrees();
    assert!((f64::from(slope[4 * 8 + 4]) - expected).abs() < 1e-3);

    // Compound projected + vertical CRS must NOT be misclassified as geographic.
    let comp_proj = SpatialRef::from_definition("EPSG:5187+3855").expect("EPSG:5187+3855");
    let comp_proj_path = dir.path().join("proj_5187_3855.tif");
    let gt_m = [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0];
    write_f32_tif(&comp_proj_path, 6, 6, Some(&comp_proj), Some(gt_m), None, |x, _| x as f32);
    let pgrid = read_float_band(&comp_proj_path).unwrap();
    assert!(!pgrid.info.is_geographic, "EPSG:5187+3855 is projected, not geographic");

    // Projected CRS in international feet (0.3048 m/ft): dz = 1 m per 1 ft cell -> slope atan(1/0.3048).
    let foot_wkt = r#"PROJCS["Test_Foot",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",129],PARAMETER["scale_factor",1],PARAMETER["false_easting",0],PARAMETER["false_northing",0],UNIT["foot",0.3048]]"#;
    let foot_srs = SpatialRef::from_definition(foot_wkt).unwrap();
    let foot_path = dir.path().join("proj_feet.tif");
    write_f32_tif(&foot_path, 6, 6, Some(&foot_srs), Some(gt_m), None, |x, _| 10.0 + x as f32);
    let fgrid = read_float_band(&foot_path).unwrap();
    assert!(!fgrid.info.is_geographic);
    let fslope = slope_degrees(&fgrid, 1.0).unwrap();
    let expected_ft = (1.0 / 0.3048_f64).atan().to_degrees();
    assert!((f64::from(fslope[3 * 6 + 3]) - expected_ft).abs() < 1e-3);
}

#[test]
fn geotransform_missing_singular_south_up_inverted_x_and_rotated() {
    let dir = tempfile::tempdir().unwrap();
    let srs = SpatialRef::from_epsg(5187).unwrap();

    // Missing geotransform fails closed in BOTH read_float_band and read_float_window.
    let no_gt = dir.path().join("no_gt.tif");
    write_f32_tif(&no_gt, 8, 8, Some(&srs), None, None, |x, _| x as f32);
    assert!(read_float_band(&no_gt).is_err(), "missing geotransform must fail closed");
    assert!(read_float_window(&no_gt, [0.0, 0.0, 8.0, 8.0], 8).is_err());

    // Singular geotransform fails closed in BOTH read_float_band and read_float_window.
    let sing = dir.path().join("singular.tif");
    write_f32_tif(&sing, 8, 8, Some(&srs), Some([0.0, 1.0, 0.0, 0.0, 0.0, 0.0]), None, |x, _| x as f32);
    assert!(read_float_band(&sing).is_err());
    assert!(read_float_window(&sing, [0.0, -8.0, 8.0, 0.0], 8).is_err());

    // South-up (gt[5] > 0): band, window, and slope all succeed accurately.
    let south_gt = [200_000.0, 2.0, 0.0, 500_000.0, 0.0, 2.0];
    let south = dir.path().join("south_up.tif");
    write_f32_tif(&south, 10, 10, Some(&srs), Some(south_gt), None, |_, y| 50.0 + (y as f32) * 2.0);
    let sg = read_float_band(&south).unwrap();
    let sw = read_float_window(&south, [200_004.0, 500_004.0, 200_016.0, 500_016.0], 4).unwrap();
    let (ox0, oy0) = sw.info.geotransform.apply(0.0, 0.0);
    let (ox1, oy1) = sw.info.geotransform.apply(sw.info.width as f64, sw.info.height as f64);
    assert!((ox0 - 200_004.0).abs() < 1e-6 && (oy0 - 500_004.0).abs() < 1e-6);
    assert!((ox1 - 200_016.0).abs() < 1e-6 && (oy1 - 500_016.0).abs() < 1e-6);
    assert!((f64::from(slope_degrees(&sg, 1.0).unwrap()[5 * 10 + 5]) - 45.0).abs() < 1e-3);

    // Inverted-X (gt[1] < 0): band, window, and slope all succeed accurately.
    let invx_gt = [200_020.0, -2.0, 0.0, 500_000.0, 0.0, -2.0];
    let invx = dir.path().join("inverted_x.tif");
    write_f32_tif(&invx, 10, 10, Some(&srs), Some(invx_gt), None, |x, _| 50.0 + (x as f32) * 2.0);
    let ig = read_float_band(&invx).unwrap();
    let iw = read_float_window(&invx, [200_004.0, 499_984.0, 200_016.0, 499_996.0], 6).unwrap();
    assert_eq!((iw.info.width, iw.info.height), (6, 6));
    assert!((f64::from(slope_degrees(&ig, 1.0).unwrap()[5 * 10 + 5]) - 45.0).abs() < 1e-3);

    // Rotated/sheared: band and window succeed; Horn slope_degrees fails closed.
    let rot_gt = [200_000.0, 2.0, 0.5, 500_000.0, 0.5, -2.0];
    let rot = dir.path().join("rotated.tif");
    write_f32_tif(&rot, 10, 10, Some(&srs), Some(rot_gt), None, |x, y| (x + y) as f32);
    let rg = read_float_band(&rot).unwrap();
    assert!(read_float_window(&rot, [200_005.0, 499_985.0, 200_015.0, 499_995.0], 8).is_ok());
    assert!(slope_degrees(&rg, 1.0).is_err(), "rotated raster must fail closed in slope_degrees");

    // max_edge == 1 must be rejected (requires >= 2).
    assert!(read_float_window(&south, [200_000.0, 500_000.0, 200_020.0, 500_020.0], 1).is_err());
}

#[test]
fn multi_degree_geographic_latitude_variation_and_invalid_slope_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let srs = SpatialRef::from_epsg(4326).unwrap();
    // Covers 39.0 N down to 33.0 N (Korea latitude span) at 0.25 deg/cell.
    let deg = 0.25_f64;
    let gt = [126.0, deg, 0.0, 39.0, 0.0, -deg];
    let dem = dir.path().join("korea_33_39.tif");
    write_f32_tif(&dem, 10, 24, Some(&srs), Some(gt), None, |x, _| 100.0 + x as f32 * 1000.0);
    let grid = read_float_band(&dem).unwrap();
    let slope = slope_degrees(&grid, 1.0).unwrap();

    // Northern row (38.625 N) has smaller cos(lat) -> narrower E-W metres -> steeper slope than southern row (33.375 N).
    let north_slope = f64::from(slope[10 + 5]);
    let south_slope = f64::from(slope[22 * 10 + 5]);
    assert!(north_slope > south_slope + 0.1, "north={north_slope} south={south_slope}");
    for y in 1..23 {
        let lat_rad = (gt[3] + gt[5] * (y as f64 + 0.5)).to_radians();
        let xres = deg * METRES_PER_DEGREE * lat_rad.cos().abs();
        let expected = (1000.0 / xres).atan().to_degrees();
        assert!((f64::from(slope[y * 10 + 5]) - expected).abs() < 1e-3, "row {y}");
    }

    // Invalid geotransform, out-of-range geographic latitude, overflow spacing, and MAX_RASTER_PIXELS cap.
    let mk = |gt: [f64; 6], is_geographic: bool| DemGrid {
        values: vec![1.0; 16],
        info: DemRasterInfo {
            width: 4, height: 4, geotransform: gt, projection_wkt: String::new(), no_data: None, is_geographic,
        },
    };
    assert!(slope_degrees(&mk([0.0, 0.0, 0.0, 0.0, 0.0, -1.0], false), 1.0).is_err());
    assert!(slope_degrees(&mk([0.0, 1.0, 0.0, 0.0, 0.0, 0.0], false), 1.0).is_err());
    assert!(slope_degrees(&mk([f64::NAN, 1.0, 0.0, 0.0, 0.0, -1.0], false), 1.0).is_err());
    assert!(slope_degrees(&mk([0.0, 1e308, 0.0, 0.0, 0.0, -1.0], false), 1.0).is_err());
    assert!(slope_degrees(&mk([129.0, 0.001, 0.0, 95.0, 0.0, -0.001], true), 1.0).is_err());
    assert!(slope_degrees(&mk([129.0, 0.001, 0.0, -91.0, 0.0, -0.001], true), 1.0).is_err());

    // Pixel cap rejection (> MAX_RASTER_PIXELS and checked_mul overflow).
    let huge = DemGrid {
        values: Vec::new(),
        info: DemRasterInfo {
            width: 8_001,
            height: 8_001,
            geotransform: [0.0, 1.0, 0.0, 0.0, 0.0, -1.0],
            projection_wkt: String::new(),
            no_data: None,
            is_geographic: false,
        },
    };
    assert!(slope_degrees(&huge, 1.0).is_err());
    let overflow = DemGrid {
        values: Vec::new(),
        info: DemRasterInfo { width: usize::MAX, height: 2, ..huge.info },
    };
    assert!(slope_degrees(&overflow, 1.0).is_err());
    assert!(checked_pixel_count(8_001, 8_001).is_err());
    assert!(checked_pixel_count(usize::MAX, 2).is_err());
    assert!(checked_pixel_count(0, 10).is_err());
}
