//! GDAL float32 DEM band/window reader and Horn 3x3 slope calculation
//! (`target/cpp-ref/src/core/DemAnalyzer.h`, `DemAnalyzer.cpp:18-45,56-204,243-263`).
//!
//! Window extents are `f64` in the raster's own CRS (projected metres or geographic degrees).
//! For geographic rasters (`is_geographic`), `slope_degrees` scales row cell spacing using
//! `111_320.0 * cos(lat)` horizontally and `111_320.0` vertically (`hillshade_file.rs:101-109`).

use std::path::Path;

use gdal::raster::RasterBand;
use gdal::{Dataset, GeoTransformEx};

use crate::EngineError;

/// Mean metres per degree of latitude (WGS84 / GDAL `gdaldem` convention; `hillshade_file.rs:24`).
const METRES_PER_DEGREE: f64 = 111_320.0;
/// Pixel cap for whole-band or windowed float32 reads (~256 MB at 4 bytes/pixel).
const MAX_RASTER_PIXELS: usize = 64_000_000;
/// Default north-up unit geotransform when a raster omits one (`DemAnalyzer.h:22`).
const DEFAULT_GEOTRANSFORM: [f64; 6] = [0.0, 1.0, 0.0, 0.0, 0.0, -1.0];

/// Raster metadata read from band 1 of a DEM dataset (`target/cpp-ref/src/core/DemAnalyzer.h:19-26`).
#[derive(Debug, Clone, PartialEq)]
pub struct DemRasterInfo {
    pub width: usize,
    pub height: usize,
    pub geotransform: [f64; 6],
    pub projection_wkt: String,
    pub no_data: Option<f32>,
    pub is_geographic: bool,
}

/// Float32 elevation grid read from band 1 of a DEM dataset (`target/cpp-ref/src/core/DemAnalyzer.h:28-32`).
#[derive(Debug, Clone, PartialEq)]
pub struct DemGrid {
    pub values: Vec<f32>,
    pub info: DemRasterInfo,
}

fn open_band1(path: &Path) -> Result<(Dataset, usize, usize), EngineError> {
    let ds = Dataset::open(path).map_err(|_| EngineError("DEM을 열 수 없습니다.".to_owned()))?;
    if ds.raster_count() == 0 {
        return Err(EngineError("밴드가 없습니다.".to_owned()));
    }
    let (w, h) = ds.raster_size();
    Ok((ds, w, h))
}

fn band1(ds: &Dataset) -> Result<RasterBand<'_>, EngineError> {
    ds.rasterband(1).map_err(|_| EngineError("밴드가 없습니다.".to_owned()))
}

fn checked_pixel_count(width: usize, height: usize) -> Result<usize, EngineError> {
    if width == 0 || height == 0 {
        return Err(EngineError("DEM 크기가 비어 있습니다.".to_owned()));
    }
    if i32::try_from(width).is_err() || i32::try_from(height).is_err() {
        return Err(EngineError("DEM 크기가 너무 큽니다.".to_owned()));
    }
    let pixels = width
        .checked_mul(height)
        .ok_or_else(|| EngineError("DEM 크기가 너무 큽니다.".to_owned()))?;
    if pixels > MAX_RASTER_PIXELS {
        return Err(EngineError("DEM 픽셀 수가 허용 상한을 초과했습니다.".to_owned()));
    }
    Ok(pixels)
}

fn compute_window_output_size(win_w: usize, win_h: usize, max_edge: usize) -> (usize, usize) {
    let long_edge = win_w.max(win_h);
    if long_edge <= max_edge {
        return (win_w, win_h);
    }
    let min_dim = max_edge.min(2) as f64;
    let cap_f = max_edge as f64;
    let scale = cap_f / (long_edge as f64);
    let out_w = ((win_w as f64) * scale).round().clamp(min_dim, cap_f) as usize;
    let out_h = ((win_h as f64) * scale).round().clamp(min_dim, cap_f) as usize;
    (out_w, out_h)
}

fn is_nodata(v: f32, no_data: Option<f32>) -> bool {
    if !v.is_finite() {
        return true;
    }
    match no_data {
        Some(nd) if nd.is_finite() => {
            v.to_bits() == nd.to_bits() || (v.abs().to_bits() == 0 && nd.abs().to_bits() == 0)
        }
        _ => false,
    }
}

fn build_grid(
    ds: &Dataset,
    band: &RasterBand<'_>,
    width: usize,
    height: usize,
    geotransform: [f64; 6],
    values: Vec<f32>,
) -> DemGrid {
    let info = DemRasterInfo {
        width,
        height,
        geotransform,
        projection_wkt: ds.projection(),
        no_data: band.no_data_value().map(|v| v as f32),
        is_geographic: ds.spatial_ref().ok().is_some_and(|srs| srs.is_geographic()),
    };
    DemGrid { values, info }
}

