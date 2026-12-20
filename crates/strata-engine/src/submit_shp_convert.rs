//! Converts one vector layer (GPKG table or SHP) to an EPSG:5179 ESRI Shapefile via PROJ/GDAL.
//! C++: `LayerOps::convertToShp5179` (`LayerOps.cpp:2440-2451`) and `reprojectVectorLayer` (`:117-152`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use gdal::spatial_ref::{AxisMappingStrategy, CoordTransform, SpatialRef};
use gdal::vector::LayerAccess;

use super::submit_shp_lock::{TargetLockGuard, TARGET_LOCKED_MSG};
use super::submit_shp_proj;
use super::submit_shp_read::{open_single_source, read_single_layer, Table};
use super::submit_shp_write::write_table;
use super::{field_names, verify_written, SubmitEncoding, SubmitSource};
use crate::EngineError;

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);
const SHP_EXTS: [&str; 5] = ["shp", "shx", "dbf", "prj", "cpg"];
const AUX_EXTS: [&str; 7] = ["qix", "sbn", "sbx", "fbn", "fbx", "shp.xml", "qmd"];
const CANCELLED_MSG: &str = "EPSG:5179 SHP 내보내기가 취소되었습니다.";

fn cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(Ordering::Relaxed))
}

struct StageDir {
    dir: PathBuf,
    preserve_backup: bool,
}

impl StageDir {
    fn create_in(parent: &Path) -> Result<Self, EngineError> {
        let pid = std::process::id();
        for _ in 0..32 {
            let dir = parent.join(format!(".ka-hgis-5179-{pid}-{}", STAGE_SEQ.fetch_add(1, Ordering::Relaxed)));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Self { dir, preserve_backup: false }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(EngineError(format!("임시 폴더를 만들 수 없습니다: {e}"))),
            }
        }
        Err(EngineError("임시 폴더를 만들 수 없습니다.".to_owned()))
    }
}

impl Drop for StageDir {
    fn drop(&mut self) {
        if !self.preserve_backup {
            let _ = std::fs::remove_dir_all(&self.dir);
            return;
        }
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten().filter(|e| e.file_name() != "backup") {
                let p = entry.path();
                if p.is_dir() { let _ = std::fs::remove_dir_all(p); } else { let _ = std::fs::remove_file(p); }
            }
        }
    }
}

/// Ensures the output path ends with lowercase `.shp` (`LayerOps.cpp:2446-2448`).
fn ensure_shp_path(out_shp: &Path) -> PathBuf {
    if out_shp.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp")) {
        out_shp.with_extension("shp")
    } else {
        let mut os = out_shp.as_os_str().to_os_string();
        os.push(".shp");
        PathBuf::from(os)
    }
}

fn is_windows_reserved_name(stem: &str) -> bool {
    let base = stem.split('.').next().unwrap_or(stem).to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    )
}

fn prepare_target(out_shp: &Path) -> Result<(PathBuf, PathBuf, String), EngineError> {
    let raw = out_shp.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.ends_with('/') || trimmed.ends_with('\\') {
        return Err(EngineError("저장할 파일 경로가 비어 있습니다.".to_owned()));
    }
    let raw_name = out_shp.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    if raw_name.ends_with(' ') || raw_name.ends_with('.') {
        return Err(EngineError("저장할 파일 이름이 공백이나 마침표로 끝날 수 없습니다.".to_owned()));
    }
    let target = ensure_shp_path(out_shp);
    let stem = target.file_stem().map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty() && !s.ends_with(' ') && !s.ends_with('.') && !s.chars().all(|c| c == '.'))
        .ok_or_else(|| EngineError("저장할 파일 이름이 올바르지 않습니다.".to_owned()))?;
    if is_windows_reserved_name(&stem) { return Err(EngineError(format!("Windows 예약 파일 이름({stem})은 사용할 수 없습니다."))); }
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new(".")).to_path_buf();
    if !parent.is_dir() { return Err(EngineError(format!("저장할 폴더를 찾을 수 없습니다: {}", parent.display()))); }
    Ok((target, parent, stem))
}

