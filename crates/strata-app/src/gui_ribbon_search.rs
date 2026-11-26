//! 시·도 이동과 지역·주소 검색 — C++ `MainWindow::zoomToLocation` / `searchLocation`.
//!
//! PERF-02: Location search runs off the UI thread via `mpsc` + `generation ID` so stale replies
//! are discarded without blocking frames (`app_state.rs` stays untouched).
//! D1-B06: All WGS84 (EPSG:4326) and preset EPSG:5187 coordinates reproject into `work_crs`
//! through PROJ (`strata_engine::Transformer`).

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use strata_net::address_search::LocationHit;
use strata_types::crs::WorkCrs;

use crate::app_state::{MainTab, StrataAppState};
use crate::ribbon::PENINSULA_REGION_TILES;

type SearchOutcome = Result<Vec<LocationHit>, String>;

struct PendingLocationSearch {
    cancel: Arc<AtomicBool>,
    receiver: Receiver<(u64, SearchOutcome)>,
}

#[derive(Default)]
struct LocationSearchWorker {
    generation: u64,
    pending: Option<PendingLocationSearch>,
}

thread_local! {
    // Kept here so `app_state.rs` stays unmodified; isolated per thread.
    static LOCATION_SEARCH: RefCell<LocationSearchWorker> =
        RefCell::new(LocationSearchWorker::default());
}

fn reproject_to_work(from_epsg: u32, work_crs: WorkCrs, xy: [f64; 2]) -> Option<[f64; 2]> {
    let to_epsg = work_crs.epsg_code();
    let out = if from_epsg == to_epsg {
        xy
    } else {
        strata_engine::Transformer::new(from_epsg, to_epsg).ok()?.transform(xy).ok()?
    };
    (out[0].is_finite() && out[1].is_finite()).then_some(out)
}

impl StrataAppState {
    /// `MainWindowRibbon.cpp:600-620` — 시·도 칩을 누르면 해당 시·도 개관 범위(overviewBounds)로 지도 이동
    pub(crate) fn zoom_to_sido_overview(&mut self, sido: &str) {
        if let Some(bounds) = strata_net::address_search::KoreaRegionCatalog::overview_bounds(sido) {
            let hit = LocationHit {
                title: strata_net::address_search::KoreaRegionCatalog::canonical_sido(sido),
                detail: String::new(),
                lon: (bounds.west + bounds.east) * 0.5,
                lat: (bounds.south + bounds.north) * 0.5,
                bbox: Some([bounds.west, bounds.south, bounds.east, bounds.north]),
                pnu: String::new(),
            };
            self.zoom_to_location_hit(&hit);
        } else if let Some(tile) = PENINSULA_REGION_TILES.iter().find(|t| t.name == sido) {
            if let Some(xy) = reproject_to_work(5187, self.work_crs, tile.center_5187) {
                self.home_map.viewport.center_xy = xy;
                self.active_tab = MainTab::Map;
            }
        }
    }

    /// `MainWindow::zoomToLocation` (`MainWindow.cpp:2833-2890`) 1:1
    pub(crate) fn zoom_to_location_hit(&mut self, hit: &LocationHit) {
        let (mut lon, mut lat) = (hit.lon, hit.lat);
        if lon.abs() <= 90.0 && lat.abs() > 90.0 {
            std::mem::swap(&mut lon, &mut lat);
        }
        let work_epsg = self.work_crs.epsg_code();
        let Ok(xf) = strata_engine::Transformer::new(4326, work_epsg) else {
            self.home_map.draw_guide_message =
                Some(format!("좌표 변환기(EPSG:4326→EPSG:{work_epsg})를 초기화하지 못했습니다."));
            return;
        };
        let Ok(p) = xf.transform([lon, lat]) else {
            self.home_map.draw_guide_message =
                Some(format!("위치 좌표를 작업 좌표계(EPSG:{work_epsg})로 변환하지 못했습니다."));
            return;
        };
        if !p[0].is_finite() || !p[1].is_finite() {
            self.home_map.draw_guide_message = Some(format!("유효하지 않은 위치 좌표입니다: {}", hit.title));
            return;
        }
        self.home_map.viewport.center_xy = p;
        if !hit.pnu.is_empty() {
            // 지번 필지 정확 검색: ~1:2,500 축척 (0.65 m/px)
            self.home_map.viewport.meters_per_pixel = 0.65;
        } else if let Some([west, south, east, north]) = hit.bbox {
            if let (Ok(sw), Ok(ne)) = (xf.transform([west, south]), xf.transform([east, north])) {
                let span_m = (ne[0] - sw[0]).abs().max((ne[1] - sw[1]).abs()) * 1.2;
                if span_m.is_finite() {
                    self.home_map.viewport.meters_per_pixel = (span_m / 900.0).clamp(0.5, 250.0);
                }
            }
        } else {
            // 도로명·장소 점 위치: ~1:5,000 축척 (1.25 m/px)
            self.home_map.viewport.meters_per_pixel = 1.25;
        }
        self.active_tab = MainTab::Map;
        self.home_map.draw_guide_message = Some(format!("위치 이동: {}", hit.title));
    }

