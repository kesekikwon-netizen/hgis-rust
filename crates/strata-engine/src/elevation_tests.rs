//! Elevation files brought to one grid of the work CRS. The files are written here through the same GDAL
//! driver the NGII public DEM comes in (HFA, `.img`), in its CRS (EPSG:5179) and cell size (90 m).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;

use super::{check_elevation_file, read_elevation_grid, ElevationGrid};
use crate::Transformer;

const CELL: f64 = 90.0;
/// The north-west corner of the real sheet 35901 (경주).
const ORIGIN: [f64; 2] = [1_135_080.0, 1_779_480.0];
const SIZE: (usize, usize) = (40, 30);

fn write_dem(path: &Path, origin: [f64; 2], height: impl Fn(f64, f64) -> f32) {
    write_raster(path, "HFA", Some(5179), origin, height);
}

/// A raster of heights written through a GDAL driver, with or without a CRS.
#[allow(clippy::cast_precision_loss)]
fn write_raster(path: &Path, driver: &str, epsg: Option<u32>, origin: [f64; 2], height: impl Fn(f64, f64) -> f32) {
    let driver = DriverManager::get_driver_by_name(driver).expect("the driver is in the build");
    let mut file = driver.create_with_band_type::<f32, _>(path, SIZE.0, SIZE.1, 1).unwrap();
    file.set_geo_transform(&[origin[0], CELL, 0.0, origin[1], 0.0, -CELL]).unwrap();
    if let Some(epsg) = epsg {
        file.set_spatial_ref(&SpatialRef::from_epsg(epsg).unwrap()).unwrap();
    }
    let mut cells = Vec::with_capacity(SIZE.0 * SIZE.1);
    for row in 0..SIZE.1 {
        for col in 0..SIZE.0 {
            cells.push(height(origin[0] + (col as f64 + 0.5) * CELL, origin[1] - (row as f64 + 0.5) * CELL));
        }
    }
    let mut band = file.rasterband(1).unwrap();
    band.set_no_data_value(Some(-9999.0)).unwrap();
    band.write((0, 0), SIZE, &mut Buffer::new(SIZE, cells)).unwrap();
}

/// The centre of every cell of the grid, back in the CRS of the files, with its height and light.
#[allow(clippy::cast_precision_loss)]
fn cells_in_5179(grid: &ElevationGrid) -> Vec<([f64; 2], f32, u8)> {
    let back = Transformer::new(5187, 5179).unwrap();
    let mut cells = Vec::new();
    for row in 0..grid.height {
        for col in 0..grid.width {
            let centre = [grid.left + (col as f64 + 0.5) * grid.cell, grid.top - (row as f64 + 0.5) * grid.cell];
            let at = row * grid.width + col;
            cells.push((back.transform(centre).unwrap(), grid.heights[at], grid.shade[at]));
        }
    }
    cells
}

/// How many cells a point lies inside the box of a file written at `origin` (negative: outside).
#[allow(clippy::cast_precision_loss)]
fn cells_inside(origin: [f64; 2], p: [f64; 2]) -> f64 {
    let (east, south) = (origin[0] + SIZE.0 as f64 * CELL, origin[1] - SIZE.1 as f64 * CELL);
    (p[0] - origin[0]).min(east - p[0]).min(origin[1] - p[1]).min(p[1] - south) / CELL
}

/// A plane keeps its height under bilinear resampling, so every cell well inside the file must hold the
/// height of the plane at its own place: a grid put one cell aside would be 1.8 m off. Outside there is
/// nothing.
#[test]
fn a_dem_is_brought_to_the_work_crs_cell_by_cell() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("35901.img");
    let plane = |x: f64, y: f64| 100.0 + 0.02 * (x - ORIGIN[0]) + 0.01 * (ORIGIN[1] - y);
    #[allow(clippy::cast_possible_truncation)]
    write_dem(&file, ORIGIN, |x, y| plane(x, y) as f32);

    let grid = read_elevation_grid(&[file], 5187, 1.0).unwrap();
    assert!((grid.cell - CELL).abs() < 1e-9, "the cells keep the size of the file's: {}", grid.cell);
    assert_eq!((grid.heights.len(), grid.shade.len()), (grid.width * grid.height, grid.width * grid.height));
    let cells = cells_in_5179(&grid);
    let inside: Vec<_> = cells.iter().filter(|(p, _, _)| cells_inside(ORIGIN, *p) >= 2.0).collect();
    assert!(inside.len() > 800, "most of the 1200 cells are well inside: {}", inside.len());
    for (p, height, _) in &inside {
        assert!((f64::from(*height) - plane(p[0], p[1])).abs() < 0.05, "at {p:?}: {height} for {}", plane(p[0], p[1]));
    }
    // The two systems stand 0.9 degrees askew here, so the grid has corners the file does not reach.
    let outside: Vec<_> = cells.iter().filter(|(p, _, _)| cells_inside(ORIGIN, *p) <= -0.25).collect();
    assert!(!outside.is_empty(), "the grid has cells beside the file");
    assert!(outside.iter().all(|(_, height, shade)| height.is_nan() && *shade == 0), "{outside:?}");
    // The box of the grid, for the map: [min x, min y, max x, max y].
    #[allow(clippy::cast_precision_loss)]
    let extent = [grid.left, grid.top - grid.height as f64 * grid.cell, grid.left + grid.width as f64 * grid.cell, grid.top];
    assert_eq!(grid.extent(), extent);
}

