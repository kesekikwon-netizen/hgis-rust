//! Local JSON disk cache (`v3` versioned keys) and ring simplification (`geo::Simplify`)
//! for 4-level VWorld administrative boundaries (`region_map_worker.rs`).

use std::path::PathBuf;

use geo::{LineString, Simplify};
use strata_net::vworld_client::{AdminBoundaryFeature, AdminBoundaryLevel};

pub(crate) fn sido_cache_key() -> String {
    "sido_v3".to_owned()
}

pub(crate) fn sigungu_cache_key(canon_sido: &str) -> String {
    format!("sig_v3:{canon_sido}")
}

pub(crate) fn emd_cache_key(canon_sido: &str, city: &str) -> String {
    format!("emd_v3:{canon_sido}|{city}")
}

pub(crate) fn ri_cache_key(canon_sido: &str, city: &str, emd: &str) -> String {
    format!("ri_v3:{canon_sido}|{city}|{emd}")
}

pub(super) fn is_ri_cache_key(cache_key: &str) -> bool {
    cache_key.starts_with("ri_v3:")
}

fn cache_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("ka-hgis").join("admin_boundaries"))
}

fn cache_file_path(cache_key: &str) -> Option<PathBuf> {
    // Stable FNV-1a hex filename prevents path traversal or invalid Windows chars from Korean names.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in cache_key.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    Some(cache_dir()?.join(format!("b_{hash:016x}.json")))
}

/// Reads cached boundary features from local disk (`None` in unit tests).
/// Empty arrays are accepted only for `ri_v3:` (urban dongs legitimately have 0 `리`).
pub(super) fn read_disk_cache(cache_key: &str) -> Option<Vec<AdminBoundaryFeature>> {
    if cfg!(test) {
        return None;
    }
    let path = cache_file_path(cache_key)?;
    let bytes = std::fs::read(path).ok()?;
    let list: Vec<AdminBoundaryFeature> = serde_json::from_slice(&bytes).ok()?;
    if list.is_empty() && !is_ri_cache_key(cache_key) {
        return None;
    }
    Some(list)
}

pub(super) fn write_disk_cache(cache_key: &str, features: &[AdminBoundaryFeature]) {
    if cfg!(test) {
        return;
    }
    let Some(path) = cache_file_path(cache_key) else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(features) {
        let _ = std::fs::write(path, bytes);
    }
}

/// Simplifies exterior and interior rings via Ramer-Douglas-Peucker (`geo 0.33.1`, `Simplify::simplify(eps)`).
/// Enforces `simp.0.len() >= 4` so closed rings (first == last) stay valid polygons for Earcut.
pub(super) fn simplify_features(
    mut features: Vec<AdminBoundaryFeature>,
    level: AdminBoundaryLevel,
) -> Vec<AdminBoundaryFeature> {
    let eps = match level {
        AdminBoundaryLevel::Sido => 0.004,
        AdminBoundaryLevel::Sigungu => 0.0012,
        AdminBoundaryLevel::Emd => 0.00035,
        AdminBoundaryLevel::Ri => 0.00015,
    };
    for feat in &mut features {
        for poly in &mut feat.polygons {
            for ring in poly {
                if ring.len() > 8 {
                    let ls: LineString<f64> =
                        ring.iter().map(|&[x, y]| geo::coord! { x: x, y: y }).collect();
                    let simp = ls.simplify(eps);
                    if simp.0.len() >= 4 {
                        *ring = simp.0.into_iter().map(|c| [c.x, c.y]).collect();
                    }
                }
            }
        }
    }
    features
}
