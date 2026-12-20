//! Cleanup of stale app staging files beside the open survey (`SurveyFileHygiene.cpp:1-147`,
//! `MainWindowSession.cpp:1038-1064`). Recovery copies, preserved failed generations, session TEMP
//! folders and protected/recent files are never offered or deleted.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[path = "more_menu_hygiene_ui.rs"]
mod ui;
pub(crate) use ui::{open_dialog, render_dialog, PendingHygiene};

pub(crate) const PRESERVED_MARKER_NAME: &str = "보존-저장실패.txt";
pub(crate) const SCAN_MIN_AGE: Duration = Duration::from_secs(3600);
pub(crate) const REMOVE_MIN_AGE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StaleItem {
    pub(crate) path: PathBuf,
    pub(crate) kind: &'static str,
    pub(crate) is_dir: bool,
    pub(crate) bytes: u64,
    pub(crate) modified: Option<SystemTime>,
}

/// Exact app staging prefix/suffix matcher (`SurveyFileHygiene.cpp:20-38`).
fn kind_of(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    if name.starts_with("조사복구_") || name == "복구사본" {
        return None;
    }
    if path.is_dir() {
        if name.starts_with(".ka-survey-gen-") {
            return Some("저장 중 끊긴 세대");
        }
        if name.starts_with(".ka-survey-copy-") {
            return Some("저장 임시 사본");
        }
        if name.starts_with(".ka-new-survey-") {
            return Some("새 조사 만들기 임시");
        }
        if name.starts_with(".ka-hgis-export-") {
            return Some("제출 묶음 임시");
        }
        if name.starts_with("ka-hgis-tilepack-") {
            return Some("타일 묶음 임시");
        }
        return None;
    }
    if !path.is_file() {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".ka-new") {
        return Some("교체하지 못한 새 조사 파일");
    }
    if name.contains(".ka-writing-") {
        return Some("작업공간 저장 임시");
    }
    if name.starts_with(".ka-geotiff-") && lower.ends_with(".tif") {
        return Some("GeoTIFF 내보내기 임시");
    }
    None
}

fn is_preserved_generation(dir: &Path) -> bool {
    dir.join(PRESERVED_MARKER_NAME).exists()
}

fn norm_lower(path: &Path) -> String {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    abs.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn is_protected(item: &Path, is_dir: bool, protect_paths: &[PathBuf]) -> bool {
    let item_n = norm_lower(item);
    for raw in protect_paths {
        let p_n = norm_lower(raw);
        if p_n.is_empty() {
            continue;
        }
        if p_n == item_n {
            return true;
        }
        if is_dir && p_n.starts_with(&format!("{item_n}/")) {
            return true;
        }
    }
    false
}

fn measure(path: &Path) -> (Option<SystemTime>, u64) {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return (None, 0),
    };
    let mut newest = meta.modified().ok();
    if meta.is_file() {
        return (newest, meta.len());
    }
    let mut bytes = 0_u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if let Ok(m) = entry.metadata() {
                if let Ok(mt) = m.modified() {
                    newest = Some(match newest {
                        Some(cur) if cur > mt => cur,
                        _ => mt,
                    });
                }
                if m.is_dir() {
                    stack.push(p);
                } else if m.is_file() {
                    bytes = bytes.saturating_add(m.len());
                }
            }
        }
    }
    (newest, bytes)
}

fn qualifies(path: &Path, protect_paths: &[PathBuf], min_age: Duration) -> Option<StaleItem> {
    let kind = kind_of(path)?;
    let is_dir = path.is_dir();
    if is_dir
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(".ka-survey-gen-"))
        && is_preserved_generation(path)
    {
        return None;
    }
    if is_protected(path, is_dir, protect_paths) {
        return None;
    }
    let (newest, bytes) = measure(path);
    // Fail closed when age gating is active: missing mtime or future timestamps never qualify.
    if !min_age.is_zero() {
        let now = SystemTime::now();
        let mt = newest?;
        if !now.duration_since(mt).is_ok_and(|age| age >= min_age) {
            return None;
        }
    }
    Some(StaleItem {
        path: std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()),
        kind,
        is_dir,
        bytes,
        modified: newest,
    })
}

/// Scans the directory containing `survey_path` (non-recursive) for stale app staging items older
/// than `min_age` (`SurveyFileHygiene.cpp:108-123`).
#[must_use]
pub(crate) fn stale_staging_near(
    survey_path: &Path,
    protect_paths: &[PathBuf],
    min_age: Duration,
) -> Vec<StaleItem> {
    let Some(dir) = survey_path.parent().filter(|d| d.is_dir()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items: Vec<StaleItem> = entries
        .flatten()
        .filter_map(|e| qualifies(&e.path(), protect_paths, min_age))
        .collect();
    items.sort_by_key(|i| i.modified);
    items
}

/// Re-checks every safety rule at removal time and deletes only items that still qualify
/// (`SurveyFileHygiene.cpp:125-144`). Returns `(removed_count, failed_paths)`.
pub(crate) fn remove_stale_staging(
    confirmed: &[StaleItem],
    protect_paths: &[PathBuf],
    min_age: Duration,
) -> (usize, Vec<PathBuf>) {
    let mut removed = 0_usize;
    let mut failed = Vec::new();
    for item in confirmed {
        if !item.path.exists() {
            continue;
        }
        if qualifies(&item.path, protect_paths, min_age).is_none() {
            failed.push(item.path.clone());
            continue;
        }
        let ok = if item.is_dir {
            std::fs::remove_dir_all(&item.path).is_ok()
        } else {
            std::fs::remove_file(&item.path).is_ok()
        };
        if ok {
            removed += 1;
        } else {
            failed.push(item.path.clone());
        }
    }
    (removed, failed)
}

#[cfg(test)]
#[path = "more_menu_hygiene_tests.rs"]
mod tests;