/// Reads band 1 of a DEM raster as `f32` (`target/cpp-ref/src/core/DemAnalyzer.cpp:59-102`).
///
/// # Errors
/// Returns `EngineError` if the dataset cannot be opened, has no band 1, is empty or exceeds the
/// safe pixel cap, has a non-finite geotransform, or fails GDAL I/O.
pub fn read_float_band(path: &Path) -> Result<DemGrid, EngineError> {
    let (ds, width, height) = open_band1(path)?;
    let band = band1(&ds)?;
    let pixels = checked_pixel_count(width, height)?;
    let geotransform = match ds.geo_transform() {
        Ok(gt) if gt.iter().all(|v| v.is_finite()) => gt,
        Ok(_) => return Err(EngineError("좌표 변환이 안됩니다.".to_owned())),
        Err(_) => DEFAULT_GEOTRANSFORM,
    };
    let values = band
        .read_as::<f32>((0, 0), (width, height), (width, height), None)
        .map_err(|_| EngineError("DEM 읽기 실패".to_owned()))?
        .into_shape_and_vec()
        .1;
    if values.len() != pixels {
        return Err(EngineError("DEM 읽기 실패".to_owned()));
    }
    Ok(build_grid(&ds, &band, width, height, geotransform, values))
}

/// Reads a world-coordinate window `[x_min, y_min, x_max, y_max]` (in the raster's own CRS)
/// from band 1 as `f32`, clipped to the raster bounds and downsampled so both output sides are
/// `<= max_edge` (`target/cpp-ref/src/core/DemAnalyzer.cpp:104-190`).
///
/// # Errors
/// Returns `EngineError` on invalid/non-finite/disjoint extent, `max_edge == 0`, missing or
/// singular geotransform, oversized output, or GDAL I/O failure.
pub fn read_float_window(
    path: &Path,
    extent: [f64; 4],
    max_edge: usize,
) -> Result<DemGrid, EngineError> {
    let [x_min, y_min, x_max, y_max] = extent;
    if extent.iter().any(|v| !v.is_finite()) || !(x_max > x_min && y_max > y_min) {
        return Err(EngineError("자를 범위가 없습니다.".to_owned()));
    }
    if max_edge == 0 {
        return Err(EngineError("최대 변 길이는 1 이상이어야 합니다.".to_owned()));
    }
    let (ds, rw, rh) = open_band1(path)?;
    let band = band1(&ds)?;
    let gt = ds.geo_transform().map_err(|_| EngineError("좌표 변환이 안됩니다.".to_owned()))?;
    let inv = gt.invert().map_err(|_| EngineError("좌표 변환이 안됩니다.".to_owned()))?;
    if gt.iter().any(|v| !v.is_finite()) || inv.iter().any(|v| !v.is_finite()) {
        return Err(EngineError("좌표 변환이 안됩니다.".to_owned()));
    }
    if rw < 2 || rh < 2 {
        return Err(EngineError("화면 범위에 DEM이 없습니다.".to_owned()));
    }
    let (mut min_c, mut max_c) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_r, mut max_r) = (f64::INFINITY, f64::NEG_INFINITY);
    for (x, y) in [(x_min, y_min), (x_max, y_min), (x_min, y_max), (x_max, y_max)] {
        let (c, r) = inv.apply(x, y);
        if !c.is_finite() || !r.is_finite() {
            return Err(EngineError("좌표 변환이 안됩니다.".to_owned()));
        }
        (min_c, max_c, min_r, max_r) = (min_c.min(c), max_c.max(c), min_r.min(r), max_r.max(r));
    }
    let (rw_f, rh_f) = (rw as f64, rh as f64);
    if max_c <= 0.0 || min_c >= rw_f || max_r <= 0.0 || min_r >= rh_f {
        return Err(EngineError("화면 범위에 DEM이 없습니다.".to_owned()));
    }
    let x0 = min_c.floor().clamp(0.0, rw_f) as usize;
    let y0 = min_r.floor().clamp(0.0, rh_f) as usize;
    let x1 = max_c.ceil().clamp(0.0, rw_f) as usize;
    let y1 = max_r.ceil().clamp(0.0, rh_f) as usize;
    let (win_w, win_h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if win_w < 2 || win_h < 2 {
        return Err(EngineError("화면 범위에 DEM이 없습니다.".to_owned()));
    }
    let (out_w, out_h) = compute_window_output_size(win_w, win_h, max_edge);
    let pixels = checked_pixel_count(out_w, out_h)?;
    if i32::try_from(x0).is_err()
        || i32::try_from(y0).is_err()
        || i32::try_from(win_w).is_err()
        || i32::try_from(win_h).is_err()
    {
        return Err(EngineError("DEM 창 범위가 너무 큽니다.".to_owned()));
    }
    let x0_i = isize::try_from(x0).map_err(|_| EngineError("DEM 창 범위가 너무 큽니다.".to_owned()))?;
    let y0_i = isize::try_from(y0).map_err(|_| EngineError("DEM 창 범위가 너무 큽니다.".to_owned()))?;
    let (ox, oy) = gt.apply(x0 as f64, y0 as f64);
    let (sx, sy) = ((win_w as f64) / (out_w as f64), (win_h as f64) / (out_h as f64));
    let out_gt = [ox, gt[1] * sx, gt[2] * sy, oy, gt[4] * sx, gt[5] * sy];
    let values = band
        .read_as::<f32>((x0_i, y0_i), (win_w, win_h), (out_w, out_h), None)
        .map_err(|_| EngineError("DEM 창 읽기 실패".to_owned()))?
        .into_shape_and_vec()
        .1;
    if values.len() != pixels {
        return Err(EngineError("DEM 창 읽기 실패".to_owned()));
    }
    Ok(build_grid(&ds, &band, out_w, out_h, out_gt, values))
}