/// Cells the file marks as empty stay empty: they are no heights to draw or to mix into their neighbours.
#[test]
fn empty_cells_stay_empty() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sea.img");
    let hole = |x: f64, y: f64| (x - ORIGIN[0]) > 20.0 * CELL && (ORIGIN[1] - y) > 15.0 * CELL;
    write_dem(&file, ORIGIN, |x, y| if hole(x, y) { -9999.0 } else { 250.0 });

    let grid = read_elevation_grid(&[file], 5187, 1.0).unwrap();
    let cells = cells_in_5179(&grid);
    let deep: Vec<_> = cells.iter().filter(|(p, _, _)| cells_inside(ORIGIN, *p) >= 2.0 && (p[0] - ORIGIN[0]) > 22.0 * CELL && (ORIGIN[1] - p[1]) > 17.0 * CELL).collect();
    assert!(deep.len() > 100 && deep.iter().all(|(_, height, _)| height.is_nan()), "{} cells of the hole", deep.len());
    assert!(cells.iter().filter(|(_, height, _)| !height.is_nan()).all(|(_, height, _)| (*height - 250.0).abs() < 0.01), "no empty value is mixed in");
}

/// Two sheets side by side become one grid without a gap along their common edge.
#[test]
fn two_sheets_become_one_grid() {
    let dir = tempfile::tempdir().unwrap();
    let (west, east) = (dir.path().join("35901.img"), dir.path().join("35902.img"));
    #[allow(clippy::cast_precision_loss)]
    let east_origin = [ORIGIN[0] + SIZE.0 as f64 * CELL, ORIGIN[1]];
    write_dem(&west, ORIGIN, |_, _| 100.0);
    write_dem(&east, east_origin, |_, _| 300.0);

    let grid = read_elevation_grid(&[west, east], 5187, 1.0).unwrap();
    assert!(grid.width >= 2 * SIZE.0 && grid.width <= 2 * SIZE.0 + 3, "both sheets side by side: {}", grid.width);
    let cells = cells_in_5179(&grid);
    let of = |origin: [f64; 2]| cells.iter().filter(move |(p, _, _)| cells_inside(origin, *p) >= 1.0).map(|(_, height, _)| *height).collect::<Vec<f32>>();
    assert!(of(ORIGIN).len() > 900 && of(ORIGIN).iter().all(|h| (*h - 100.0).abs() < 0.01));
    assert!(of(east_origin).len() > 900 && of(east_origin).iter().all(|h| (*h - 300.0).abs() < 0.01));
    // Along a row through the middle there is no empty cell between the first and the last height.
    let row = &grid.heights[(grid.height / 2) * grid.width..(grid.height / 2 + 1) * grid.width];
    let (first, last) = (row.iter().position(|h| !h.is_nan()).unwrap(), row.iter().rposition(|h| !h.is_nan()).unwrap());
    assert!(last - first >= 2 * SIZE.0 - 3 && row[first..=last].iter().all(|h| !h.is_nan()));
}

