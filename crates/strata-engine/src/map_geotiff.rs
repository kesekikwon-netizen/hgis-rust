//! Map GeoTIFF writer (`target/cpp-ref/src/core/MapGeoTiffExport.cpp:87-223`).
//!
//! Writes an uncompressed 3-band RGB888 classic GeoTIFF (`COMPRESS=NONE`, `BIGTIFF=NO`,
//! `PHOTOMETRIC=RGB`, `INTERLEAVE=PIXEL`) in 64-row cancellable strips to a unique temporary file
//! in the target directory, then atomically renames it into place.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use gdal::raster::{Buffer, RasterCreationOptions};
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;

use crate::EngineError;

/// Maximum width or height of an exported map GeoTIFF (`MapGeoTiffExport.cpp:101`).
pub const MAX_GEOTIFF_SIDE: usize = 8192;
/// Maximum pixel count of an exported map GeoTIFF (`MapGeoTiffExport.cpp:102`).
pub const MAX_GEOTIFF_PIXELS: u64 = 32_000_000;
/// Strip height for cancellation checks (`MapGeoTiffExport.cpp:192`).
const STRIP_ROWS: usize = 64;
/// Cancellation message (`MapGeoTiffExport.cpp:92`).
const CANCELED_MSG: &str = "GeoTIFF 내보내기를 취소했습니다.";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Grid specification of a map GeoTIFF.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapGeoTiffSpec {
    pub width: usize,
    pub height: usize,
    pub geo_transform: [f64; 6],
    pub epsg: u32,
}

fn validate_spec(out_path: &Path, spec: &MapGeoTiffSpec, rgb888: &[u8]) -> Result<SpatialRef, EngineError> {
    if spec.width == 0
        || spec.height == 0
        || spec.width > MAX_GEOTIFF_SIDE
        || spec.height > MAX_GEOTIFF_SIDE
        || (spec.width as u64).saturating_mul(spec.height as u64) > MAX_GEOTIFF_PIXELS
    {
        return Err(EngineError(
            "지도 영상은 한 변 8,192픽셀, 총 3,200만 픽셀 이내여야 합니다.".to_owned(),
        ));
    }
    let expected_len = spec
        .width
        .checked_mul(spec.height)
        .and_then(|px| px.checked_mul(3))
        .ok_or_else(|| EngineError("지도 영상 크기가 너무 큽니다.".to_owned()))?;
    if rgb888.len() != expected_len {
        return Err(EngineError("지도 영상을 만들지 못했습니다.".to_owned()));
    }
    if spec.geo_transform.iter().any(|v| !v.is_finite()) {
        return Err(EngineError("현재 지도의 좌표 변환을 계산하지 못했습니다.".to_owned()));
    }
    let det = spec.geo_transform[1] * spec.geo_transform[5]
        - spec.geo_transform[2] * spec.geo_transform[4];
    if !det.is_finite() || det == 0.0 {
        return Err(EngineError("현재 지도의 픽셀 좌표 변환이 유효하지 않습니다.".to_owned()));
    }
    let parent = out_path.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(dir) = parent {
        if !dir.is_dir() {
            return Err(EngineError("GeoTIFF를 저장할 폴더를 확인해 주세요.".to_owned()));
        }
    }
    let srs = SpatialRef::from_epsg(spec.epsg)
        .map_err(|_| EngineError("현재 지도의 좌표계 또는 표시 범위를 확인해 주세요.".to_owned()))?;
    Ok(srs)
}

fn temp_sibling_path(out_path: &Path) -> PathBuf {
    let parent = out_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".ka-geotiff-{pid}-{seq}.tif"))
}