/// Computes Horn 3x3 slope in degrees `[0.0, 90.0]`
/// (`target/cpp-ref/src/core/DemAnalyzer.cpp:18-45,243-263`).
///
/// Border pixels and cells whose 3x3 neighbourhood contains NoData or non-finite values are
/// returned as `f32::NAN`. Geographic rasters scale cell spacing by row latitude
/// (`111_320.0 * cos(lat)` horizontally, `111_320.0` vertically; `hillshade_file.rs:101-109`).
///
/// # Errors
/// Returns `EngineError` if `z_factor` is non-finite or `<= 0.0`, if `grid.values.len()` does not
/// match `width * height`, or if `geotransform` is non-finite, rotated, or has zero pixel spacing.
pub fn slope_degrees(grid: &DemGrid, z_factor: f64) -> Result<Vec<f32>, EngineError> {
    if !z_factor.is_finite() || z_factor <= 0.0 {
        return Err(EngineError("경사 Z 계수는 0보다 큰 유한 값이어야 합니다.".to_owned()));
    }
    let (w, h) = (grid.info.width, grid.info.height);
    let expected = w
        .checked_mul(h)
        .ok_or_else(|| EngineError("DEM 격자 크기가 너무 큽니다.".to_owned()))?;
    if grid.values.len() != expected {
        return Err(EngineError("DEM 격자 크기와 값 개수가 일치하지 않습니다.".to_owned()));
    }
    let gt = grid.info.geotransform;
    if gt.iter().any(|v| !v.is_finite())
        || gt[2] != 0.0
        || gt[4] != 0.0
        || gt[1] == 0.0
        || gt[5] == 0.0
    {
        return Err(EngineError("DEM 좌표 변환(GeoTransform)이 올바르지 않습니다.".to_owned()));
    }
    let mut out = vec![f32::NAN; expected];
    if w < 3 || h < 3 {
        return Ok(out);
    }
    let (base_xres, base_yres) = (gt[1].abs(), gt[5].abs());
    let (no_data, z) = (grid.info.no_data, &grid.values);
    for y in 1..(h - 1) {
        let (xres, yres) = if grid.info.is_geographic {
            let lat_rad = (gt[3] + gt[5] * (y as f64 + 0.5)).to_radians();
            (
                base_xres * METRES_PER_DEGREE * lat_rad.cos().abs().max(1e-6),
                base_yres * METRES_PER_DEGREE,
            )
        } else {
            (base_xres, base_yres)
        };
        let (row_above, row_mid, row_below) = ((y - 1) * w, y * w, (y + 1) * w);
        for x in 1..(w - 1) {
            let cells = [
                z[row_above + x - 1],
                z[row_above + x],
                z[row_above + x + 1],
                z[row_mid + x - 1],
                z[row_mid + x],
                z[row_mid + x + 1],
                z[row_below + x - 1],
                z[row_below + x],
                z[row_below + x + 1],
            ];
            if cells.iter().any(|&c| is_nodata(c, no_data)) {
                continue;
            }
            let [a, b, c, d, _, f, g, hh, i] = cells.map(f64::from);
            let dzdx = ((c + 2.0 * f + i) - (a + 2.0 * d + g)) / (8.0 * xres) * z_factor;
            let dzdy = ((g + 2.0 * hh + i) - (a + 2.0 * b + c)) / (8.0 * yres) * z_factor;
            out[row_mid + x] = dzdx.hypot(dzdy).atan().to_degrees() as f32;
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "dem_raster_tests.rs"]
mod tests;
