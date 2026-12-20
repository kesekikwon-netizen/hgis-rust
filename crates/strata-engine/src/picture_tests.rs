//! Pictures of the user read through GDAL: what the file is (size, where its pixels lie, its CRS) and the part a
//! view needs, read at the size it is shown at.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;

use super::{picture_info, read_picture};

/// A 4 × 2 picture of known colours: red, green, blue, white on the top row; black, grey, yellow, white below.
const PIXELS: [[u8; 3]; 8] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255], [0, 0, 0], [128, 128, 128], [255, 255, 0], [255, 255, 255]];

/// The picture in memory, three bands.
fn memory_picture(transform: Option<[f64; 6]>, epsg: Option<u32>) -> gdal::Dataset {
    let mut picture = DriverManager::get_driver_by_name("MEM").unwrap().create_with_band_type::<u8, _>("", 4, 2, 3).unwrap();
    for band in 0..3 {
        let values: Vec<u8> = PIXELS.iter().map(|pixel| pixel[band]).collect();
        picture.rasterband(band + 1).unwrap().write((0, 0), (4, 2), &mut Buffer::new((4, 2), values)).unwrap();
    }
    if let Some(transform) = transform {
        picture.set_geo_transform(&transform).unwrap();
    }
    if let Some(code) = epsg {
        picture.set_spatial_ref(&SpatialRef::from_epsg(code).unwrap()).unwrap();
    }
    picture
}

fn copy_as(picture: &gdal::Dataset, driver: &str, path: &Path) -> PathBuf {
    picture.create_copy(&DriverManager::get_driver_by_name(driver).unwrap(), path, &Default::default()).unwrap();
    path.to_path_buf()
}

/// A GeoTIFF names its own transform and CRS.
#[test]
fn a_geotiff_names_where_its_pixels_lie_and_its_crs() {
    let dir = tempfile::tempdir().unwrap();
    let gt = [219_000.0, 0.5, 0.0, 360_000.0, 0.0, -0.5];
    let tif = copy_as(&memory_picture(Some(gt), Some(5187)), "GTiff", &dir.path().join("plan.tif"));
    let info = picture_info(&tif).unwrap();
    assert_eq!((info.width, info.height, info.bands), (4, 2, 3));
    assert_eq!(info.transform, Some(gt));
    assert_eq!(info.epsg, Some(5187));
}

/// A JPEG with a world file beside it: the world file says where its pixels lie (a turned picture too); the
/// world file gives the centre of the first pixel, the transform its corner. A PNG with none has no transform.
#[test]
fn a_world_file_places_a_picture_and_none_leaves_it_unplaced() {
    let dir = tempfile::tempdir().unwrap();
    let jpg = copy_as(&memory_picture(None, None), "JPEG", &dir.path().join("scan.jpg"));
    // 0.5 m pixels turned by 30 degrees; the first pixel's centre at (219 100, 360 200).
    let (a, d, b, e) = (0.5 * 30_f64.to_radians().cos(), 0.5 * 30_f64.to_radians().sin(), 0.5 * 30_f64.to_radians().sin(), -0.5 * 30_f64.to_radians().cos());
    std::fs::write(dir.path().join("scan.jgw"), format!("{a}\n{d}\n{b}\n{e}\n219100\n360200\n")).unwrap();
    let info = picture_info(&jpg).unwrap();
    let gt = info.transform.expect("the world file");
    let want = [219_100.0 - a / 2.0 - b / 2.0, a, b, 360_200.0 - d / 2.0 - e / 2.0, d, e];
    assert!((0..6).all(|i| (gt[i] - want[i]).abs() < 1e-6), "{gt:?} against {want:?}");
    assert_eq!(info.epsg, None);

    let png = copy_as(&memory_picture(None, None), "PNG", &dir.path().join("photo.png"));
    assert_eq!(picture_info(&png).unwrap().transform, None);
}