/// The light comes from the north-west, 45 degrees high (`BasemapOps.cpp:2072`): level ground is lit by
/// sin 45 degrees of full light, a slope that faces the light is brighter and one that faces away darker.
#[test]
fn a_slope_towards_the_light_is_brighter() {
    let dir = tempfile::tempdir().unwrap();
    let light = |name: &str, height: &dyn Fn(f64, f64) -> f64| {
        let file = dir.path().join(name);
        #[allow(clippy::cast_possible_truncation)]
        write_dem(&file, ORIGIN, |x, y| height(x, y) as f32);
        let grid = read_elevation_grid(&[file], 5187, 1.0).unwrap();
        let inside: Vec<f64> = cells_in_5179(&grid).iter().filter(|(p, _, _)| cells_inside(ORIGIN, *p) >= 3.0).map(|(_, _, shade)| f64::from(*shade)).collect();
        #[allow(clippy::cast_precision_loss)]
        let mean = inside.iter().sum::<f64>() / inside.len() as f64;
        (mean, inside.iter().copied().fold(f64::INFINITY, f64::min), inside.iter().copied().fold(f64::NEG_INFINITY, f64::max))
    };
    let level = light("level.img", &|_, _| 50.0);
    // Heights that grow towards the south-east: the ground faces north-west.
    let facing = light("facing.img", &|x, y| 0.3 * (x - ORIGIN[0]) + 0.3 * (ORIGIN[1] - y));
    let away = light("away.img", &|x, y| 5000.0 - 0.3 * (x - ORIGIN[0]) - 0.3 * (ORIGIN[1] - y));
    assert!((level.1 - level.2).abs() < 0.5 && (179.0..=182.0).contains(&level.0), "level ground: {level:?}");
    assert!(facing.0 > level.0 + 20.0 && away.0 < level.0 - 20.0, "facing {facing:?}, level {level:?}, away {away:?}");
}

/// What is no elevation raster is refused with words, not with a grid of nothing.
#[test]
fn what_is_no_elevation_raster_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("note.img");
    std::fs::write(&text, "not a raster").unwrap();
    assert!(read_elevation_grid(&[text], 5187, 1.0).is_err());
    assert!(read_elevation_grid(&[], 5187, 1.0).is_err());
    assert!(read_elevation_grid(&[dir.path().join("missing.img")], 5187, 1.0).is_err());
}

/// 「수직과장」 (`BasemapOps.cpp:2073-2075`, zFactor 0.1 to 5): heights count that many times for the light,
/// so a slope away from the light darkens and one towards it brightens; level ground and the heights
/// themselves stay as they are.
#[test]
fn exaggerated_heights_deepen_the_relief() {
    let dir = tempfile::tempdir().unwrap();
    let mean_light = |name: &str, z_factor: f64, height: &dyn Fn(f64, f64) -> f64| {
        let file = dir.path().join(name);
        #[allow(clippy::cast_possible_truncation)]
        write_dem(&file, ORIGIN, |x, y| height(x, y) as f32);
        let grid = read_elevation_grid(&[file], 5187, z_factor).unwrap();
        let inside: Vec<(f64, f64)> = cells_in_5179(&grid).iter().filter(|(p, _, _)| cells_inside(ORIGIN, *p) >= 3.0).map(|(_, height, shade)| (f64::from(*shade), f64::from(*height))).collect();
        #[allow(clippy::cast_precision_loss)]
        let count = inside.len() as f64;
        (inside.iter().map(|cell| cell.0).sum::<f64>() / count, inside.iter().map(|cell| cell.1).sum::<f64>() / count)
    };
    // A gentle slope (1 in 20) that faces away from the light, and the same slope facing it.
    let away = |x: f64, y: f64| 500.0 - 0.05 * (x - ORIGIN[0]) - 0.05 * (ORIGIN[1] - y);
    let facing = |x: f64, y: f64| 0.05 * (x - ORIGIN[0]) + 0.05 * (ORIGIN[1] - y);
    let (plain, tall) = (mean_light("away1.img", 1.0, &away), mean_light("away3.img", 3.0, &away));
    assert!(tall.0 < plain.0 - 5.0, "away from the light: {plain:?} then {tall:?}");
    assert!((tall.1 - plain.1).abs() < 1e-6, "the heights are not changed");
    let (plain, tall) = (mean_light("facing1.img", 1.0, &facing), mean_light("facing3.img", 3.0, &facing));
    assert!(tall.0 > plain.0 + 5.0, "towards the light: {plain:?} then {tall:?}");
    let (plain, tall) = (mean_light("level1.img", 1.0, &|_, _| 50.0), mean_light("level3.img", 3.0, &|_, _| 50.0));
    assert!((tall.0 - plain.0).abs() < 0.5, "level ground: {plain:?} then {tall:?}");
}

/// The C++ takes a DEM file of the user as an ERDAS image or a GeoTIFF (`MainWindow.cpp:1691`,
/// 「국토지리원 DEM (*.img *.tif *.tiff)」): a GeoTIFF is read into the same grid as the image.
#[test]
fn a_geotiff_dem_is_read_as_an_image_is() {
    let dir = tempfile::tempdir().unwrap();
    let (image, tiff) = (dir.path().join("dem.img"), dir.path().join("dem.tif"));
    let slope = |x: f64, y: f64| 100.0 + 0.02 * (x - ORIGIN[0]) + 0.01 * (ORIGIN[1] - y);
    #[allow(clippy::cast_possible_truncation)]
    for (path, driver) in [(&image, "HFA"), (&tiff, "GTiff")] {
        write_raster(path, driver, Some(5179), ORIGIN, |x, y| slope(x, y) as f32);
    }
    let (from_image, from_tiff) = (read_elevation_grid(&[image], 5187, 1.0).unwrap(), read_elevation_grid(&[tiff], 5187, 1.0).unwrap());
    assert_eq!((from_tiff.left, from_tiff.top, from_tiff.width, from_tiff.height), (from_image.left, from_image.top, from_image.width, from_image.height));
    assert_eq!(from_tiff.shade, from_image.shade);
    assert!(from_tiff.heights.iter().zip(&from_image.heights).all(|(a, b)| (a.is_nan() && b.is_nan()) || a == b));
}

