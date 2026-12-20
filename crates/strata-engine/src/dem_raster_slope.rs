//! Horn (1981) 3x3 DEM slope calculation (`target/cpp-ref/src/core/DemAnalyzer.cpp:18-45,243-263`).
//!
//! Algorithm: B. K. P. Horn (1981), "Hill Shading and the Reflectance Map",
//! *Proceedings of the IEEE*, 69(1), 14-47 (3x3 weighted finite-difference gradient).
//! Complexity: `O(w * h)` time and `O(w * h)` memory in a single row-major pass.

use gdal::spatial_ref::SpatialRef;

use super::{DemGrid, MAX_RASTER_PIXELS};
use crate::EngineError;

/// Mean metres per degree of latitude (WGS84 / GDAL `gdaldem` convention; `hillshade_file.rs:24`).
const METRES_PER_DEGREE: f64 = 111_320.0;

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

fn projected_linear_units(projection_wkt: &str) -> Result<f64, EngineError> {
    if projection_wkt.trim().is_empty() {
        return Ok(1.0);
    }
    let srs = SpatialRef::from_definition(projection_wkt)
        .map_err(|_| EngineError("DEM 좌표계 정보를 해석할 수 없습니다.".to_owned()))?;
    let units = srs.linear_units();
    if !units.is_finite() || units <= 0.0 {
        return Err(EngineError("DEM 좌표계의 선형 단위가 올바르지 않습니다.".to_owned()));
    }
    Ok(units)
}

fn validate_denom(xres: f64, yres: f64) -> Result<(f64, f64), EngineError> {
    let denom_x = 8.0 * xres;
    let denom_y = 8.0 * yres;
    if !denom_x.is_finite() || denom_x <= 0.0 || !denom_y.is_finite() || denom_y <= 0.0 {
        return Err(EngineError("DEM 픽셀 간격이 유효하지 않습니다.".to_owned()));
    }
    Ok((denom_x, denom_y))
}

fn row_latitude_deg(gt: [f64; 6], y: usize) -> Result<f64, EngineError> {
    let lat_deg = gt[3] + gt[5] * (y as f64 + 0.5);
    if !lat_deg.is_finite() || !(-90.0..=90.0).contains(&lat_deg) {
        return Err(EngineError(
            "지리 좌표계 위도가 유효 범위(-90°~90°)를 벗어났습니다.".to_owned(),
        ));
    }
    Ok(lat_deg)
}

/// Computes Horn (1981) 3x3 terrain slope in degrees `[0.0, 90.0]`
/// (`target/cpp-ref/src/core/DemAnalyzer.cpp:18-45,243-263`).
///
/// Complexity: `O(w * h)` time and `O(w * h)` memory.
///
/// Intentional divergence from `DemAnalyzer.cpp:246`: C++ initializes `outDeg` to `0.0f`, which
/// conflates border/NoData cells with flat `0.0°` ground. This Rust port initializes border pixels
/// and any cell whose 3x3 neighbourhood contains NoData or non-finite values to `f32::NAN`.
///
/// Projected rasters scale horizontal cell spacing by `SpatialRef::linear_units()` (when WKT is
/// present). Geographic rasters scale each row by `111_320.0 * cos(lat)` horizontally and
/// `111_320.0` vertically (`crates/strata-engine/src/hillshade_file.rs:101-109`).
///
/// # Errors
/// Returns `EngineError` if `z_factor` is non-finite or `<= 0.0`, if `width * height` overflows,
/// exceeds `MAX_RASTER_PIXELS`, or disagrees with `grid.values.len()`, if `geotransform` is
/// non-finite/rotated/singular or yields non-finite/zero `8.0 * res`, if projected linear units
/// are invalid, or if any geographic row centre lies outside `[-90.0, 90.0]` degrees.
pub fn slope_degrees(grid: &DemGrid, z_factor: f64) -> Result<Vec<f32>, EngineError> {
    if !z_factor.is_finite() || z_factor <= 0.0 {
        return Err(EngineError("경사 Z 계수는 0보다 큰 유한 값이어야 합니다.".to_owned()));
    }
    let (w, h) = (grid.info.width, grid.info.height);
    let expected = w
        .checked_mul(h)
        .ok_or_else(|| EngineError("DEM 격자 크기가 너무 큽니다.".to_owned()))?;
    if expected > MAX_RASTER_PIXELS {
        return Err(EngineError("DEM 픽셀 수가 허용 상한을 초과했습니다.".to_owned()));
    }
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
    let (base_xres, base_yres) = if grid.info.is_geographic {
        if h > 0 {
            let _ = row_latitude_deg(gt, 0)?;
            let _ = row_latitude_deg(gt, h - 1)?;
        }
        (gt[1].abs(), gt[5].abs())
    } else {
        let units = projected_linear_units(&grid.info.projection_wkt)?;
        let (xres, yres) = (gt[1].abs() * units, gt[5].abs() * units);
        let _ = validate_denom(xres, yres)?;
        (xres, yres)
    };
    let mut out = Vec::new();
    out.try_reserve_exact(expected)
        .map_err(|_| EngineError("DEM 경사 출력 메모리를 확보하지 못했습니다.".to_owned()))?;
    out.resize(expected, f32::NAN);
    if w < 3 || h < 3 {
        return Ok(out);
    }
    let (no_data, z) = (grid.info.no_data, &grid.values);
    for y in 1..(h - 1) {
        let (denom_x, denom_y) = if grid.info.is_geographic {
            let lat_rad = row_latitude_deg(gt, y)?.to_radians();
            let xres = base_xres * METRES_PER_DEGREE * lat_rad.cos().abs().max(1e-6);
            let yres = base_yres * METRES_PER_DEGREE;
            validate_denom(xres, yres)?
        } else {
            validate_denom(base_xres, base_yres)?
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
            let dzdx = ((c + 2.0 * f + i) - (a + 2.0 * d + g)) / denom_x * z_factor;
            let dzdy = ((g + 2.0 * hh + i) - (a + 2.0 * b + c)) / denom_y * z_factor;
            out[row_mid + x] = dzdx.hypot(dzdy).atan().to_degrees() as f32;
        }
    }
    Ok(out)
}