    /// `KaAppBar::returnPressed` (`KaAppBar.cpp:54-57`) -> `MainWindow::searchLocation`
    pub(crate) fn run_app_bar_search(&mut self) {
        let q = self.ribbon.app_bar.query.trim().to_owned();
        if q.is_empty() {
            self.home_map.draw_guide_message = Some("주소·지번·지역·상호를 입력하세요".to_owned());
            return;
        }
        let parcel = strata_net::address_search::looks_like_lot(&q);
        self.execute_interactive_location_search(&q, parcel);
    }

    /// `KaRegionLocator::emitSearch` (`KaRegionLocator.cpp:273-286`) -> `MainWindow::searchLocation`
    pub(crate) fn run_region_popup_search(&mut self) {
        let q = strata_net::address_search::KoreaRegionCatalog::compose_address(
            &self.ribbon.app_bar.selected_sido,
            &self.ribbon.app_bar.city_input,
            &self.ribbon.app_bar.dong_input,
            &self.ribbon.app_bar.lot_input,
        );
        if q.is_empty() {
            return;
        }
        let parcel = !self.ribbon.app_bar.lot_input.trim().is_empty();
        self.search_region_locator_address();
        self.ribbon.app_bar.query = q.clone();
        self.execute_interactive_location_search(&q, parcel);
    }

    fn execute_interactive_location_search(&mut self, query: &str, parcel: bool) {
        let query_owned = query.to_owned();
        let key = self.accounts.vworld_key.clone();
        self.start_async_location_search_with(query, move |cancel| {
            strata_net::address_search::execute_location_search_until(
                &query_owned,
                parcel,
                &key,
                &|| cancel.load(Ordering::Relaxed),
            )
        });
    }