/// Normalizes an existing or non-existent path consistently across Windows verbatim prefixes (`\\?\UNC\`, `\\?\`) and case.
pub fn normalized_path_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path)
        .or_else(|_| {
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
            let name = path.file_name().ok_or_else(|| std::io::Error::other("no file name"))?;
            std::fs::canonicalize(parent).map(|p| p.join(name))
        })
        .unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    let s = resolved.to_string_lossy();
    let owned = if s.get(..8).is_some_and(|p| p.eq_ignore_ascii_case(r"\\?\UNC\")) {
        format!(r"\\{}", &s[8..])
    } else {
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned()
    };
    if cfg!(windows) { owned.replace('/', "\\").to_lowercase() } else { owned }
}

fn same_source_or_sidecar(source: &Path, out_raw: &Path, target_shp: &Path) -> bool {
    let src_key = normalized_path_key(source);
    src_key == normalized_path_key(out_raw)
        || src_key == normalized_path_key(target_shp)
        || SHP_EXTS.iter().any(|ext| src_key == normalized_path_key(&target_shp.with_extension(ext)))
}

/// Fail-closed CRS check (`ExportService.cpp:150`, AGENTS.md): rejects missing, empty-WKT, local,
/// non-projected/non-geographic, `EPSG:<=0`, or non-transformable CRSs (never pass-through).
pub(crate) fn validate_source_srs(srs: Option<&SpatialRef>, title: &str) -> Result<(), EngineError> {
    let missing = || EngineError(format!("「{title}」 레이어에 좌표계가 없어 EPSG:5179로 바꿀 수 없습니다. 레이어 좌표계를 지정한 뒤 다시 시도하세요."));
    let Some(srs) = srs else { return Err(missing()) };
    let Ok(wkt) = srs.to_wkt() else { return Err(missing()) };
    if wkt.trim().is_empty() || srs.is_local() || (!srs.is_projected() && !srs.is_geographic()) { return Err(missing()); }
    if srs.auth_name().as_deref().is_some_and(|a| a.eq_ignore_ascii_case("EPSG")) && !matches!(srs.auth_code(), Ok(c) if c > 0) {
        return Err(missing());
    }
    let mut src = srs.clone();
    src.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    let mut dst_5179 = SpatialRef::from_epsg(5179)?;
    dst_5179.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    CoordTransform::new(&src, &dst_5179)
        .map_err(|e| EngineError(format!("「{title}」 레이어의 좌표계를 EPSG:5179로 변환할 수 없습니다: {e}")))?;
    Ok(())
}

/// Returns `true` when `path` carries a real geographic or projected SRS transformable to EPSG:5179.
pub fn shapefile_has_valid_srs(path: &Path) -> bool {
    if submit_shp_proj::ensure_submit_proj_db().is_err() { return false; }
    let Ok(ds) = open_single_source(path, None) else { return false };
    let Ok(layer) = ds.layer(0) else { return false };
    validate_source_srs(layer.spatial_ref().as_ref(), "").is_ok()
}