/// The whole picture at its size is its pixels, opaque; at half its size each 2×2 block is averaged
/// (`GRIORA_Average`, `GeorefPixelWindow.cpp:36-41`) so thin scanned ink lines remain visible.
#[test]
fn a_window_is_read_at_the_size_it_is_shown_at() {
    let dir = tempfile::tempdir().unwrap();
    let tif = copy_as(&memory_picture(Some([0.0, 1.0, 0.0, 2.0, 0.0, -1.0]), None), "GTiff", &dir.path().join("plan.tif"));
    let whole = read_picture(&tif, [0, 0, 4, 2], [4, 2]).unwrap();
    let want: Vec<u8> = PIXELS.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect();
    assert_eq!(whole, want);
    let half = read_picture(&tif, [0, 0, 4, 2], [2, 1]).unwrap();
    // Left 2×2: avg([255,0,0],[0,255,0],[0,0,0],[128,128,128]) = [96, 96, 32];
    // Right 2×2: avg([0,0,255],[255,255,255],[255,255,0],[255,255,255]) = [191, 191, 191].
    assert_eq!(half, [96, 96, 32, 255, 191, 191, 191, 255]);
    let corner = read_picture(&tif, [2, 1, 2, 1], [2, 1]).unwrap();
    assert_eq!(corner, [255, 255, 0, 255, 255, 255, 255, 255]);
}

/// A file GDAL cannot read as a picture is an error.
#[test]
fn a_broken_picture_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.jpg");
    std::fs::write(&path, b"no picture").unwrap();
    assert!(picture_info(&path).is_err());
}

/// H-02: a picture with an ESRI `.prj` sidecar omitting `AUTHORITY["EPSG",...]` must still
/// resolve its EPSG code through `auto_identify_epsg()` / ESRI WKT parsing.
#[test]
fn esri_prj_sidecar_without_epsg_authority_is_identified() {
    let dir = tempfile::tempdir().unwrap();
    let jpg = copy_as(&memory_picture(None, None), "JPEG", &dir.path().join("esri_plan.jpg"));
    std::fs::write(dir.path().join("esri_plan.jgw"), "1.0\n0.0\n0.0\n-1.0\n200000.5\n599999.5\n").unwrap();
    let esri_5187 = r#"PROJCS["Korea_2000_Korea_East_Belt_2010",GEOGCS["GCS_Korea_2000",DATUM["D_Korea_2000",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",200000.0],PARAMETER["False_Northing",600000.0],PARAMETER["Central_Meridian",129.0],PARAMETER["Scale_Factor",1.0],PARAMETER["Latitude_Of_Origin",38.0],UNIT["Meter",1.0]]"#;
    std::fs::write(dir.path().join("esri_plan.prj"), esri_5187).unwrap();

    let info = picture_info(&jpg).expect("picture info");
    assert_eq!(info.epsg, Some(5187), "ESRI .prj sidecar without AUTHORITY must resolve to EPSG:5187");
}

/// P2-2: a corrupt `.prj` sidecar must not fail `picture_info`; it falls back to `epsg: None`.
#[test]
fn corrupt_prj_sidecar_falls_back_to_none_epsg() {
    let dir = tempfile::tempdir().unwrap();
    let jpg = copy_as(&memory_picture(None, None), "JPEG", &dir.path().join("bad_prj.jpg"));
    std::fs::write(dir.path().join("bad_prj.jgw"), "1.0\n0.0\n0.0\n-1.0\n200000.5\n599999.5\n").unwrap();
    std::fs::write(dir.path().join("bad_prj.prj"), "NOT VALID WKT {{{{").unwrap();

    let info = picture_info(&jpg).expect("corrupt .prj must fall back cleanly");
    assert_eq!(info.epsg, None);
    assert!(info.transform.is_some());
}

