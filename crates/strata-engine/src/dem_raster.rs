//! GDAL float32 DEM band/window reader (`target/cpp-ref/src/core/DemAnalyzer.h`,
//! `DemAnalyzer.cpp:59-190`).
//!
//! Window extents are `f64` in the raster's own CRS (projected linear units or geographic
//! degrees). Horn 3x3 slope lives in `dem_raster_slope.rs`.

use std::path::Path;

use gdal::raster::{GdalDataType, RasterBand};
use gdal::spatial_ref::SpatialRef;
use gdal::{Dataset, DatasetOptions, GdalOpenFlags, GeoTransformEx};

use crate::EngineError;

#[path = "dem_raster_slope.rs"]
mod slope;

pub use slope::slope_degrees;

/// Pixel cap for whole-band, windowed, and slope float32 grids (~256 MB at 4 bytes/pixel).
pub(crate) const MAX_RASTER_PIXELS: usize = 64_000_000;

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

fn open_raster_band1(path: &Path) -> Result<(Dataset, usize, usize), EngineError> {
    let opts = DatasetOptions {
        open_flags: GdalOpenFlags::GDAL_OF_READONLY | GdalOpenFlags::GDAL_OF_RASTER,
        ..DatasetOptions::default()
    };
    let ds = Dataset::open_ex(path, opts)
        .map_err(|_| EngineError("DEM을 열 수 없습니다.".to_owned()))?;
    if ds.raster_count() == 0 {
        return Err(EngineError("밴드가 없습니다.".to_owned()));
    }
    let (w, h) = ds.raster_size();
    Ok((ds, w, h))
}

fn band1(ds: &Dataset) -> Result<RasterBand<'_>, EngineError> {
    ds.rasterband(1).map_err(|_| EngineError("밴드가 없습니다.".to_owned()))
}

fn read_invertible_geotransform(ds: &Dataset) -> Result<([f64; 6], [f64; 6]), EngineError> {
    let gt = ds.geo_transform().map_err(|_| EngineError("좌표 변환이 안됩니다.".to_owned()))?;
    if gt.iter().any(|v| !v.is_finite()) {
        return Err(EngineError("좌표 변환이 안됩니다.".to_owned()));
    }
    let inv = gt.invert().map_err(|_| EngineError("좌표 변환이 안됩니다.".to_owned()))?;
    if inv.iter().any(|v| !v.is_finite()) {
        return Err(EngineError("좌표 변환이 안됩니다.".to_owned()));
    }
    Ok((gt, inv))
}

pub(crate) fn checked_pixel_count(width: usize, height: usize) -> Result<usize, EngineError> {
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
    let cap_f = max_edge as f64;
    let scale = cap_f / (long_edge as f64);
    let out_w = ((win_w as f64) * scale).round().clamp(2.0, cap_f) as usize;
    let out_h = ((win_h as f64) * scale).round().clamp(2.0, cap_f) as usize;
    (out_w, out_h)
}

/// Detects geographic 2D CRSs and compound geographic+vertical CRSs (e.g. `EPSG:4326+3855`,
/// `EPSG:4326+5773`, WKT `COMPD_CS[GEOGCS[...], VERT_CS[...]]`), while excluding projected,
/// compound projected+vertical, geocentric, and local CRSs.
fn is_geographic_crs(srs: &SpatialRef) -> bool {
    if srs.is_geographic() {
        return true;
    }
    if srs.is_projected() || srs.is_geocentric() || srs.is_local() {
        return false;
    }
    let has_projcs = matches!(srs.get_attr_value("PROJCS", 0), Ok(Some(_)));
    !has_projcs && srs.geog_cs().is_ok()
}

/// Converts GDAL's `f64` NoData sentinel to `f32` for bands whose native type converts to
/// `Float32` without precision/range loss (`UInt8`, `Int8`, `UInt16`, `Int16`, `Float32`).
fn lossless_band_no_data_f32(band: &RasterBand<'_>) -> Option<f32> {
    band.no_data_value().and_then(|nd| {
        if nd.is_finite() && (f64::from(f32::MIN)..=f64::from(f32::MAX)).contains(&nd) {
            Some(nd as f32)
        } else {
            None
        }
    })
}

