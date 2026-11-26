//! SHP·DXF·GPKG 폴더 스캔 (C++ `TopographicCatalog.cpp:181-327`).
//!
//! `topographic_catalog` 본문을 300줄 이하로 유지하기 위해 분리했다. 공개 경로는 그대로다.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::topo_codebook::{companion, prj_crs_auth_id, suffix_of};
use super::topo_dxf::read_dxf;
use super::*;

/// `.shp` 머리말의 경계 상자(바이트 36-68). C++ 은 OGR `GetExtent` 로 같은 값을 읽는다.
fn read_shp_extent(path: &Path) -> Option<Extent> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0_u8; 100];
    file.read_exact(&mut header).ok()?;
    if u32::from_be_bytes([header[0], header[1], header[2], header[3]]) != 9994 {
        return None;
    }
    let number = |offset: usize| {
        f64::from_le_bytes([
            header[offset],
            header[offset + 1],
            header[offset + 2],
            header[offset + 3],
            header[offset + 4],
            header[offset + 5],
            header[offset + 6],
            header[offset + 7],
        ])
    };
    let extent = Extent {
        min_x: number(36),
        min_y: number(44),
        max_x: number(52),
        max_y: number(60),
    };
    extent.is_finite().then_some(extent)
}

/// C++ `QFileInfo::completeBaseName` — 마지막 확장자만 뗀 이름(`a.b.dxf` → `a.b`).
fn complete_base_name(path: &Path) -> String {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return String::new();
    };
    match name.rfind('.') {
        Some(position) => name[..position].to_owned(),
        None => name.to_owned(),
    }
}

fn push_record_warnings(record: &Record, warnings: &mut Vec<String>) {
    if record.crs_auth_id.is_empty() {
        warnings.push(format!("좌표계 확인 필요: {} · {}", record.source, record.layer_name));
    }
    if !record.has_extent() {
        warnings.push(format!("도형 범위 없음: {} · {}", record.source, record.layer_name));
    }
}

/// 파일 하나를 읽어 레코드들로 만든다. C++ `TopographicCatalog.cpp:163-234` 의 이 창분.
fn read_one(path: &Path) -> (Vec<Record>, Vec<String>) {
    let mut warnings = Vec::new();
    let source = path.to_string_lossy().into_owned();
    let suffix = suffix_of(path);
    let layer_name = complete_base_name(path);
    let prj = prj_crs_auth_id(path);
    // WU-24 / DP-15: only `.shp` expects a companion `.prj` (`.ngi` is honestly rejected).
    let missing_prj = suffix == "shp" && prj.is_none() && companion(path, "prj").is_none();
    let crs_auth_id = prj.unwrap_or_default();

    if suffix == "dxf" {
        let review_reason = crs_auth_id.is_empty().then(|| REVIEW_REASON_UNKNOWN_CRS.to_owned());
        let records = read_dxf(path, &crs_auth_id, review_reason);
        if records.is_empty() {
            warnings.push(format!("자료를 읽지 못했습니다: {source} · 도형 없음"));
            return (records, warnings);
        }
        for record in &records {
            push_record_warnings(record, &mut warnings);
        }
        return (records, warnings);
    }

    if suffix == "gpkg" {
        let layers = super::topo_gpkg::read_gpkg_layers(path);
        if layers.is_empty() {
            warnings.push(format!("자료를 읽지 못했습니다: {source} · 도형 없음"));
            return (Vec::new(), warnings);
        }
        let mut records = Vec::with_capacity(layers.len());
        for layer in layers {
            let (category, display_name) = infer_code(&layer.table_name);
            let auth = layer.srs_id.map_or_else(String::new, |id| format!("EPSG:{id}"));
            let record = Record {
                source: source.clone(),
                layer_name: layer.table_name,
                cad_layer: String::new(),
                display_name,
                crs_auth_id: auth,
                extent: layer.extent,
                category,
                review_reason: None,
                missing_prj: false,
            };
            push_record_warnings(&record, &mut warnings);
            records.push(record);
        }
        return (records, warnings);
    }

    let extent = match suffix.as_str() {
        "shp" => read_shp_extent(path),
        _ => None,
    };
    let (category, display_name) = infer_code(&layer_name);
    let record = Record {
        source,
        layer_name,
        cad_layer: String::new(),
        display_name,
        crs_auth_id,
        extent,
        category,
        review_reason: None,
        missing_prj,
    };
    push_record_warnings(&record, &mut warnings);
    (vec![record], warnings)
}

/// 폴더 아래 파일을 모두 모은다(하위 폴더 포함, C++ `QDirIterator::Subdirectories`).
fn collect_files(root: &Path, cancel: &AtomicBool, out: &mut Vec<PathBuf>) {
    if cancel.load(Ordering::Acquire) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for child in children {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        if child.is_dir() {
            collect_files(&child, cancel, out);
        } else if child.is_file() {
            out.push(child);
        }
    }
}

/// C++ `TopographicCatalog::scan` (`TopographicCatalog.cpp:252-340`) 이 이 창에 주는 만큼.
#[must_use]
pub fn scan_folder(folder: &Path) -> ScanResult {
    let cancel = AtomicBool::new(false);
    scan_folder_with_progress(folder, &cancel, &mut |_, _| {})
}

/// Cancellable folder scan with `(done, total)` progress reporting (`TopographicCatalog.cpp:252-340`).
#[must_use]
pub fn scan_folder_with_progress(
    folder: &Path,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(usize, usize),
) -> ScanResult {
    let mut result = ScanResult::default();
    if cancel.load(Ordering::Acquire) {
        result.canceled = true;
        return result;
    }
    if folder.as_os_str().is_empty() || !folder.is_dir() || std::fs::read_dir(folder).is_err() {
        result.error = Some(format!(
            "수치지형도 폴더를 읽을 수 없습니다: {}",
            folder.to_string_lossy()
        ));
        return result;
    }
    let mut files = Vec::new();
    collect_files(folder, cancel, &mut files);
    if cancel.load(Ordering::Acquire) {
        result.canceled = true;
        return result;
    }
    let mut supported_files = Vec::new();
    for path in files {
        if suffix_of(&path) == "ngi" {
            result.warnings.push(format!(
                "지원하지 않는 형식(.ngi) 건너뜀: {} — DXF 또는 SHP 형식으로 변환해 사용하세요.",
                path.to_string_lossy()
            ));
            continue;
        }
        if is_supported(&path) {
            supported_files.push(path);
        }
    }
    let total = supported_files.len();
    for (idx, path) in supported_files.into_iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            result.canceled = true;
            result.records.clear();
            result.warnings.clear();
            result.files_read = 0;
            return result;
        }
        result.files_read += 1;
        let (records, warnings) = read_one(&path);
        result.records.extend(records);
        result.warnings.extend(warnings);
        on_progress(idx + 1, total);
    }
    if cancel.load(Ordering::Acquire) {
        result.canceled = true;
        result.records.clear();
        result.warnings.clear();
        result.files_read = 0;
    }
    result
}