/// Before a file of the user becomes the DEM of the map it is looked at, without reading its heights
/// (`BasemapOps.cpp:2001-2014`: the file is there, GDAL opens it, it has a band). A raster without a
/// CRS cannot be brought to the work CRS and is refused here with the reason.
#[test]
fn a_file_is_looked_at_before_it_becomes_the_dem() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("good.img");
    write_dem(&good, ORIGIN, |_, _| 10.0);
    assert!(check_elevation_file(&good).is_ok());

    let no_crs = dir.path().join("no-crs.img");
    write_raster(&no_crs, "HFA", None, ORIGIN, |_, _| 10.0);
    assert!(check_elevation_file(&no_crs).is_err(), "no CRS");
    let text = dir.path().join("note.img");
    std::fs::write(&text, "not a raster").unwrap();
    assert!(check_elevation_file(&text).is_err());
    assert!(check_elevation_file(&dir.path().join("missing.img")).is_err());
}

/// C-06: an EPSG:4326 geographic DEM (degree pixel spacing) must compute its target-CRS cell size
/// in metres instead of dividing metre bounds by degree spacing and failing MAX_SIDE.
#[test]
fn epsg4326_dem_opens_into_projected_work_crs() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("geo4326.tif");
    let driver = DriverManager::get_driver_by_name("GTiff").expect("GTiff");
    let (w, h) = (30_usize, 24_usize);
    let deg = 0.000_833_333_333_333_333_4_f64; // ~3 arc-seconds (~90 m in Korea)
    let mut ds = driver.create_with_band_type::<f32, _>(&file, w, h, 1).unwrap();
    ds.set_geo_transform(&[129.20, deg, 0.0, 35.85, 0.0, -deg]).unwrap();
    ds.set_spatial_ref(&SpatialRef::from_epsg(4326).unwrap()).unwrap();
    let mut cells = Vec::with_capacity(w * h);
    for row in 0..h {
        for col in 0..w {
            #[allow(clippy::cast_precision_loss)]
            cells.push(100.0_f32 + col as f32 * 2.0 + row as f32);
        }
    }
    let mut band = ds.rasterband(1).unwrap();
    band.set_no_data_value(Some(-9999.0)).unwrap();
    band.write((0, 0), (w, h), &mut Buffer::new((w, h), cells)).unwrap();
    drop(ds);

    let grid = read_elevation_grid(&[file], 5187, 1.0).expect("EPSG:4326 DEM opens into EPSG:5187");
    assert!((50.0..=120.0).contains(&grid.cell), "target metre cell size expected ~75-95m, got {}", grid.cell);
    assert!(grid.width >= 20 && grid.width <= 60, "reasonable projected width: {}", grid.width);
    assert!(grid.height >= 16 && grid.height <= 60, "reasonable projected height: {}", grid.height);
    assert!(grid.heights.iter().any(|z| z.is_finite() && *z > 100.0));
}

/// P2-3: geographic target CRS is rejected and zero-size rasters fail before `transform_coords`.
#[test]
fn geographic_target_crs_and_zero_dimension_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("dem_5179.img");
    write_dem(&file, ORIGIN, |_, _| 100.0);
    let err = read_elevation_grid(&[file], 4326, 1.0).unwrap_err();
    assert!(err.0.contains("projected"), "expected projected CRS error, got: {}", err.0);

    let src = SpatialRef::from_epsg(5179).unwrap();
    let dst = SpatialRef::from_epsg(5187).unwrap();
    let to = gdal::spatial_ref::CoordTransform::new(&src, &dst).unwrap();
    let gt = [ORIGIN[0], CELL, 0.0, ORIGIN[1], 0.0, -CELL];
    let zero_err = super::target_cell_side(&src, &dst, &to, gt, 0, 10, [0.0, 0.0, 100.0, 100.0]).unwrap_err();
    assert!(zero_err.0.contains("empty"), "expected empty raster error, got: {}", zero_err.0);
}