fn is_nodata_f64(v: f64, no_data: Option<f64>) -> bool {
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

/// Reads a raster window as `f32`. When the band's storage type is lossy to `Float32`
/// (`Float64`, `Int32`, `UInt32`, `Int64`, `UInt64`), reads in `f64` first so NoData sentinels
/// such as `-f64::MAX` or `i32::MAX` are matched exactly and canonicalized to `f32::NAN` without
/// overflow or rounding collisions.
fn read_window_values(
    band: &RasterBand<'_>,
    window: (isize, isize),
    win_size: (usize, usize),
    out_size: (usize, usize),
    pixels: usize,
    err_msg: &str,
) -> Result<(Vec<f32>, Option<f32>), EngineError> {
    if band.band_type().is_conversion_lossy(GdalDataType::Float32) {
        let raw_nd = band.no_data_value();
        let raw = band
            .read_as::<f64>(window, win_size, out_size, None)
            .map_err(|_| EngineError(err_msg.to_owned()))?
            .into_shape_and_vec()
            .1;
        if raw.len() != pixels {
            return Err(EngineError(err_msg.to_owned()));
        }
        let mut values = Vec::new();
        values.try_reserve_exact(pixels).map_err(|_| EngineError(err_msg.to_owned()))?;
        values.extend(raw.into_iter().map(|v| if is_nodata_f64(v, raw_nd) { f32::NAN } else { v as f32 }));
        Ok((values, None))
    } else {
        let values = band
            .read_as::<f32>(window, win_size, out_size, None)
            .map_err(|_| EngineError(err_msg.to_owned()))?
            .into_shape_and_vec()
            .1;
        if values.len() != pixels {
            return Err(EngineError(err_msg.to_owned()));
        }
        Ok((values, lossless_band_no_data_f32(band)))
    }
}

fn build_grid(
    ds: &Dataset,
    width: usize,
    height: usize,
    geotransform: [f64; 6],
    values: Vec<f32>,
    no_data: Option<f32>,
) -> DemGrid {
    let info = DemRasterInfo {
        width,
        height,
        geotransform,
        projection_wkt: ds.projection(),
        no_data,
        is_geographic: ds.spatial_ref().ok().is_some_and(|srs| is_geographic_crs(&srs)),
    };
    DemGrid { values, info }
}

/// Reads band 1 of a DEM raster as `f32` (`target/cpp-ref/src/core/DemAnalyzer.cpp:59-102`).
///
/// Fails closed if the dataset has no valid invertible geotransform (matching `read_float_window`
/// and `hillshade_file`, rather than fabricating an identity geotransform).
///
/// # Errors
/// Returns `EngineError` if the dataset cannot be opened as a raster, has no band 1, is empty or
/// exceeds `MAX_RASTER_PIXELS`, lacks a finite invertible geotransform, or fails GDAL I/O.
pub fn read_float_band(path: &Path) -> Result<DemGrid, EngineError> {
    let (ds, width, height) = open_raster_band1(path)?;
    let band = band1(&ds)?;
    let pixels = checked_pixel_count(width, height)?;
    let (geotransform, _) = read_invertible_geotransform(&ds)?;
    let (values, no_data) =
        read_window_values(&band, (0, 0), (width, height), (width, height), pixels, "DEM 읽기 실패")?;
    Ok(build_grid(&ds, width, height, geotransform, values, no_data))
}

/// Reads a world-coordinate window `[x_min, y_min, x_max, y_max]` (in the raster's own CRS)
/// from band 1 as `f32`, clipped to the raster bounds and downsampled so both output sides are
/// in `2..=max_edge` (`target/cpp-ref/src/core/DemAnalyzer.cpp:104-190`).
///
/// # Errors
/// Returns `EngineError` on invalid/non-finite/disjoint extent, `max_edge < 2`, missing or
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
    if max_edge < 2 {
        return Err(EngineError("최대 변 길이는 2 이상이어야 합니다.".to_owned()));
    }
    let (ds, rw, rh) = open_raster_band1(path)?;
    let band = band1(&ds)?;
    let (gt, inv) = read_invertible_geotransform(&ds)?;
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
    let (x0_i, y0_i) = match (isize::try_from(x0), isize::try_from(y0)) {
        (Ok(xi), Ok(yi)) => (xi, yi),
        _ => return Err(EngineError("DEM 창 범위가 너무 큽니다.".to_owned())),
    };
    let (ox, oy) = gt.apply(x0 as f64, y0 as f64);
    let (sx, sy) = ((win_w as f64) / (out_w as f64), (win_h as f64) / (out_h as f64));
    let out_gt = [ox, gt[1] * sx, gt[2] * sy, oy, gt[4] * sx, gt[5] * sy];
    if out_gt.iter().any(|v| !v.is_finite()) {
        return Err(EngineError("좌표 변환이 안됩니다.".to_owned()));
    }
    let (values, no_data) =
        read_window_values(&band, (x0_i, y0_i), (win_w, win_h), (out_w, out_h), pixels, "DEM 창 읽기 실패")?;
    Ok(build_grid(&ds, out_w, out_h, out_gt, values, no_data))
}

#[cfg(test)]
#[path = "dem_raster_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "dem_raster_tests_b.rs"]
mod tests_b;
