//! Background loader + latest-wins cancellation + concurrency cap for 4-level VWorld
//! administrative boundaries (`LT_C_ADSIDO_INFO`, `LT_C_ADSIGG_INFO`, `LT_C_ADEMD_INFO`,
//! `LT_C_ADRI_INFO`). Fetched ONLY on explicit user interaction (never during passive render/tests).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};

use eframe::egui;
use strata_net::vworld_client::{
    emd_boundaries_url, emd_code_prefix8, fetch_admin_boundaries_with_emd, ri_boundaries_url,
    sido_boundaries_url, sigungu_boundaries_url, AdminBoundaryFeature, AdminBoundaryLevel,
};

#[path = "region_map_cache.rs"]
mod cache;

pub(super) use cache::{emd_cache_key, ri_cache_key, sido_cache_key, sigungu_cache_key};
use cache::{is_ri_cache_key, read_disk_cache, simplify_features, write_disk_cache};

const MAX_ADMIN_FETCH_THREADS: usize = 4;

type BoundaryFetchRx = mpsc::Receiver<Result<Vec<AdminBoundaryFeature>, String>>;

enum CachedEntry {
    Ready(Vec<AdminBoundaryFeature>, u64),
    Empty,
}

struct InFlightFetch {
    key: String,
    cancel: Arc<AtomicBool>,
    rx: BoundaryFetchRx,
}

struct FetchSlotGuard(Arc<AtomicUsize>);

impl Drop for FetchSlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct RegionMapStore {
    cache: HashMap<String, CachedEntry>,
    errors: HashMap<String, String>,
    in_flight: Option<InFlightFetch>,
    next_rev: u64,
    active_threads: Arc<AtomicUsize>,
}

impl RegionMapStore {
    fn new() -> Self {
        Self {
            cache: HashMap::new(),
            errors: HashMap::new(),
            in_flight: None,
            next_rev: 1,
            active_threads: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn bump_rev(&mut self) -> u64 {
        let rev = self.next_rev;
        self.next_rev = self.next_rev.wrapping_add(1).max(1);
        rev
    }
}

fn store() -> &'static Mutex<RegionMapStore> {
    static STORE: OnceLock<Mutex<RegionMapStore>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(RegionMapStore::new()))
}

/// Polls any in-flight boundary fetch, storing simplified results in memory + disk cache.
pub(super) fn poll_region_map_loader(ctx: &egui::Context) {
    let Ok(mut st) = store().lock() else { return };
    let mut finished = None;
    if let Some(ref fl) = st.in_flight {
        match fl.rx.try_recv() {
            Ok(res) => finished = Some((fl.key.clone(), res)),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                finished = Some((fl.key.clone(), Err("경계 조회가 중단되었습니다.".to_owned())));
            }
        }
    }
    if let Some((key, res)) = finished {
        st.in_flight = None;
        match res {
            Ok(list) if !list.is_empty() => {
                write_disk_cache(&key, &list);
                let rev = st.bump_rev();
                st.cache.insert(key.clone(), CachedEntry::Ready(list, rev));
                st.errors.remove(&key);
            }
            Ok(_) => {
                if is_ri_cache_key(&key) {
                    write_disk_cache(&key, &[]);
                    st.cache.insert(key.clone(), CachedEntry::Empty);
                    st.errors.remove(&key);
                } else {
                    st.errors.insert(key, "상세 경계 자료가 없어 목록으로 표시합니다.".to_owned());
                }
            }
            Err(e) if e == "cancelled" => {}
            Err(e) => {
                st.errors.insert(key, e);
            }
        }
        ctx.request_repaint();
    }
}

/// Returns cached features + monotonic revision for `cache_key` (memory first, then disk cache).
pub(super) fn cached_boundaries_with_rev(cache_key: &str) -> Option<(Vec<AdminBoundaryFeature>, u64)> {
    let Ok(mut st) = store().lock() else { return None };
    match st.cache.get(cache_key) {
        Some(CachedEntry::Ready(list, rev)) => return Some((list.clone(), *rev)),
        Some(CachedEntry::Empty) => return None,
        None => {}
    }
    if let Some(disk) = read_disk_cache(cache_key) {
        if disk.is_empty() {
            st.cache.insert(cache_key.to_owned(), CachedEntry::Empty);
            return None;
        }
        let rev = st.bump_rev();
        st.cache.insert(cache_key.to_owned(), CachedEntry::Ready(disk.clone(), rev));
        return Some((disk, rev));
    }
    None
}

/// True when `cache_key` has been verified empty (e.g. an urban dong with zero `리`).
pub(super) fn is_known_empty(cache_key: &str) -> bool {
    let Ok(mut st) = store().lock() else { return false };
    match st.cache.get(cache_key) {
        Some(CachedEntry::Empty) => true,
        Some(CachedEntry::Ready(_, _)) => false,
        None => {
            if let Some(disk) = read_disk_cache(cache_key) {
                if disk.is_empty() {
                    st.cache.insert(cache_key.to_owned(), CachedEntry::Empty);
                    return true;
                }
                let rev = st.bump_rev();
                st.cache.insert(cache_key.to_owned(), CachedEntry::Ready(disk, rev));
            }
            false
        }
    }
}

