//! Discovery, extent-overlap pre-filtering, and spatial query-box helpers for local NAAS 분포지형
//! (`soil_type_geo`) SHP/GPKG archives and legacy C++ `토양도_흙토람.gpkg` files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use strata_engine::{Scope, Transformer};

use crate::soil_prepare::{FILE_NAME, NO_TRANSFORM, STORED_EPSG};
use crate::transfer::{Stopped, Why, CANCELLED};

/// Maximum recursion depth inside a user-configured shared soil library folder.
pub const MAX_WALK_DEPTH: usize = 3;
/// High safety cap against accidental root-drive selection while accommodating Korea's ~800 1:25k sheets.
pub const MAX_LIBRARY_FILES: usize = 4_096;
/// Padding in EPSG:5186 metres around each scope component before projecting to a file's CRS, absorbing
/// Bessel (`EPSG:2097`/`5174`) datum shifts and modified central meridian offsets (~300–650 m).
const QUERY_BOX_PAD_M: f64 = 1_000.0;
const SCOPE_NOTE: &str = "ka-hgis-scope.json";

fn canonical_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy().trim_end_matches(['\\', '/']).to_owned();
    if cfg!(windows) { raw.to_ascii_lowercase() } else { raw }
}

fn is_supported_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("shp") || e.eq_ignore_ascii_case("gpkg"))
}

fn is_generated_ref_dir(name: &str) -> bool {
    name.starts_with("ka-hgis-reference-") || name.starts_with("ka-hgis-soil-local-")
}

/// Shallow 1-level check for a legacy C++ `토양도_흙토람.gpkg` in `survey_folder` (zero GDAL/SQLite open).
#[must_use]
pub fn has_legacy_cpp_gpkg(survey_folder: &Path) -> bool {
    !find_legacy_cpp_gpkgs(survey_folder).is_empty()
}

/// Finds legacy C++ `토양도_흙토람.gpkg` files inside `survey_folder` (either directly in `survey_folder`
/// or inside `ka-hgis-reference-*` directories that lack a Rust `ka-hgis-scope.json`), ordered newest first
/// with deterministic path tie-breaking.
#[must_use]
pub fn find_legacy_cpp_gpkgs(survey_folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = Vec::new();
    let direct = survey_folder.join(FILE_NAME);
    if direct.is_file() {
        let mtime = std::fs::metadata(&direct).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        found.push((mtime, direct));
    }
    if let Ok(entries) = std::fs::read_dir(survey_folder) {
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() || !ft.is_dir() {
                continue;
            }
            let name = entry.file_name();
            if !name.to_str().is_some_and(|n| n.starts_with("ka-hgis-reference-")) {
                continue;
            }
            let dir = entry.path();
            if dir.join(SCOPE_NOTE).is_file() {
                continue;
            }
            let file = dir.join(FILE_NAME);
            if file.is_file() {
                let mtime = std::fs::metadata(&file).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                found.push((mtime, file));
            }
        }
    }
    found.sort_by(|(ta, pa), (tb, pb)| tb.cmp(ta).then_with(|| pa.cmp(pb)));
    found.into_iter().map(|(_, p)| p).collect()
}