/// C++ `GeorefPixelWindow.cpp:36-41`: downsampling uses `GRIORA_Average` so thin 1px black
/// ink lines on white scan paper stay visible instead of dropping out under nearest-neighbour.
#[test]
fn downsampling_preserves_thin_one_pixel_black_line_via_average() {
    let dir = tempfile::tempdir().unwrap();
    let mem = DriverManager::get_driver_by_name("MEM")
        .unwrap()
        .create_with_band_type::<u8, _>("", 8, 8, 3)
        .unwrap();
    // 8x8 white page with a 1px vertical black line along col 0.
    // Under NearestNeighbour 8x8 -> 2x2 samples cols 2 and 6 (both white -> line vanishes).
    // Under Average left half averages (0 + 3*255)/4 = 191.25 -> 191 (tolerance +-1 for rounding).
    let mut band_data = vec![255_u8; 64];
    for row in 0..8 {
        band_data[row * 8] = 0;
    }
    for band in 1..=3 {
        mem.rasterband(band)
            .unwrap()
            .write((0, 0), (8, 8), &mut Buffer::new((8, 8), band_data.clone()))
            .unwrap();
    }
    let tif = copy_as(&mem, "GTiff", &dir.path().join("thin_ink.tif"));
    let down = read_picture(&tif, [0, 0, 8, 8], [2, 2]).unwrap();
    // Exact derivation: (0 + 3 * 255) / 4 = 191.25 -> 191 (+-1 for GDAL rounding).
    for ch in 0..3 {
        assert!(
            (190..=192).contains(&down[ch]),
            "thin 1px black line expected 191+-1 under GRIORA_Average, got {:?} (ch {ch})",
            &down[0..4]
        );
    }
    assert_eq!(down[3], 255);
    assert_eq!(&down[4..8], &[255, 255, 255, 255], "white half must remain pure white");
}

/// C++ `GeorefPixelWindow.cpp:36-41`: palette-indexed bands cannot be averaged because
/// intermediate index numbers point to unrelated colours; they must remain nearest-neighbour.
#[test]
fn palette_indexed_raster_downsampling_stays_nearest_neighbour() {
    let dir = tempfile::tempdir().unwrap();
    let mem = DriverManager::get_driver_by_name("MEM")
        .unwrap()
        .create_with_band_type::<u8, _>("", 4, 4, 1)
        .unwrap();
    let mut table = gdal::raster::ColorTable::default();
    table.set_color_entry(0, &gdal::raster::ColorEntry::rgba(255, 0, 0, 255));
    table.set_color_entry(1, &gdal::raster::ColorEntry::rgba(0, 255, 0, 255));
    table.set_color_entry(2, &gdal::raster::ColorEntry::rgba(0, 0, 255, 255));
    mem.rasterband(1).unwrap().set_color_table(&table);
    let indices = [vec![0_u8; 8], vec![2_u8; 8]].concat();
    mem.rasterband(1)
        .unwrap()
        .write((0, 0), (4, 4), &mut Buffer::new((4, 4), indices))
        .unwrap();
    let tif = copy_as(&mem, "GTiff", &dir.path().join("palette.tif"));
    let down = read_picture(&tif, [0, 0, 4, 4], [1, 1]).unwrap();
    assert!(
        down == [255, 0, 0, 255] || down == [0, 0, 255, 255],
        "palette index must not average 0 and 2 into index 1 (green): got {down:?}"
    );
}

