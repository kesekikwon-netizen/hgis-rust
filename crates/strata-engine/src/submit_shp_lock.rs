//! Process-wide RAII target-path lock shared by all EPSG:5179 SHP export paths
//! (right-click single-layer export and submit-dialog layer conversion, `S3-EXP5179-FIX2` R2-P1-1).

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::submit_shp_convert::normalized_path_key;

/// Error returned when another export is already writing the same target shapefile path.
pub(crate) const TARGET_LOCKED_MSG: &str =
    "같은 파일 경로로 이미 내보내기가 진행 중입니다. 끝난 뒤 다시 시도하세요.";

static ACTIVE_TARGETS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn active_targets() -> &'static Mutex<HashSet<String>> {
    ACTIVE_TARGETS.get_or_init(|| Mutex::new(HashSet::new()))
}

/// RAII guard preventing concurrent EPSG:5179 SHP exports from interleaving sidecar swaps
/// on the same target path. The mutex is held only for the HashSet insert/remove.
#[derive(Debug)]
pub struct TargetLockGuard(String);

impl TargetLockGuard {
    /// Acquires an exclusive process-wide lock for `target_shp` (canonicalized via `normalized_path_key`).
    /// Returns `None` if another export currently owns that path.
    #[must_use]
    pub fn acquire(target_shp: &Path) -> Option<Self> {
        let key = normalized_path_key(target_shp);
        let inserted = {
            let mut guard = active_targets().lock().unwrap_or_else(PoisonError::into_inner);
            guard.insert(key.clone())
        };
        if inserted { Some(Self(key)) } else { None }
    }
}

impl Drop for TargetLockGuard {
    fn drop(&mut self) {
        let mut guard = active_targets().lock().unwrap_or_else(PoisonError::into_inner);
        guard.remove(&self.0);
    }
}