/// Recursively collects `.shp` and `.gpkg` files inside `library_dir` up to `MAX_WALK_DEPTH`, skipping
/// symlinks, deduplicating canonical paths (NTFS junction safe), and skipping generated `ka-hgis-*` folders
/// only when inside `survey_folder` (so archived C++ folders inside a separate library remain discoverable).
///
/// # Errors
/// `Stopped::Cancelled` when `cancelled()` fires during directory traversal.
pub fn collect_library_files(
    library_dir: &Path,
    survey_folder: Option<&Path>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<PathBuf>, Stopped> {
    if cancelled() {
        return Err(Stopped::Cancelled(CANCELLED.to_owned()));
    }
    if !library_dir.is_dir() {
        return Ok(Vec::new());
    }
    let survey_key = survey_folder.map(canonical_key);
    let mut visited_dirs = HashSet::new();
    let mut visited_files = HashSet::new();
    let mut stack = vec![(library_dir.to_path_buf(), 0usize)];
    let mut files = Vec::new();

    while let Some((dir, depth)) = stack.pop() {
        if cancelled() {
            return Err(Stopped::Cancelled(CANCELLED.to_owned()));
        }
        let dir_key = canonical_key(&dir);
        if !visited_dirs.insert(dir_key.clone()) {
            continue;
        }
        let in_survey = survey_key.as_ref().is_some_and(|sk| {
            dir_key == *sk || dir_key.starts_with(&format!("{sk}\\")) || dir_key.starts_with(&format!("{sk}/"))
        });
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        let mut children: Vec<_> = read.flatten().collect();
        children.sort_by_key(|e| e.file_name());
        for entry in children {
            if cancelled() {
                return Err(Stopped::Cancelled(CANCELLED.to_owned()));
            }
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                let skip_self_gen = in_survey
                    && entry.file_name().to_str().is_some_and(is_generated_ref_dir);
                if !skip_self_gen && depth < MAX_WALK_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if ft.is_file() && is_supported_ext(&path) {
                if in_survey && path.file_name().and_then(|n| n.to_str()) == Some(FILE_NAME) {
                    continue;
                }
                if visited_files.insert(canonical_key(&path)) {
                    files.push(path);
                    if files.len() >= MAX_LIBRARY_FILES {
                        files.sort();
                        return Ok(files);
                    }
                }
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Computes padded query boxes in `src_epsg` for each disjoint polygon component of `scope` (`EPSG:5186`).
///
/// # Errors
/// `Stopped::Failed(Why::Data, NO_TRANSFORM)` when scope geometry or CRS transform fails.
pub fn component_query_boxes(scope: &Scope, src_epsg: u32) -> Result<Vec<[f64; 4]>, Stopped> {
    let polys = scope.polygons().map_err(|_| Stopped::Failed(Why::Data, NO_TRANSFORM.to_owned()))?;
    let mut boxes_5186 = Vec::with_capacity(polys.len());
    for rings in &polys {
        let Some(outer) = rings.first() else { continue };
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in outer {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        if b.iter().all(|v| v.is_finite()) && b[2] >= b[0] && b[3] >= b[1] {
            boxes_5186.push([
                b[0] - QUERY_BOX_PAD_M,
                b[1] - QUERY_BOX_PAD_M,
                b[2] + QUERY_BOX_PAD_M,
                b[3] + QUERY_BOX_PAD_M,
            ]);
        }
    }
    if boxes_5186.is_empty() {
        return Err(Stopped::Failed(Why::Data, NO_TRANSFORM.to_owned()));
    }
    if src_epsg == STORED_EPSG {
        return Ok(boxes_5186);
    }
    let tr = Transformer::new(STORED_EPSG, src_epsg)
        .map_err(|_| Stopped::Failed(Why::Data, NO_TRANSFORM.to_owned()))?;
    let mut out = Vec::with_capacity(boxes_5186.len());
    for b in boxes_5186 {
        let tb = tr.transform_box(b).map_err(|_| Stopped::Failed(Why::Data, NO_TRANSFORM.to_owned()))?;
        if tb.iter().all(|v| v.is_finite()) && tb[2] >= tb[0] && tb[3] >= tb[1] {
            out.push(tb);
        }
    }
    Ok(out)
}

/// Fast-reject predicate using file/table extent metadata. Never falsely rejects when `extent` is missing,
/// non-finite, inverted, or degenerate `[0,0,0,0]` with `rows > 0`.
#[must_use]
pub fn extent_overlaps_any(extent: Option<[f64; 4]>, rows: u64, queries: &[[f64; 4]]) -> bool {
    if rows == 0 || queries.is_empty() {
        return false;
    }
    let Some(e) = extent else {
        return true;
    };
    let finite_ordered = e.iter().all(|v| v.is_finite()) && e[2] >= e[0] && e[3] >= e[1];
    let all_zero = e.iter().all(|v| *v == 0.0);
    if !finite_ordered || all_zero {
        return true;
    }
    queries.iter().any(|q| e[2] >= q[0] && e[0] <= q[2] && e[3] >= q[1] && e[1] <= q[3])
}
