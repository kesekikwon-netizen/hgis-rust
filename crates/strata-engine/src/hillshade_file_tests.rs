//! Tests for `run_hillshade_file`, ported from `target/cpp-ref/tests/test_dem_hillshade.cpp`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::AtomicBool;

use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::{Dataset, DriverManager};

use super::{hillshade_output_path, run_hillshade_file, HillshadeMode, HillshadeOptions};

fn write_dem_tif(path: &Path, w: usize, h: usize, epsg: u32, gt: [f64; 6], value: impl Fn(usize, usize) -> f32) {
    let drv = DriverManager::get_driver_by_name("GTiff").expect("GTiff");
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
    band.set_no_data_value(Some(-9999.0)).unwrap();
    band.write((0, 0), (w, h), &mut Buffer::new((w, h), data)).unwrap();
}

fn read_shade(path: &Path) -> (usize, usize, Option<f64>, Vec<u8>) {
    let ds = Dataset::open(path).expect("open hillshade");
    let (w, h) = ds.raster_size();
    let band = ds.rasterband(1).unwrap();
    let nd = band.no_data_value();
    let gray = band.read_band_as::<u8>().unwrap().into_shape_and_vec().1;
    (w, h, nd, gray)
}

#[test]
fn projected_dem_strips_match_whole_and_keep_nodata_halo_and_shaded_min_one() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("hills_5187.tif");
    write_dem_tif(&dem, 37, 23, 5187, [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0], |x, y| {
        if x == 10 && y == 10 {
            -9999.0
        } else {
            #[allow(clippy::cast_precision_loss)]
            let (xf, yf) = (x as f64, y as f64);
            #[allow(clippy::cast_possible_truncation)]
            {
                (50.0 + 8.0 * (xf * 0.4).sin() + 5.0 * (yf * 0.3).cos() + 0.2 * xf * yf) as f32
            }
        }
    });

    let whole = dir.path().join("whole.tif");
    let strips = dir.path().join("strips.tif");
    let cancel = AtomicBool::new(false);
    run_hillshade_file(&dem, &whole, &HillshadeOptions::default(), None, &cancel).expect("whole");
    run_hillshade_file(&dem, &strips, &HillshadeOptions::default(), Some(5), &cancel).expect("strips");

    let (w, h, nd, gray_whole) = read_shade(&whole);
    let (_, _, _, gray_strips) = read_shade(&strips);
    assert_eq!((w, h, nd), (37, 23, Some(0.0)));
    assert_eq!(gray_whole, gray_strips, "strip output must match whole output identically");
    // NoData 1px halo around (10, 10) must be 0.
    for dy in 9..=11 {
        for dx in 9..=11 {
            assert_eq!(gray_whole[dy * w + dx], 0, "halo ({dx},{dy})");
        }
    }
    // Outer border is 0; interior valid cells >= 1.
    assert_eq!(gray_whole[0], 0);
    assert!(gray_whole[5 * w + 5] >= 1);

    // Steep slope in single-source full shadow stays >= 1 so it is not treated as NoData.
    let steep = dir.path().join("steep.tif");
    write_dem_tif(&steep, 16, 16, 5187, [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0], |x, _| {
        #[allow(clippy::cast_precision_loss)]
        { (10.0 * x as f64) as f32 }
    });
    let steep_out = dir.path().join("steep_shade.tif");
    let opt = HillshadeOptions { mode: HillshadeMode::Single, azimuth_deg: 270.0, altitude_deg: 10.0, z_factor: 1.0 };
    run_hillshade_file(&steep, &steep_out, &opt, None, &cancel).expect("steep shade");
    let (sw, sh, snd, sgray) = read_shade(&steep_out);
    assert_eq!(snd, Some(0.0));
    for y in 1..sh - 1 {
        for x in 1..sw - 1 {
            assert!(sgray[y * sw + x] >= 1, "fully shaded cell ({x},{y}) must stay >= 1");
        }
    }
}