/// Writes `table` to a staged EPSG:5179 shapefile under the shared target-path lock, verifies
/// EPSG:5179 + exact count, checks `cancel` before Phase 1, and atomically replaces all sidecars.
pub(crate) fn write_table_atomic(
    table: &Table, out_shp: &Path, enc: SubmitEncoding, cancel: Option<&AtomicBool>,
) -> Result<(PathBuf, u64), EngineError> {
    submit_shp_proj::ensure_submit_proj_db()?;
    if table.rows.is_empty() { return Err(EngineError("이 레이어에는 도형이 없습니다.".to_owned())); }
    let (target, parent, stem) = prepare_target(out_shp)?;
    let _target_lock = TargetLockGuard::acquire(&target).ok_or_else(|| EngineError(TARGET_LOCKED_MSG.to_owned()))?;
    if cancelled(cancel) { return Err(EngineError(CANCELLED_MSG.to_owned())); }
    let mut notes = Vec::new();
    let names = field_names(&stem, &table.fields, &mut notes);
    let mut stage = StageDir::create_in(&parent)?;
    let staged_shp = stage.dir.join(format!("{stem}.shp"));
    write_table(&stem, table, &names, &staged_shp, enc).map_err(|e| {
        let detail = if e.is_empty() { String::new() } else { format!("\n{e}") };
        EngineError(format!("{stem}.shp를 쓰지 못했습니다. 저장 위치의 쓰기 권한과 남은 공간을 확인하세요.{detail}"))
    })?;
    let features = table.rows.len() as u64;
    verify_written(&staged_shp, features)?;
    for ext in SHP_EXTS {
        if !staged_shp.with_extension(ext).is_file() { return Err(EngineError(format!("{stem}.{ext} 파일이 생성되지 않았습니다."))); }
    }
    let backup_dir = stage.dir.join("backup");
    std::fs::create_dir(&backup_dir).map_err(|e| EngineError(format!("백업 임시 폴더를 만들 수 없습니다: {e}")))?;
    if let Err((err, preserve)) = replace_sidecars_inner(
        &staged_shp, &target, &backup_dir, cancel, |a, b| std::fs::rename(a, b), |a, b| std::fs::rename(a, b),
    ) {
        stage.preserve_backup = preserve;
        return Err(err);
    }
    Ok((target, features))
}

/// Exports one file-backed vector layer to EPSG:5179 SHP via PROJ with explicit output encoding,
/// optional source `.shp` encoding override, and optional cancellation checked before sidecar swap.
pub fn export_layer_to_epsg5179_shp_cancellable(
    source: &SubmitSource, out_shp: &Path, enc: SubmitEncoding, source_encoding: Option<&str>, cancel: Option<&AtomicBool>,
) -> Result<(PathBuf, u64), EngineError> {
    submit_shp_proj::ensure_submit_proj_db()?;
    let (target, _, _) = prepare_target(out_shp)?;
    if same_source_or_sidecar(&source.gpkg, out_shp, &target) {
        return Err(EngineError("원본 파일과 같은 경로에는 덮어쓸 수 없습니다. 다른 파일 이름을 선택하세요.".to_owned()));
    }
    if cancelled(cancel) { return Err(EngineError(CANCELLED_MSG.to_owned())); }
    {
        let ds = open_single_source(&source.gpkg, source_encoding)?;
        let layer = if source.table.is_empty() { ds.layer(0)? } else { ds.layer_by_name(&source.table)? };
        validate_source_srs(layer.spatial_ref().as_ref(), &source.title)?;
        if layer.feature_count() == 0 { return Err(EngineError("이 레이어에는 도형이 없습니다.".to_owned())); }
    }
    if cancelled(cancel) { return Err(EngineError(CANCELLED_MSG.to_owned())); }
    let table = read_single_layer(source, source_encoding).map_err(EngineError)?;
    write_table_atomic(&table, &target, enc, cancel)
}

/// Exports one file-backed vector layer to EPSG:5179 SHP via PROJ without cancellation.
pub fn export_layer_to_epsg5179_shp(
    source: &SubmitSource, out_shp: &Path, enc: SubmitEncoding, source_encoding: Option<&str>,
) -> Result<(PathBuf, u64), EngineError> {
    export_layer_to_epsg5179_shp_cancellable(source, out_shp, enc, source_encoding, None)
}

/// Converts a single vector layer into an EPSG:5179 UTF-8 ESRI Shapefile using PROJ (`CoordTransform`).
pub fn convert_layer_to_shp_5179(source: &SubmitSource, out_shp: &Path) -> Result<(PathBuf, u64), EngineError> {
    export_layer_to_epsg5179_shp(source, out_shp, SubmitEncoding::Utf8, None)
}