fn write_dataset(
    temp_path: &Path,
    spec: &MapGeoTiffSpec,
    srs: &SpatialRef,
    rgb888: &[u8],
    cancel: &AtomicBool,
) -> Result<(), EngineError> {
    let driver = DriverManager::get_driver_by_name("GTiff")
        .map_err(|_| EngineError("GeoTIFF 저장 드라이버를 찾을 수 없습니다.".to_owned()))?;
    let options = RasterCreationOptions::from_iter([
        "COMPRESS=NONE",
        "BIGTIFF=NO",
        "PHOTOMETRIC=RGB",
        "INTERLEAVE=PIXEL",
    ]);
    let mut ds = driver
        .create_with_band_type_with_options::<u8, _>(temp_path, spec.width, spec.height, 3, &options)
        .map_err(|_| EngineError("GeoTIFF 파일을 만들지 못했습니다.".to_owned()))?;
    ds.set_geo_transform(&spec.geo_transform)
        .map_err(|_| EngineError("GeoTIFF 좌표계 정보를 저장하지 못했습니다.".to_owned()))?;
    ds.set_spatial_ref(srs)
        .map_err(|_| EngineError("GeoTIFF 좌표계 정보를 저장하지 못했습니다.".to_owned()))?;
    let wkt = srs
        .to_wkt()
        .map_err(|_| EngineError("GeoTIFF 좌표계 정보를 저장하지 못했습니다.".to_owned()))?;
    ds.set_projection(&wkt)
        .map_err(|_| EngineError("GeoTIFF 좌표계 정보를 저장하지 못했습니다.".to_owned()))?;

    let mut r_buf = Vec::new();
    let mut g_buf = Vec::new();
    let mut b_buf = Vec::new();
    for row in (0..spec.height).step_by(STRIP_ROWS) {
        if cancel.load(Ordering::Acquire) {
            return Err(EngineError(CANCELED_MSG.to_owned()));
        }
        let rows = STRIP_ROWS.min(spec.height - row);
        let px_count = spec.width * rows;
        r_buf.clear();
        g_buf.clear();
        b_buf.clear();
        r_buf.reserve(px_count);
        g_buf.reserve(px_count);
        b_buf.reserve(px_count);
        let start = row * spec.width * 3;
        let slice = &rgb888[start..start + px_count * 3];
        for rgb in slice.as_chunks::<3>().0 {
            r_buf.push(rgb[0]);
            g_buf.push(rgb[1]);
            b_buf.push(rgb[2]);
        }
        let y_off = isize::try_from(row)
            .map_err(|_| EngineError("GeoTIFF 영상 데이터를 저장하지 못했습니다.".to_owned()))?;
        let mut rb = Buffer::new((spec.width, rows), std::mem::take(&mut r_buf));
        let mut gb = Buffer::new((spec.width, rows), std::mem::take(&mut g_buf));
        let mut bb = Buffer::new((spec.width, rows), std::mem::take(&mut b_buf));
        ds.rasterband(1)
            .and_then(|mut b| b.write((0, y_off), (spec.width, rows), &mut rb))
            .map_err(|_| EngineError("GeoTIFF 영상 데이터를 저장하지 못했습니다.".to_owned()))?;
        ds.rasterband(2)
            .and_then(|mut b| b.write((0, y_off), (spec.width, rows), &mut gb))
            .map_err(|_| EngineError("GeoTIFF 영상 데이터를 저장하지 못했습니다.".to_owned()))?;
        ds.rasterband(3)
            .and_then(|mut b| b.write((0, y_off), (spec.width, rows), &mut bb))
            .map_err(|_| EngineError("GeoTIFF 영상 데이터를 저장하지 못했습니다.".to_owned()))?;
        r_buf = rb.into_shape_and_vec().1;
        g_buf = gb.into_shape_and_vec().1;
        b_buf = bb.into_shape_and_vec().1;
    }
    ds.flush_cache()
        .map_err(|_| EngineError("GeoTIFF 파일 기록을 완료하지 못했습니다.".to_owned()))?;
    ds.close()
        .map_err(|_| EngineError("GeoTIFF 파일 기록을 마무리하지 못했습니다.".to_owned()))?;
    Ok(())
}

/// Writes an uncompressed 3-band RGB888 classic GeoTIFF (`MapGeoTiffExport.cpp:172-222`).
///
/// # Errors
/// Validation, cancellation, GDAL write, or atomic commit failure.
pub fn write_map_geotiff(
    out_path: &Path,
    spec: &MapGeoTiffSpec,
    rgb888: &[u8],
    cancel: &AtomicBool,
) -> Result<(), EngineError> {
    if cancel.load(Ordering::Acquire) {
        return Err(EngineError(CANCELED_MSG.to_owned()));
    }
    let srs = validate_spec(out_path, spec, rgb888)?;
    let temp_path = temp_sibling_path(out_path);
    // Dataset is closed and dropped inside `write_dataset` before any remove/rename on Windows.
    let wrote = write_dataset(&temp_path, spec, &srs, rgb888, cancel);
    if let Err(err) = wrote {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }
    if cancel.load(Ordering::Acquire) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(EngineError(CANCELED_MSG.to_owned()));
    }
    std::fs::rename(&temp_path, out_path).map_err(|_| {
        let _ = std::fs::remove_file(&temp_path);
        EngineError(
            "GeoTIFF 파일을 확정하지 못했습니다. 파일 사용 여부와 저장 권한을 확인해 주세요."
                .to_owned(),
        )
    })
}

#[cfg(test)]
#[path = "map_geotiff_tests.rs"]
mod tests;
