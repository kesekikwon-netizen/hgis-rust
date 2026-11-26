//! Tests for `write_map_geotiff`, ported from `target/cpp-ref/tests/test_map_geotiff_export.cpp`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;

use gdal::raster::{ColorInterpretation, GdalDataType};
use gdal::Dataset;

use super::{write_map_geotiff, MapGeoTiffSpec, MAX_GEOTIFF_SIDE};

fn sample_rgb(width: usize, height: usize) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            if x < width / 2 {
                rgb.extend_from_slice(&[255, 0, 0]);
            } else {
                rgb.extend_from_slice(&[0, 0, 255]);
            }
            let _ = y;
        }
    }
    rgb
}

#[test]
fn writes_three_band_rgb_geotiff_with_crs_transform_and_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("측량 배경.tif");
    let gt = [200_000.0, 1.0, 0.0, 600_064.0, 0.0, -1.0];
    let spec = MapGeoTiffSpec { width: 64, height: 64, geo_transform: gt, epsg: 5187 };
    let rgb = sample_rgb(64, 64);
    let cancel = AtomicBool::new(false);

    write_map_geotiff(&out, &spec, &rgb, &cancel).expect("write map geotiff");

    let header = std::fs::read(&out).unwrap();
    assert!(header.len() >= 4 && (&header[..4] == b"II*\0" || &header[..4] == b"MM\0*"), "classic TIFF header");

    let ds = Dataset::open(&out).expect("open written geotiff");
    assert_eq!(ds.raster_size(), (64, 64));
    assert_eq!(ds.raster_count(), 3);
    for (idx, interp) in [(1, ColorInterpretation::RedBand), (2, ColorInterpretation::GreenBand), (3, ColorInterpretation::BlueBand)] {
        let band = ds.rasterband(idx).unwrap();
        assert_eq!(band.band_type(), GdalDataType::UInt8);
        assert_eq!(band.color_interpretation(), interp);
    }
    let got_gt = ds.geo_transform().unwrap();
    for i in 0..6 {
        assert!((got_gt[i] - gt[i]).abs() < 1e-9, "gt[{i}]: {got_gt:?}");
    }
    let srs = ds.spatial_ref().unwrap();
    assert_eq!(crate::spatial_ref_epsg(&srs), Some(5187));

    let r = ds.rasterband(1).unwrap().read_band_as::<u8>().unwrap().into_shape_and_vec().1;
    let g = ds.rasterband(2).unwrap().read_band_as::<u8>().unwrap().into_shape_and_vec().1;
    let b = ds.rasterband(3).unwrap().read_band_as::<u8>().unwrap().into_shape_and_vec().1;
    assert_eq!([r[32 * 64 + 16], g[32 * 64 + 16], b[32 * 64 + 16]], [255, 0, 0]);
    assert_eq!([r[32 * 64 + 48], g[32 * 64 + 48], b[32 * 64 + 48]], [0, 0, 255]);
}

#[test]
fn rejects_oversized_dimensions_and_preserves_existing_on_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("existing.tif");
    let original = b"existing user file".to_vec();
    std::fs::write(&out, &original).unwrap();

    let cancel = AtomicBool::new(false);
    let too_wide = MapGeoTiffSpec {
        width: MAX_GEOTIFF_SIDE + 1,
        height: 64,
        geo_transform: [200_000.0, 1.0, 0.0, 600_064.0, 0.0, -1.0],
        epsg: 5187,
    };
    assert!(write_map_geotiff(&out, &too_wide, &[], &cancel).is_err());

    let too_many = MapGeoTiffSpec {
        width: MAX_GEOTIFF_SIDE,
        height: MAX_GEOTIFF_SIDE,
        geo_transform: [200_000.0, 1.0, 0.0, 600_064.0, 0.0, -1.0],
        epsg: 5187,
    };
    assert!(write_map_geotiff(&out, &too_many, &[], &cancel).is_err());

    let valid = MapGeoTiffSpec {
        width: 16,
        height: 16,
        geo_transform: [200_000.0, 1.0, 0.0, 600_016.0, 0.0, -1.0],
        epsg: 5187,
    };
    let rgb = sample_rgb(16, 16);
    let canceled = AtomicBool::new(true);
    let err = write_map_geotiff(&out, &valid, &rgb, &canceled).unwrap_err();
    assert!(err.0.contains("취소"), "{}", err.0);
    assert_eq!(std::fs::read(&out).unwrap(), original);
    let entries: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(entries, vec!["existing.tif"], "no temp file left behind");
}