/// P0-3: invalid windows, zero sizes, >4096x4096 pixel budgets, and non-UInt8 (e.g. UInt16)
/// rasters must fail cleanly before allocating or clamping >8-bit samples to 255.
#[test]
fn read_picture_validates_bounds_budget_and_uint8_band_type() {
    let dir = tempfile::tempdir().unwrap();
    let tif = copy_as(&memory_picture(None, None), "GTiff", &dir.path().join("valid8.tif"));
    assert!(read_picture(&tif, [0, 0, 0, 2], [4, 2]).is_err(), "zero window width must fail");
    assert!(read_picture(&tif, [0, 0, 4, 2], [0, 2]).is_err(), "zero output width must fail");
    assert!(read_picture(&tif, [2, 0, 4, 2], [2, 2]).is_err(), "window past raster width must fail");
    assert!(read_picture(&tif, [0, 0, 4, 2], [5000, 5000]).is_err(), ">4096x4096 budget must fail");

    let mem16 = DriverManager::get_driver_by_name("MEM")
        .unwrap()
        .create_with_band_type::<u16, _>("", 4, 4, 3)
        .unwrap();
    for b in 1..=3 {
        mem16.rasterband(b).unwrap().write((0, 0), (4, 4), &mut Buffer::new((4, 4), vec![1024_u16; 16])).unwrap();
    }
    let tif16 = copy_as(&mem16, "GTiff", &dir.path().join("u16.tif"));
    assert!(read_picture(&tif16, [0, 0, 4, 4], [4, 4]).is_err(), "16-bit raster must not silently clamp to 255");
}

/// P1-4 + P1-2: 4th band with non-alpha interpretation (e.g. NIR) stays opaque, NoData collars
/// map to `alpha = 0`, and `PictureInfo::read_sample_nearest` samples at <= 32x32 nearest-neighbour.
#[test]
fn non_alpha_fourth_band_stays_opaque_and_nodata_collar_becomes_transparent() {
    let dir = tempfile::tempdir().unwrap();
    // 4-band RGB+NIR (band 4 Undefined, value 10): must remain opaque (alpha = 255), not 10!
    let mem4 = DriverManager::get_driver_by_name("MEM")
        .unwrap()
        .create_with_band_type::<u8, _>("", 4, 4, 4)
        .unwrap();
    for (b, val) in [(1, 80_u8), (2, 120), (3, 90), (4, 10)] {
        mem4.rasterband(b).unwrap().write((0, 0), (4, 4), &mut Buffer::new((4, 4), vec![val; 16])).unwrap();
    }
    mem4.rasterband(4).unwrap().set_color_interpretation(gdal::raster::ColorInterpretation::Undefined).unwrap();
    let nir = copy_as(&mem4, "GTiff", &dir.path().join("rgbnir.tif"));
    let px = read_picture(&nir, [0, 0, 4, 4], [4, 4]).unwrap();
    assert_eq!(&px[0..4], &[80, 120, 90, 255], "NIR band must not be treated as alpha");

    // 3-band RGB with NoData = 0 collar on top row and valid green [0, 140, 0] on bottom row.
    let mem_nd = DriverManager::get_driver_by_name("MEM")
        .unwrap()
        .create_with_band_type::<u8, _>("", 4, 2, 3)
        .unwrap();
    let r = vec![0, 0, 0, 0, 0, 0, 0, 0];
    let g = vec![0, 0, 0, 0, 140, 140, 140, 140];
    let b = vec![0, 0, 0, 0, 0, 0, 0, 0];
    for (idx, vals) in [(1, r), (2, g), (3, b)] {
        let mut band = mem_nd.rasterband(idx).unwrap();
        band.set_no_data_value(Some(0.0)).unwrap();
        band.write((0, 0), (4, 2), &mut Buffer::new((4, 2), vals)).unwrap();
    }
    let nd_tif = copy_as(&mem_nd, "GTiff", &dir.path().join("nodata.tif"));
    let got = read_picture(&nd_tif, [0, 0, 4, 2], [4, 2]).unwrap();
    assert_eq!(got[3], 0, "NoData [0,0,0] collar must have alpha = 0");
    assert_eq!(&got[16..20], &[0, 140, 0, 255], "valid pixel [0,140,0] must stay opaque");

    let sample = super::PictureInfo::read_sample_nearest(&nd_tif, [32, 32]).unwrap();
    assert_eq!(sample.len(), 4 * 2 * 4);
    assert_eq!(sample[3], 0, "nearest sample must also mask NoData collar to alpha = 0");
}
