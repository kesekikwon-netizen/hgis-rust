//! Converts one vector layer (GPKG table or SHP) to an EPSG:5179 ESRI Shapefile via PROJ/GDAL.
//! C++: `LayerOps::convertToShp5179` (`LayerOps.cpp:2440-2451`) and `reprojectVectorLayer` (`:117-152`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use gdal::vector::LayerAccess;

use super::submit_shp_proj;
use super::submit_shp_read::read_single_layer;
use super::submit_shp_write::write_table;
use super::{field_names, open, verify_written, SubmitEncoding, SubmitSource};
use crate::EngineError;

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);
const SHP_EXTS: [&str; 5] = ["shp", "shx", "dbf", "prj", "cpg"];

struct StageDir(PathBuf);

impl StageDir {
    fn create_in(parent: &Path) -> Result<Self, EngineError> {
        let pid = std::process::id();
        for _ in 0..32 {
            let n = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!(".ka-hgis-5179-{pid}-{n}"));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(EngineError(format!("임시 폴더를 만들 수 없습니다: {e}"))),
            }
        }
        Err(EngineError("임시 폴더를 만들 수 없습니다.".to_owned()))
    }
}

impl Drop for StageDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Ensures the output path ends with `.shp` (`LayerOps.cpp:2446-2448`).
fn ensure_shp_path(out_shp: &Path) -> PathBuf {
    if out_shp
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("shp"))
    {
        out_shp.to_path_buf()
    } else {
        let mut os = out_shp.as_os_str().to_os_string();
        os.push(".shp");
        PathBuf::from(os)
    }
}

/// Converts a single vector layer into an EPSG:5179 UTF-8 ESRI Shapefile using PROJ (`CoordTransform`),
/// verifies the written file re-opens as EPSG:5179 with the exact feature count, and atomically replaces
/// the destination sidecars only after verification succeeds.
///
/// # Errors
/// Missing/unreadable source, missing source CRS (never passed through), PROJ failure, write/verify failure.
pub fn convert_layer_to_shp_5179(
    source: &SubmitSource,
    out_shp: &Path,
) -> Result<(PathBuf, u64), EngineError> {
    submit_shp_proj::ensure_submit_proj_db()?;
    if out_shp.to_string_lossy().trim().is_empty() {
        return Err(EngineError("저장할 파일 경로가 비어 있습니다.".to_owned()));
    }
    let target = ensure_shp_path(out_shp);
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err(EngineError(format!(
            "저장할 폴더를 찾을 수 없습니다: {}",
            parent.display()
        )));
    }
    // Fail-closed CRS check before staging (`ExportService.cpp:150`, AGENTS.md CRS rule).
    {
        let ds = open(&source.gpkg)?;
        let layer = if source.table.is_empty() {
            ds.layer(0)?
        } else {
            ds.layer_by_name(&source.table)?
        };
        if layer.spatial_ref().is_none() {
            return Err(EngineError(format!(
                "「{}」 레이어에 좌표계가 없어 EPSG:5179로 바꿀 수 없습니다. 레이어 좌표계를 지정한 뒤 다시 시도하세요.",
                source.title
            )));
        }
    }
    let table = read_single_layer(source).map_err(EngineError)?;
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "layer_5179".to_owned());
    let mut notes = Vec::new();
    let names = field_names(&stem, &table.fields, &mut notes);
    let stage = StageDir::create_in(parent)?;
    let staged_shp = stage.0.join(format!("{stem}.shp"));
    write_table(&stem, &table, &names, &staged_shp, SubmitEncoding::Utf8).map_err(|e| {
        let detail = if e.is_empty() {
            String::new()
        } else {
            format!("\n{e}")
        };
        EngineError(format!(
            "{stem}.shp를 쓰지 못했습니다. 저장 위치의 쓰기 권한과 남은 공간을 확인하세요.{detail}"
        ))
    })?;
    let features = table.rows.len() as u64;
    verify_written(&staged_shp, features)?;

    let backup_dir = stage.0.join("backup");
    std::fs::create_dir(&backup_dir)
        .map_err(|e| EngineError(format!("백업 임시 폴더를 만들 수 없습니다: {e}")))?;
    replace_sidecars(&staged_shp, &target, &backup_dir, |from, to| {
        std::fs::rename(from, to)
    })?;
    Ok((target, features))
}

fn rollback_sidecars(placed: &[PathBuf], backed_up: &[(PathBuf, PathBuf)]) {
    for dst in placed.iter().rev() {
        let _ = std::fs::remove_file(dst);
    }
    for (bak, orig) in backed_up.iter().rev() {
        let _ = std::fs::rename(bak, orig);
    }
}

/// Replaces all generated shapefile sidecars using a backup-and-rollback protocol so a failure on any
/// sidecar (e.g. `.shx` locked or occupied by a directory) restores the original dataset intact.
pub(crate) fn replace_sidecars<F>(
    staged_shp: &Path,
    target: &Path,
    backup_dir: &Path,
    mut move_file: F,
) -> Result<(), EngineError>
where
    F: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    let mut backed_up: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut placed: Vec<PathBuf> = Vec::new();

    for ext in SHP_EXTS {
        let src = staged_shp.with_extension(ext);
        if !src.is_file() {
            continue;
        }
        let dst = target.with_extension(ext);
        if std::fs::symlink_metadata(&dst).is_ok() {
            if !dst.is_file() {
                rollback_sidecars(&placed, &backed_up);
                return Err(EngineError(format!(
                    "기존 {} 경로가 일반 파일이 아니라 바꿀 수 없습니다.",
                    dst.display()
                )));
            }
            let bak = backup_dir.join(format!("bak.{ext}"));
            if let Err(e) = move_file(&dst, &bak) {
                rollback_sidecars(&placed, &backed_up);
                return Err(EngineError(format!(
                    "기존 {} 파일을 백업할 수 없습니다: {e}",
                    dst.display()
                )));
            }
            backed_up.push((bak, dst));
        }
    }

    for ext in SHP_EXTS {
        let src = staged_shp.with_extension(ext);
        if !src.is_file() {
            continue;
        }
        let dst = target.with_extension(ext);
        if let Err(e) = move_file(&src, &dst) {
            rollback_sidecars(&placed, &backed_up);
            return Err(EngineError(format!(
                "{} 파일을 확정하지 못했습니다: {e}",
                dst.display()
            )));
        }
        placed.push(dst);
    }
    Ok(())
}

#[cfg(test)]
#[path = "submit_shp_convert_tests.rs"]
mod tests;
