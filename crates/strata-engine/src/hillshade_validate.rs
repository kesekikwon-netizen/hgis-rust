//! Validation & bounded output-path helpers for `hillshade_file` (`P2-4`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::HillshadeOptions;
use crate::EngineError;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Maximum numeric suffix for non-overwriting hillshade files (`DemHillshadeFile.cpp:136`).
pub const MAX_HILLSHADE_SUFFIX: u32 = 9_999;

pub(crate) fn temp_sibling_path(out_path: &Path) -> PathBuf {
    let parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".ka-hillshade-{pid}-{seq}.tif"))
}

pub(crate) fn fallback_unique_path(dem_path: &Path, survey_path: Option<&Path>) -> PathBuf {
    let stem = dem_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("DEM");
    let dir = match survey_path.and_then(Path::parent) {
        Some(survey_dir) if !survey_dir.as_os_str().is_empty() => survey_dir.join("지형분석"),
        _ => dem_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf(),
    };
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("{stem}_hillshade_{}_{seq}.tif", std::process::id()))
}

/// Validates `HillshadeOptions` before opening or creating any raster files.
pub(crate) fn validate_options(opt: &HillshadeOptions) -> Result<(), EngineError> {
    if !opt.azimuth_deg.is_finite() {
        return Err(EngineError("음영 방위각 값이 올바르지 않습니다.".to_owned()));
    }
    if !opt.altitude_deg.is_finite() || !(0.0 < opt.altitude_deg && opt.altitude_deg <= 90.0) {
        return Err(EngineError("음영 고도각은 0° 초과 90° 이하의 유한 값이어야 합니다.".to_owned()));
    }
    if !opt.z_factor.is_finite() || opt.z_factor <= 0.0 {
        return Err(EngineError("음영 Z 계수는 0보다 큰 유한 값이어야 합니다.".to_owned()));
    }
    Ok(())
}

/// Validates a north-up GeoTransform returned by GDAL (rejects non-finite, singular, or rotated grids).
pub(crate) fn validate_geo_transform(gt: [f64; 6]) -> Result<[f64; 6], EngineError> {
    if gt.iter().any(|v| !v.is_finite()) {
        return Err(EngineError("DEM 좌표 변환(GeoTransform)에 비유한 값이 포함되어 있습니다.".to_owned()));
    }
    if gt[2] != 0.0 || gt[4] != 0.0 {
        return Err(EngineError("회전된 DEM 래스터는 직접 음영 계산을 지원하지 않습니다.".to_owned()));
    }
    if gt[1] == 0.0 || gt[5] == 0.0 {
        return Err(EngineError("DEM 픽셀 간격(GeoTransform)이 0이어서 음영을 계산할 수 없습니다.".to_owned()));
    }
    Ok(gt)
}

/// Computes a non-overwriting output path up to `max_suffix`, returning `Err` if all slots are taken.
pub(crate) fn hillshade_output_path_bounded(
    dem_path: &Path,
    survey_path: Option<&Path>,
    max_suffix: u32,
) -> Result<PathBuf, EngineError> {
    let stem = dem_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("DEM");
    let dir = match survey_path.and_then(Path::parent) {
        Some(survey_dir) if !survey_dir.as_os_str().is_empty() => survey_dir.join("지형분석"),
        _ => dem_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf(),
    };
    let base = dir.join(format!("{stem}_hillshade.tif"));
    if !base.exists() {
        return Ok(base);
    }
    for n in 2..=max_suffix {
        let candidate = dir.join(format!("{stem}_hillshade_{n}.tif"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(EngineError(format!(
        "음영기복 출력 파일 이름 상한({max_suffix})을 초과했습니다. 기존 출력 파일을 정리한 뒤 다시 시도하세요."
    )))
}

/// Computes a non-overwriting output path (`DemHillshadeFile.cpp:128-138`), failing closed above 9999.
///
/// # Errors
/// Returns `EngineError` if all candidate paths up to `_9999.tif` already exist.
pub fn try_hillshade_output_path(
    dem_path: &Path,
    survey_path: Option<&Path>,
) -> Result<PathBuf, EngineError> {
    hillshade_output_path_bounded(dem_path, survey_path, MAX_HILLSHADE_SUFFIX)
}
