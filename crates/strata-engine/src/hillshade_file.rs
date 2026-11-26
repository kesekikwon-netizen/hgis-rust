//! Strip-based Horn 3x3 DEM hillshade GeoTIFF generator
//! (`target/cpp-ref/src/core/DemAnalyzer.cpp:18-53,205-241`, `DemHillshadeFile.cpp:51-138`).
//!
//! Preserves the exact Horn 3x3 derivative & shading formula from C++ (`DemAnalyzer.cpp:18-53`).
//! For geographic CRSs (e.g. EPSG:4326), converts degree cell spacing to metres per row latitude
//! (`111_320 * cos(lat)` horizontally, `111_320` vertically) so strip and whole-raster outputs
//! match bit-for-bit.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use gdal::raster::{Buffer, RasterCreationOptions};
use gdal::{Dataset, DriverManager};

use crate::EngineError;

/// Target cell budget per strip (`DemHillshadeFile.cpp:14`).
const STRIP_CELLS: usize = 4 * 1024 * 1024;
/// Mean metres per degree of latitude (WGS84 / GDAL `gdaldem -s 111120`..`111320` convention).
const METRES_PER_DEGREE: f64 = 111_320.0;
const MULTI_AZIMUTHS: [f64; 4] = [225.0, 270.0, 315.0, 360.0];

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Hillshade lighting mode (`DemAnalyzer.h:10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HillshadeMode {
    #[default]
    Multi,
    Single,
}

/// Parameters for `run_hillshade_file` (`DemAnalyzer.h:12-17`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HillshadeOptions {
    pub mode: HillshadeMode,
    pub azimuth_deg: f64,
    pub altitude_deg: f64,
    pub z_factor: f64,
}

impl Default for HillshadeOptions {
    fn default() -> Self {
        Self { mode: HillshadeMode::Multi, azimuth_deg: 315.0, altitude_deg: 45.0, z_factor: 1.0 }
    }
}

/// Computes a non-overwriting output path (`DemHillshadeFile.cpp:128-138`).
#[must_use]
pub fn hillshade_output_path(dem_path: &Path, survey_path: Option<&Path>) -> PathBuf {
    let stem = dem_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("DEM");
    let dir = match survey_path.and_then(Path::parent) {
        Some(survey_dir) if !survey_dir.as_os_str().is_empty() => survey_dir.join("지형분석"),
        _ => dem_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf(),
    };
    let mut candidate = dir.join(format!("{stem}_hillshade.tif"));
    for n in 2..10_000_u32 {
        if !candidate.exists() {
            break;
        }
        candidate = dir.join(format!("{stem}_hillshade_{n}.tif"));
    }
    candidate
}

#[allow(clippy::float_cmp)]
fn is_nodata(v: f32, no_data: Option<f32>) -> bool {
    !v.is_finite() || no_data.is_some_and(|nd| v == nd)
}

/// Exact C++ `shadeOne` (`DemAnalyzer.cpp:46-53`).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn shade_one(dzdx: f64, dzdy: f64, zenith: f64, azimuth_math: f64) -> u8 {
    let slope = dzdx.hypot(dzdy).atan();
    let aspect = dzdy.atan2(-dzdx);
    let hs = zenith.cos() * slope.cos() + zenith.sin() * slope.sin() * (azimuth_math - aspect).cos();
    (hs.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Horn 3x3 derivatives + shading for one strip window with 1px halo (`DemAnalyzer.cpp:18-53,205-241`).
#[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]
fn shade_strip(
    z: &[f32],
    w: usize,
    h: usize,
    y0: usize,
    y1: usize,
    r0: usize,
    count: usize,
    gt: [f64; 6],
    is_geographic: bool,
    no_data: Option<f32>,
    opt: &HillshadeOptions,
) -> Vec<u8> {
    let mut strip = vec![0_u8; w * (y1 - y0)];
    let zenith = (90.0 - opt.altitude_deg).to_radians();
    let az_math = |az_cw: f64| (360.0 - az_cw + 90.0).to_radians();
    let base_xres = if gt[1] != 0.0 { gt[1].abs() } else { 1.0 };
    let base_yres = if gt[5] != 0.0 { gt[5].abs() } else { 1.0 };

    for y in y0..y1 {
        let local = y - r0;
        if y == 0 || y == h - 1 || local == 0 || local == count - 1 {
            continue;
        }
        let (xres, yres) = if is_geographic {
            let lat_rad = (gt[3] + gt[5] * (y as f64 + 0.5)).to_radians();
            (
                base_xres.abs() * METRES_PER_DEGREE * lat_rad.cos().abs().max(1e-6),
                base_yres * METRES_PER_DEGREE,
            )
        } else {
            (base_xres, base_yres)
        };
        let row_above = (local - 1) * w;
        let row_mid = local * w;
        let row_below = (local + 1) * w;
        let out_row = (y - y0) * w;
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
            let dzdx = ((c + 2.0 * f + i) - (a + 2.0 * d + g)) / (8.0 * xres) * opt.z_factor;
            let dzdy = ((g + 2.0 * hh + i) - (a + 2.0 * b + c)) / (8.0 * yres) * opt.z_factor;
            let v = match opt.mode {
                HillshadeMode::Multi => {
                    let sum: u16 = MULTI_AZIMUTHS
                        .iter()
                        .map(|&az| u16::from(shade_one(dzdx, dzdy, zenith, az_math(az))))
                        .sum();
                    (sum / 4) as u8
                }
                HillshadeMode::Single => shade_one(dzdx, dzdy, zenith, az_math(opt.azimuth_deg)),
            };
            // Like gdaldem & DemHillshadeFile.cpp:114: 0 is reserved for NoData; valid shaded >= 1.
            strip[out_row + x] = v.max(1);
        }
    }
    strip
}

fn temp_sibling_path(out_path: &Path) -> PathBuf {
    let parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".ka-hillshade-{pid}-{seq}.tif"))
}

fn build_hillshade_temp(
    dem_path: &Path,
    temp_path: &Path,
    opt: &HillshadeOptions,
    strip_rows: Option<usize>,
    cancel: &AtomicBool,
) -> Result<(), EngineError> {
    let source = Dataset::open(dem_path)
        .map_err(|_| EngineError("DEM을 열 수 없습니다.".to_owned()))?;
    let (w, h) = source.raster_size();
    if source.raster_count() == 0 || w < 3 || h < 3 {
        return Err(EngineError("DEM에 음영을 계산할 칸이 부족합니다.".to_owned()));
    }
    let gt = source.geo_transform().unwrap_or([0.0, 1.0, 0.0, 0.0, 0.0, -1.0]);
    let wkt = source.projection();
    let is_geographic = source.spatial_ref().ok().is_some_and(|srs| srs.is_geographic());
    let src_band = source
        .rasterband(1)
        .map_err(|_| EngineError("DEM을 열 수 없습니다.".to_owned()))?;
    #[allow(clippy::cast_possible_truncation)]
    let no_data = src_band.no_data_value().map(|v| v as f32);

    let driver = DriverManager::get_driver_by_name("GTiff")
        .map_err(|_| EngineError("음영 GeoTIFF를 만들 수 없습니다.".to_owned()))?;
    let options = RasterCreationOptions::from_iter([
        "COMPRESS=DEFLATE",
        "TILED=YES",
        "BIGTIFF=IF_SAFER",
    ]);
    let mut target = driver
        .create_with_band_type_with_options::<u8, _>(temp_path, w, h, 1, &options)
        .map_err(|_| {
            EngineError("음영 GeoTIFF를 만들 수 없습니다. 저장 폴더의 쓰기 권한을 확인하세요.".to_owned())
        })?;
    target
        .set_geo_transform(&gt)
        .map_err(|_| EngineError("음영 GeoTIFF 좌표 정보를 기록하지 못했습니다.".to_owned()))?;
    if !wkt.is_empty() {
        target
            .set_projection(&wkt)
            .map_err(|_| EngineError("음영 GeoTIFF 좌표계 정보를 기록하지 못했습니다.".to_owned()))?;
    }
    target
        .rasterband(1)
        .and_then(|mut b| b.set_no_data_value(Some(0.0)))
        .map_err(|_| EngineError("음영 GeoTIFF NoData 설정에 실패했습니다.".to_owned()))?;

    let rows_per_strip = strip_rows
        .filter(|&r| r > 0)
        .unwrap_or_else(|| (STRIP_CELLS / w).max(1));

    for y0 in (0..h).step_by(rows_per_strip) {
        if cancel.load(Ordering::Acquire) {
            return Err(EngineError("음영기복 생성을 취소했습니다.".to_owned()));
        }
        let y1 = (y0 + rows_per_strip).min(h);
        let r0 = y0.saturating_sub(1);
        let count = (y1 + 1).min(h) - r0;
        let r0_isize = isize::try_from(r0)
            .map_err(|_| EngineError("DEM을 읽거나 음영을 쓰다가 멈췄습니다.".to_owned()))?;
        let z = src_band
            .read_as::<f32>((0, r0_isize), (w, count), (w, count), None)
            .map_err(|_| {
                EngineError("DEM을 읽거나 음영을 쓰다가 멈췄습니다. 파일과 저장 공간을 확인하세요.".to_owned())
            })?
            .into_shape_and_vec()
            .1;
        let strip = shade_strip(&z, w, h, y0, y1, r0, count, gt, is_geographic, no_data, opt);
        let y0_isize = isize::try_from(y0)
            .map_err(|_| EngineError("DEM을 읽거나 음영을 쓰다가 멈췄습니다.".to_owned()))?;
        let mut buf = Buffer::new((w, y1 - y0), strip);
        target
            .rasterband(1)
            .and_then(|mut b| b.write((0, y0_isize), (w, y1 - y0), &mut buf))
            .map_err(|_| {
                EngineError("DEM을 읽거나 음영을 쓰다가 멈췄습니다. 파일과 저장 공간을 확인하세요.".to_owned())
            })?;
    }
    target
        .flush_cache()
        .map_err(|_| EngineError("음영 GeoTIFF 기록을 완료하지 못했습니다.".to_owned()))?;
    target
        .close()
        .map_err(|_| EngineError("음영 GeoTIFF 기록을 마무리하지 못했습니다.".to_owned()))?;
    Ok(())
}

/// Generates a Byte GeoTIFF hillshade (`NoData = 0`) using strip-based Horn 3x3 derivatives.
///
/// # Errors
/// Unreadable/too-small DEM, cancellation, GDAL write, or atomic commit failure.
pub fn run_hillshade_file(
    dem_path: &Path,
    out_path: &Path,
    opt: &HillshadeOptions,
    strip_rows: Option<usize>,
    cancel: &AtomicBool,
) -> Result<(), EngineError> {
    if cancel.load(Ordering::Acquire) {
        return Err(EngineError("음영기복 생성을 취소했습니다.".to_owned()));
    }
    if std::fs::canonicalize(dem_path).ok().is_some_and(|src| std::fs::canonicalize(out_path).ok().as_ref() == Some(&src)) {
        return Err(EngineError("원본 DEM 파일에는 음영기복을 덮어쓸 수 없습니다.".to_owned()));
    }
    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|_| {
            EngineError("음영 GeoTIFF 저장 폴더를 만들지 못했습니다.".to_owned())
        })?;
    }
    let temp_path = temp_sibling_path(out_path);
    let built = build_hillshade_temp(dem_path, &temp_path, opt, strip_rows, cancel);
    if let Err(err) = built {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }
    if cancel.load(Ordering::Acquire) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(EngineError("음영기복 생성을 취소했습니다.".to_owned()));
    }
    std::fs::rename(&temp_path, out_path).map_err(|_| {
        let _ = std::fs::remove_file(&temp_path);
        EngineError("음영 GeoTIFF 파일을 확정하지 못했습니다.".to_owned())
    })
}

#[cfg(test)]
#[path = "hillshade_file_tests.rs"]
mod tests;
