//! Filesystem metadata and extent formatters for `modal_reference_data`
//! (`ReferenceInventory.cpp:41-171`).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Local};

/// Formats bytes using base-1024 traditional units (`ReferenceInventory.cpp:168-171`).
#[must_use]
pub(crate) fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats a filesystem modification timestamp as local `YYYY-MM-DD HH:MM`
/// (`ReferenceInventory.cpp:128`).
pub(super) fn format_mtime(mtime: Option<SystemTime>) -> String {
    match mtime {
        Some(t) => {
            let dt: DateTime<Local> = t.into();
            dt.format("%Y-%m-%d %H:%M").to_string()
        }
        None => "—".to_owned(),
    }
}

/// Total file size including shapefile companions or GeoPackage WAL (`ReferenceInventory.cpp:41-56`).
pub(super) fn dataset_bytes(path: &Path) -> Option<u64> {
    if !path.is_file() {
        return None;
    }
    let mut total = std::fs::metadata(path).ok()?.len();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "shp" {
        for companion in ["shx", "dbf", "prj", "cpg", "qix"] {
            let part = path.with_extension(companion);
            if let Ok(m) = std::fs::metadata(&part) {
                if m.is_file() {
                    total = total.saturating_add(m.len());
                }
            }
        }
    } else if ext == "gpkg" {
        let mut wal_os = path.as_os_str().to_os_string();
        wal_os.push("-wal");
        let wal = PathBuf::from(wal_os);
        if let Ok(m) = std::fs::metadata(&wal) {
            if m.is_file() {
                total = total.saturating_add(m.len());
            }
        }
    }
    Some(total)
}

/// Formats a work-CRS bounding box in km (`ReferenceInventory.cpp:58-74`).
pub(super) fn extent_label(extent: Option<[f64; 4]>) -> String {
    let Some([min_x, min_y, max_x, max_y]) = extent else {
        return "—".to_owned();
    };
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return "—".to_owned();
    }
    let w = (max_x - min_x).abs();
    let h = (max_y - min_y).abs();
    if w > 600_000.0 || h > 600_000.0 {
        return "전국 이상".to_owned();
    }
    if w < 1.0 && h < 1.0 {
        return "한 지점".to_owned();
    }
    let fmt_km = |m: f64| {
        if m < 10_000.0 {
            format!("{:.1}", m / 1000.0)
        } else {
            format!("{:.0}", m / 1000.0)
        }
    };
    format!("약 {} × {} km", fmt_km(w), fmt_km(h))
}

pub(super) fn first_existing_file(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|p| p.is_file())
}

pub(super) fn find_file_in_dir(dir: &Path, exact: &[&str], ext_filter: &[&str]) -> Option<PathBuf> {
    for name in exact {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if ext_filter.contains(&ext.as_str()) {
            return Some(p);
        }
    }
    None
}

pub(super) fn ring_extent(rings: &[Vec<[f64; 2]>]) -> Option<[f64; 4]> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut any = false;
    for ring in rings {
        for &[x, y] in ring {
            if x.is_finite() && y.is_finite() {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                any = true;
            }
        }
    }
    any.then_some([min_x, min_y, max_x, max_y])
}
