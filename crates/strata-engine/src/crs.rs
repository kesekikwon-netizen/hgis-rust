//! 좌표 변환 — PROJ. QGIS `QgsCoordinateTransform(src, dst).transform` 과 같은 길
//! (`proj_create_crs_to_crs` + `proj_normalize_for_visualization`, 넓이 지정 없음).
//!
//! proj.db(EPSG 자료)는 실행 파일 안에 들어 있다 — proj-sys 의 PROJ 9.6.2 소스 빌드가
//! EMBED_RESOURCE_FILES=ON 이라 OSGeo4W 없이 다른 PC 에서도 그대로 돈다. PROJ 는 파일을 먼저 찾고
//! (filemanager.cpp `pj_open_lib_internal`: `PROJ_DATA` 환경 변수 → 실행 파일 기준 `..\share\proj` →
//! 빌드 폴더) 없을 때 안에 든 것을 쓴다. `PROJ_DATA` 를 따르는 것은 QGIS 와 같다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use proj::{Proj, ProjBuilder};

use crate::EngineError;

/// Maximum cached `(from_epsg, to_epsg)` PROJ transforms per thread.
const MAX_CACHED_PAIRS: usize = 128;

thread_local! {
    static TRANSFORMER_CACHE: RefCell<HashMap<(u32, u32), Rc<Proj>>> = RefCell::new(HashMap::new());
}

/// EPSG 좌표계 둘 사이의 변환기. 스레드 로컬 캐시로 반복 `proj.db` 조회를 피한다.
#[derive(Debug, Clone)]
pub struct Transformer {
    proj: Rc<Proj>,
}

impl Transformer {
    /// `EPSG:{from}` → `EPSG:{to}`.
    ///
    /// # Errors
    /// PROJ 가 변환을 만들지 못함(좌표계를 모름, proj.db 없음 등).
    pub fn new(from_epsg: u32, to_epsg: u32) -> Result<Self, EngineError> {
        let key = (from_epsg, to_epsg);
        if let Some(proj) = TRANSFORMER_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
            return Ok(Self { proj });
        }
        let built = ProjBuilder::new()
            .proj_known_crs(&format!("EPSG:{from_epsg}"), &format!("EPSG:{to_epsg}"), None)
            .map_err(|e| EngineError(e.to_string()))?;
        let proj = Rc::new(built);
        TRANSFORMER_CACHE.with(|cache| {
            let mut map = cache.borrow_mut();
            if map.len() < MAX_CACHED_PAIRS {
                map.insert(key, Rc::clone(&proj));
            }
        });
        Ok(Self { proj })
    }

    /// 점 하나.
    ///
    /// # Errors
    /// PROJ 가 이 점을 바꾸지 못함.
    pub fn transform(&self, xy: [f64; 2]) -> Result<[f64; 2], EngineError> {
        let (x, y) = self.proj.convert((xy[0], xy[1])).map_err(|e| EngineError(e.to_string()))?;
        Ok([x, y])
    }

    /// 점 여러 개(하나라도 실패하면 오류).
    ///
    /// # Errors
    /// PROJ 가 어느 점을 바꾸지 못함.
    pub fn transform_all(&self, points: &[[f64; 2]]) -> Result<Vec<[f64; 2]>, EngineError> {
        points.iter().map(|p| self.transform(*p)).collect()
    }

    #[cfg(test)]
    pub(crate) fn same_cached_proj(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.proj, &other.proj)
    }
}

/// Drops all cached PROJ transformers on the calling thread.
///
/// On Windows MSVC, `proj 0.31.0`'s `Drop for Proj` calls `proj_cleanup()`, which clears
/// PROJ's C++ global `NetworkChunkCache`. Rust's Windows TLS destructor runs inside
/// `LdrShutdownProcess` *after* MSVC CRT `atexit` destroys C++ statics, causing a
/// `0xC0000005` use-after-free on exit if the main thread's cache still holds `Proj` handles.
/// Call before returning from `main()`.
pub fn clear_thread_transformer_cache() {
    TRANSFORMER_CACHE.with(|cache| cache.borrow_mut().clear());
}

#[cfg(test)]
pub(crate) fn cached_pair_count() -> usize {
    TRANSFORMER_CACHE.with(|cache| cache.borrow().len())
}

/// Where a coordinate system is meant to be used, as the EPSG data in PROJ has it: `[west, south, east,
/// north]` in degrees (QGIS `QgsCoordinateReferenceSystem::bounds`). `None` when the data names no area.
///
/// # Errors
/// PROJ does not know the system.
pub fn area_of_use(epsg: u32) -> Result<Option<[f64; 4]>, EngineError> {
    let crs = Proj::new(&format!("EPSG:{epsg}")).map_err(|e| EngineError(e.to_string()))?;
    let (area, _name) = crs.area_of_use().map_err(|e| EngineError(e.to_string()))?;
    Ok(area.map(|a| [a.west, a.south, a.east, a.north]))
}

#[cfg(test)]
#[path = "crs_tests.rs"]
mod tests;