/// Returns `(is_loading, last_error_for_key)`.
pub(super) fn loader_status(cache_key: &str) -> (bool, Option<String>) {
    let Ok(st) = store().lock() else { return (false, None) };
    let loading = st.in_flight.as_ref().is_some_and(|fl| fl.key == cache_key);
    (loading, st.errors.get(cache_key).cloned())
}

struct FetchSpec {
    cache_key: String,
    url: String,
    level: AdminBoundaryLevel,
    filter_sido: Option<String>,
    filter_city: Option<String>,
    filter_emd: Option<String>,
    code_prefix: Option<String>,
}

fn spawn_fetch(spec: FetchSpec) {
    if cfg!(test) || !strata_net::network::is_allowed() {
        return;
    }
    let Ok(mut st) = store().lock() else { return };
    if st.cache.contains_key(&spec.cache_key) {
        return;
    }
    if let Some(disk) = read_disk_cache(&spec.cache_key) {
        let entry = if disk.is_empty() {
            CachedEntry::Empty
        } else {
            let rev = st.bump_rev();
            CachedEntry::Ready(disk, rev)
        };
        st.cache.insert(spec.cache_key, entry);
        return;
    }
    if st.in_flight.as_ref().is_some_and(|fl| fl.key == spec.cache_key) {
        return;
    }
    // Cancel any older level fetch (latest-wins) and enforce the concurrent thread cap.
    if let Some(prev) = st.in_flight.take() {
        prev.cancel.store(true, Ordering::Relaxed);
    }
    let active = Arc::clone(&st.active_threads);
    let mut cur = active.load(Ordering::Acquire);
    loop {
        if cur >= MAX_ADMIN_FETCH_THREADS {
            st.errors.insert(spec.cache_key, "이전 경계 요청을 정리하는 중입니다. 잠시 후 다시 눌러 주세요.".to_owned());
            return;
        }
        match active.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(obs) => cur = obs,
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let (tx, rx) = mpsc::channel();
    st.errors.remove(&spec.cache_key);
    st.in_flight = Some(InFlightFetch { key: spec.cache_key, cancel, rx });
    let guard = FetchSlotGuard(active);
    let _ = std::thread::Builder::new().name("strata-region-map".to_owned()).spawn(move || {
        let _guard = guard;
        let res = fetch_admin_boundaries_with_emd(
            &spec.url,
            spec.level,
            spec.filter_sido.as_deref(),
            spec.filter_city.as_deref(),
            spec.filter_emd.as_deref(),
            spec.code_prefix.as_deref(),
            &|| worker_cancel.load(Ordering::Relaxed),
        )
        .map(|list| simplify_features(list, spec.level));
        let _ = tx.send(res);
    });
}

pub(super) fn request_sido_boundaries(api_key: &str) {
    let key = api_key.trim();
    if key.is_empty() { return; }
    spawn_fetch(FetchSpec {
        cache_key: sido_cache_key(), url: sido_boundaries_url(key), level: AdminBoundaryLevel::Sido,
        filter_sido: None, filter_city: None, filter_emd: None, code_prefix: None,
    });
}

pub(super) fn request_sigungu_boundaries(api_key: &str, canon_sido: &str, bbox_wgs84: [f64; 4], sido_code: Option<&str>) {
    let key = api_key.trim();
    if key.is_empty() || canon_sido.trim().is_empty() { return; }
    let pfx = sido_code.filter(|c| c.len() >= 2 && c.chars().all(|ch| ch.is_ascii_digit())).map(|c| c[..2].to_owned());
    spawn_fetch(FetchSpec {
        cache_key: sigungu_cache_key(canon_sido), url: sigungu_boundaries_url(key, bbox_wgs84, pfx.as_deref()),
        level: AdminBoundaryLevel::Sigungu, filter_sido: Some(canon_sido.to_owned()),
        filter_city: None, filter_emd: None, code_prefix: pfx,
    });
}

pub(super) fn request_emd_boundaries(api_key: &str, canon_sido: &str, city: &str, sig_code: Option<&str>) {
    let key = api_key.trim();
    if key.is_empty() || canon_sido.trim().is_empty() || city.trim().is_empty() { return; }
    let pfx = sig_code.filter(|c| c.len() >= 5 && c.chars().all(|ch| ch.is_ascii_digit())).map(|c| c[..5].to_owned());
    spawn_fetch(FetchSpec {
        cache_key: emd_cache_key(canon_sido, city), url: emd_boundaries_url(key, canon_sido, city, pfx.as_deref()),
        level: AdminBoundaryLevel::Emd, filter_sido: Some(canon_sido.to_owned()),
        filter_city: Some(city.to_owned()), filter_emd: None, code_prefix: pfx,
    });
}

pub(super) fn request_ri_boundaries(api_key: &str, canon_sido: &str, city: &str, emd: &str, emd_code: Option<&str>) {
    let key = api_key.trim();
    if key.is_empty() || canon_sido.trim().is_empty() || emd.trim().is_empty() { return; }
    let pfx = emd_code.and_then(emd_code_prefix8).map(str::to_owned);
    spawn_fetch(FetchSpec {
        cache_key: ri_cache_key(canon_sido, city, emd), url: ri_boundaries_url(key, canon_sido, city, emd, pfx.as_deref()),
        level: AdminBoundaryLevel::Ri, filter_sido: Some(canon_sido.to_owned()),
        filter_city: (!city.trim().is_empty()).then(|| city.to_owned()), filter_emd: Some(emd.to_owned()), code_prefix: pfx,
    });
}