fn rollback_sidecars<R: FnMut(&Path, &Path) -> std::io::Result<()>>(
    placed: &[PathBuf], backed_up: &[(PathBuf, PathBuf)], mut restore: R,
) -> Result<(), (Vec<String>, bool)> {
    let (mut errs, mut restore_failed) = (Vec::new(), false);
    for dst in placed.iter().rev() {
        if let Err(e) = std::fs::remove_file(dst) {
            if e.kind() != std::io::ErrorKind::NotFound { errs.push(format!("임시 파일 {} 제거 실패: {e}", dst.display())); }
        }
    }
    for (bak, orig) in backed_up.iter().rev() {
        if let Err(e) = restore(bak, orig) {
            restore_failed = true;
            errs.push(format!("원본 {} 복구 실패: {e}", orig.display()));
        }
    }
    if errs.is_empty() { Ok(()) } else { Err((errs, !backed_up.is_empty() && restore_failed)) }
}

pub(crate) fn replace_sidecars_inner<F, R>(
    staged_shp: &Path, target: &Path, backup_dir: &Path, cancel: Option<&AtomicBool>, mut move_file: F, restore_file: R,
) -> Result<(), (EngineError, bool)>
where
    F: FnMut(&Path, &Path) -> std::io::Result<()>,
    R: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    let mut existing: Vec<(&str, PathBuf)> = Vec::new();
    for ext in SHP_EXTS.iter().copied().filter(|e| staged_shp.with_extension(e).is_file()).chain(AUX_EXTS) {
        let dst = target.with_extension(ext);
        match std::fs::symlink_metadata(&dst) {
            Ok(meta) if meta.file_type().is_file() => existing.push((ext, dst)),
            Ok(_) => return Err((EngineError(format!("기존 {} 경로가 일반 파일이 아니라 바꿀 수 없습니다.", dst.display())), false)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err((EngineError(format!("기존 {} 상태를 확인할 수 없습니다: {e}", dst.display())), false)),
        }
    }
    // Check cancellation immediately before mutating any target sidecar (never abort once Phase 1 starts).
    if cancelled(cancel) { return Err((EngineError(CANCELLED_MSG.to_owned()), false)); }
    let (mut backed_up, mut placed): (Vec<(PathBuf, PathBuf)>, Vec<PathBuf>) = (Vec::new(), Vec::new());
    let fail = |msg: String, placed: &[PathBuf], backed_up: &[(PathBuf, PathBuf)], rf: R| match rollback_sidecars(placed, backed_up, rf) {
        Ok(()) => Err((EngineError(msg), false)),
        Err((rb, true)) => Err((EngineError(format!("{msg} (원본 복구도 실패했습니다: {}; 원본 백업 보존 위치: {})", rb.join("; "), backup_dir.display())), true)),
        Err((rb, false)) => Err((EngineError(format!("{msg} (정리 실패: {})", rb.join("; "))), false)),
    };
    for (ext, dst) in existing {
        let bak = backup_dir.join(format!("bak.{ext}"));
        if let Err(e) = move_file(&dst, &bak) {
            return fail(format!("기존 {} 파일을 백업할 수 없습니다: {e}", dst.display()), &placed, &backed_up, restore_file);
        }
        backed_up.push((bak, dst));
    }
    for ext in SHP_EXTS.iter().copied().filter(|e| staged_shp.with_extension(e).is_file()) {
        let (src, dst) = (staged_shp.with_extension(ext), target.with_extension(ext));
        if let Err(e) = move_file(&src, &dst) {
            return fail(format!("{} 파일을 확정하지 못했습니다: {e}", dst.display()), &placed, &backed_up, restore_file);
        }
        placed.push(dst);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn replace_sidecars<F>(staged_shp: &Path, target: &Path, backup_dir: &Path, move_file: F) -> Result<(), EngineError>
where
    F: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    replace_sidecars_inner(staged_shp, target, backup_dir, None, move_file, |a, b| std::fs::rename(a, b)).map_err(|(e, _)| e)
}

#[cfg(test)]
#[path = "submit_shp_convert_tests.rs"]
mod tests;
