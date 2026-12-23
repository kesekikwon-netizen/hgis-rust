//! Thread-local bounded LRU cache of PROJ-projected work-CRS tile mesh vertices (`f64`).
//!
//! A tile's ground coordinates in `work_crs` (EPSG:5187 / EPSG:5186) are invariant across pan and
//! zoom; only the final affine `meters_to_screen` projection changes per frame. Caching the PROJ
//! output per `(grid, work_epsg, z, tx, ty, steps)` eliminates 1,000-27,000 synchronous PROJ
//! C-FFI calls per pan frame with `0.0 m` geometric error (100% PROJ-derived per `AGENTS.md`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use strata_engine::Transformer;

use crate::basemap_tiles::{korea_grid_point_5179, tile_point_lon_lat, TileGrid};

/// Coarse tile meshes (`4x4` = 25 points ≈ 400 B each; 2048 entries ≈ 0.8 MB).
const COARSE_CAP: usize = 2048;
const COARSE_EVICT: usize = 512;
/// Fine rim meshes (`32x32` = 1089 points ≈ 17.4 KB each; 256 entries ≈ 4.4 MB).
const FINE_CAP: usize = 256;
const FINE_EVICT: usize = 64;

type MeshKey = (TileGrid, u32, u8, u32, u32, usize);
type SharedWorkPts = Arc<[[f64; 2]]>;

struct MeshBucket {
    tick: u64,
    entries: HashMap<MeshKey, (u64, SharedWorkPts)>,
}

impl MeshBucket {
    fn new() -> Self {
        Self { tick: 0, entries: HashMap::new() }
    }

    fn get(&mut self, key: &MeshKey) -> Option<SharedWorkPts> {
        let entry = self.entries.get_mut(key)?;
        self.tick = self.tick.wrapping_add(1).max(1);
        entry.0 = self.tick;
        Some(Arc::clone(&entry.1))
    }

    fn insert(&mut self, key: MeshKey, pts: SharedWorkPts, cap: usize, evict: usize) {
        if self.entries.len() >= cap && !self.entries.contains_key(&key) {
            let mut victims: Vec<(u64, MeshKey)> = self
                .entries
                .iter()
                .map(|(&k, &(t, _))| (t, k))
                .collect();
            victims.sort_unstable_by_key(|&(t, k)| (t, k.2, k.3, k.4));
            for (_, k) in victims.into_iter().take(evict) {
                self.entries.remove(&k);
            }
        }
        self.tick = self.tick.wrapping_add(1).max(1);
        self.entries.insert(key, (self.tick, pts));
    }
}

struct WorkMeshCache {
    coarse: MeshBucket,
    fine: MeshBucket,
}

thread_local! {
    static WORK_MESH_CACHE: RefCell<WorkMeshCache> = RefCell::new(WorkMeshCache {
        coarse: MeshBucket::new(),
        fine: MeshBucket::new(),
    });
}

/// Returns cached work-CRS `[f64; 2]` vertices for `tile`, computing once via PROJ on miss.
pub(crate) fn tile_work_points_cached(
    grid: TileGrid,
    work_epsg: u32,
    to_work: &Transformer,
    tile: (u8, u32, u32),
    n: usize,
) -> Option<SharedWorkPts> {
    if n == 0 {
        return None;
    }
    let key: MeshKey = (grid, work_epsg, tile.0, tile.1, tile.2, n);
    let hit = WORK_MESH_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if n <= 4 { cache.coarse.get(&key) } else { cache.fine.get(&key) }
    });
    if let Some(pts) = hit {
        return Some(pts);
    }
    // Compute outside RefCell borrow so PROJ work never holds a thread-local borrow.
    let (z, tx, ty) = tile;
    let mut pts = Vec::with_capacity((n + 1) * (n + 1));
    for j in 0..=n {
        for i in 0..=n {
            let fx = f64::from(tx) + i as f64 / n as f64;
            let fy = f64::from(ty) + j as f64 / n as f64;
            let src = match grid {
                TileGrid::WebMercator => {
                    let (lon, lat) = tile_point_lon_lat(z, fx, fy);
                    if !lon.is_finite() || !lat.is_finite() {
                        return None;
                    }
                    [lon, lat]
                }
                TileGrid::Korea5179 => korea_grid_point_5179(z, fx, fy)?,
            };
            let m = to_work.transform(src).ok()?;
            if !m[0].is_finite() || !m[1].is_finite() {
                return None;
            }
            pts.push(m);
        }
    }
    let shared: Arc<[[f64; 2]]> = Arc::from(pts);
    WORK_MESH_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if n <= 4 {
            cache.coarse.insert(key, Arc::clone(&shared), COARSE_CAP, COARSE_EVICT);
        } else {
            cache.fine.insert(key, Arc::clone(&shared), FINE_CAP, FINE_EVICT);
        }
    });
    Some(shared)
}