    pub(crate) fn start_async_location_search_with<F>(&mut self, query: &str, job: F)
    where
        F: FnOnce(Arc<AtomicBool>) -> SearchOutcome + Send + 'static,
    {
        self.ribbon.app_bar.search_results_modal.clear();
        self.ribbon.app_bar.search_error_modal = None;
        self.home_map.draw_guide_message = Some(format!("위치 검색 중: {query}"));

        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let gen_id = LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            if let Some(prev) = worker.pending.take() {
                prev.cancel.store(true, Ordering::Relaxed);
            }
            worker.generation = worker.generation.wrapping_add(1);
            let next_gen = worker.generation;
            worker.pending = Some(PendingLocationSearch { cancel: Arc::clone(&cancel), receiver: rx });
            next_gen
        });
        if std::thread::Builder::new()
            .name("location-search".to_owned())
            .spawn(move || {
                let outcome = job(cancel);
                let _ = tx.send((gen_id, outcome));
            })
            .is_err()
        {
            LOCATION_SEARCH.with(|slot| {
                let mut worker = slot.borrow_mut();
                if worker.generation == gen_id {
                    worker.pending = None;
                }
            });
            let msg = "위치 검색 스레드를 시작하지 못했습니다.".to_owned();
            self.home_map.draw_guide_message = Some(msg.clone());
            self.ribbon.app_bar.search_error_modal = Some(msg);
        }
    }

    /// Polls the background location-search channel each frame, discarding stale generations.
    pub(crate) fn poll_location_search(&mut self, ctx: &egui::Context) {
        enum PollState { Idle, Waiting, Ready(SearchOutcome), Disconnected }
        let state = LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            let Some(pending) = worker.pending.as_ref() else { return PollState::Idle; };
            match pending.receiver.try_recv() {
                Ok((reply_gen, outcome)) => {
                    let expected = worker.generation;
                    worker.pending = None;
                    if reply_gen == expected { PollState::Ready(outcome) } else { PollState::Idle }
                }
                Err(TryRecvError::Empty) => PollState::Waiting,
                Err(TryRecvError::Disconnected) => {
                    worker.pending = None;
                    PollState::Disconnected
                }
            }
        });
        match state {
            PollState::Idle => {}
            PollState::Waiting => ctx.request_repaint_after(Duration::from_millis(50)),
            PollState::Ready(outcome) => self.apply_location_search_outcome(outcome),
            PollState::Disconnected => {
                let msg = "위치 검색 작업이 예기치 않게 종료되었습니다.".to_owned();
                self.home_map.draw_guide_message = Some(msg.clone());
                self.ribbon.app_bar.search_error_modal = Some(msg);
            }
        }
    }

    fn apply_location_search_outcome(&mut self, outcome: SearchOutcome) {
        match outcome {
            Ok(hits) if hits.len() == 1 => self.zoom_to_location_hit(&hits[0]),
            Ok(hits) if hits.len() > 1 => {
                self.ribbon.app_bar.selected_hit_idx = 0;
                self.ribbon.app_bar.search_results_modal = hits;
            }
            Ok(_) => {
                self.home_map.draw_guide_message = Some("검색 결과 없음".to_owned());
                self.ribbon.app_bar.search_error_modal = Some("검색 결과 없음".to_owned());
            }
            Err(msg) if msg == "cancelled" => {}
            Err(msg) => {
                self.home_map.draw_guide_message = Some(msg.clone());
                self.ribbon.app_bar.search_error_modal = Some(msg);
            }
        }
    }

    /// `KaRegionLocator::emitSearch` 오프라인/단위시험 경로 (`gui_shell.rs:820-842`)
    pub fn search_region_locator_address(&mut self) {
        let full_addr = format!(
            "{} {} {} {}",
            self.ribbon.app_bar.selected_sido,
            self.ribbon.app_bar.city_input.trim(),
            self.ribbon.app_bar.dong_input.trim(),
            self.ribbon.app_bar.lot_input.trim()
        );
        self.ribbon.app_bar.query = full_addr.trim().to_owned();
        let lot = self.ribbon.app_bar.lot_input.trim();
        if let Some(parcel) = self.home_map.real_survey.cadastral_parcels.iter().find(|p| !lot.is_empty() && p.jibun.contains(lot)) {
            self.home_map.viewport.center_xy = parcel.center;
            self.home_map.viewport.meters_per_pixel = 1.25;
        } else if let Some(tile) = PENINSULA_REGION_TILES.iter().find(|t| t.name == self.ribbon.app_bar.selected_sido) {
            if let Some(xy) = reproject_to_work(5187, self.work_crs, tile.center_5187) {
                self.home_map.viewport.center_xy = xy;
            }
        }
        self.active_tab = MainTab::Map;
        self.home_map.draw_guide_message = Some(format!("지역·지번 「{}」 위치로 이동했습니다.", self.ribbon.app_bar.query));
        self.ribbon.app_bar.region_popup_open = false;
        self.ribbon.app_bar.address_popup_open = false;
    }

    #[cfg(test)]
    pub(crate) fn inject_disconnected_location_search_for_test(&mut self) {
        let (tx, rx) = mpsc::channel::<(u64, SearchOutcome)>();
        drop(tx);
        LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            worker.generation = worker.generation.wrapping_add(1);
            worker.pending = Some(PendingLocationSearch { cancel: Arc::new(AtomicBool::new(false)), receiver: rx });
        });
    }

    #[cfg(test)]
    pub(crate) fn is_location_search_pending(&self) -> bool {
        LOCATION_SEARCH.with(|slot| slot.borrow().pending.is_some())
    }
}

#[cfg(test)]
#[path = "gui_ribbon_search_tests.rs"]
mod tests;