#[test]
fn geographic_4326_dem_applies_latitude_scale_and_strip_matches_whole() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("dem_4326.tif");
    let deg = 0.000_833_333_333_333_333_4_f64; // ~90 m in Korea
    write_dem_tif(&dem, 24, 20, 4326, [129.2, deg, 0.0, 35.85, 0.0, -deg], |x, y| {
        #[allow(clippy::cast_precision_loss)]
        { 100.0 + x as f32 * 5.0 + y as f32 * 3.0 }
    });
    let whole = dir.path().join("geo_whole.tif");
    let strips = dir.path().join("geo_strips.tif");
    let cancel = AtomicBool::new(false);
    run_hillshade_file(&dem, &whole, &HillshadeOptions::default(), None, &cancel).expect("geo whole");
    run_hillshade_file(&dem, &strips, &HillshadeOptions::default(), Some(4), &cancel).expect("geo strips");

    let (w, _h, nd, gw) = read_shade(&whole);
    let (_, _, _, gs) = read_shade(&strips);
    assert_eq!(nd, Some(0.0));
    assert_eq!(gw, gs, "geographic strip output must match whole output");
    // Gentle slope (~5 m / 75 m ≈ 4 deg) must yield realistic mid-bright hillshade (~140..220),
    // NOT near-black 1/255 which happens when degree spacing isn't scaled to metres.
    let center = gw[10 * w + 12];
    assert!((120..=235).contains(&center), "expected realistic geographic hillshade, got {center}");
}

#[test]
fn hillshade_output_path_avoids_overwrites_and_cancel_leaves_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("dem").join("site.tif");
    let survey = dir.path().join("조사").join("survey.gpkg");
    std::fs::create_dir_all(dem.parent().unwrap()).unwrap();
    write_dem_tif(&dem, 10, 10, 5187, [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0], |x, _| {
        #[allow(clippy::cast_precision_loss)]
        { x as f32 }
    });

    assert_eq!(hillshade_output_path(&dem, None), dir.path().join("dem").join("site_hillshade.tif"));
    let first = hillshade_output_path(&dem, Some(&survey));
    assert_eq!(first, dir.path().join("조사").join("지형분석").join("site_hillshade.tif"));

    let canceled = AtomicBool::new(true);
    assert!(run_hillshade_file(&dem, &first, &HillshadeOptions::default(), None, &canceled).is_err());
    assert!(!first.exists(), "canceled run must leave no output file");

    let cancel = AtomicBool::new(false);
    run_hillshade_file(&dem, &first, &HillshadeOptions::default(), None, &cancel).expect("write first");
    assert!(first.exists());
    let second = hillshade_output_path(&dem, Some(&survey));
    assert_eq!(second, dir.path().join("조사").join("지형분석").join("site_hillshade_2.tif"));
}

/// P2-4: missing geotransform, non-finite options/geotransform, and exhausted output limit fail closed.
#[test]
fn missing_geotransform_and_invalid_options_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let no_gt = dir.path().join("no_gt.tif");
    let drv = DriverManager::get_driver_by_name("GTiff").expect("GTiff");
    {
        let ds = drv.create_with_band_type::<f32, _>(&no_gt, 8, 8, 1).unwrap();
        let mut band = ds.rasterband(1).unwrap();
        band.write((0, 0), (8, 8), &mut Buffer::new((8, 8), vec![10.0_f32; 64])).unwrap();
    }
    let out = dir.path().join("out_no_gt.tif");
    let cancel = AtomicBool::new(false);
    assert!(
        run_hillshade_file(&no_gt, &out, &HillshadeOptions::default(), None, &cancel).is_err(),
        "missing geo_transform must fail instead of falling back to 1m"
    );

    let dem = dir.path().join("valid.tif");
    write_dem_tif(&dem, 8, 8, 5187, [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0], |x, _| x as f32);
    let bad_opt = HillshadeOptions { z_factor: f64::NAN, ..HillshadeOptions::default() };
    assert!(
        run_hillshade_file(&dem, &dir.path().join("nan.tif"), &bad_opt, None, &cancel).is_err(),
        "NaN z_factor must fail closed"
    );
    let neg_z = HillshadeOptions { z_factor: 0.0, ..HillshadeOptions::default() };
    assert!(
        run_hillshade_file(&dem, &dir.path().join("zero_z.tif"), &neg_z, None, &cancel).is_err(),
        "non-positive z_factor must fail closed"
    );
    // Rotated geotransform and non-finite geotransform fail closed.
    assert!(super::validate::validate_geo_transform([0.0, 1.0, 0.2, 0.0, 0.0, -1.0]).is_err());
    assert!(super::validate::validate_geo_transform([f64::NAN, 1.0, 0.0, 0.0, 0.0, -1.0]).is_err());

    // Exhausted output suffix limit returns Err instead of colliding with an existing file.
    let survey = dir.path().join("survey").join("s.gpkg");
    let out_dir = dir.path().join("survey").join("지형분석");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(out_dir.join("valid_hillshade.tif"), b"1").unwrap();
    std::fs::write(out_dir.join("valid_hillshade_2.tif"), b"2").unwrap();
    std::fs::write(out_dir.join("valid_hillshade_3.tif"), b"3").unwrap();
    assert!(
        super::validate::hillshade_output_path_bounded(&dem, Some(&survey), 3).is_err(),
        "exceeding output suffix cap must return Err"
    );
}
