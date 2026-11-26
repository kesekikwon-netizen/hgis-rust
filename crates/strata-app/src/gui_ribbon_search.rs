//! 시·도 이동과 지역·주소 검색 — C++ `MainWindow::zoomToLocation` / `searchLocation`.
//!
//! PERF-02: Location search runs off the UI thread via `mpsc` + `generation ID` so stale replies
//! are discarded without blocking frames (`app_state.rs` stays untouched).
//! D1-B06: All WGS84 (EPSG:4326) and preset EPSG:5187 coordinates reproject into `work_crs`
//! through PROJ (`strata_engine::Transformer`).

use std::sync::atomic::Ordering;

use strata_net::address_search::LocationHit;
use strata_types::crs::WorkCrs;

use crate::app_state::{MainTab, StrataAppState};
use crate::ribbon::PENINSULA_REGION_TILES;

#[path = "gui_ribbon_search_worker.rs"]
mod worker;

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

    /// Reprojects a preset region tile center into `work_crs`, failing closed on PROJ/NaN errors (P2-2).
    pub(crate) fn apply_region_tile_move(&mut self, from_epsg: u32, center_xy: [f64; 2]) -> bool {
        let Some(xy) = reproject_to_work(from_epsg, self.work_crs, center_xy) else {
            self.home_map.draw_guide_message = Some(format!(
                "위치 좌표를 작업 좌표계(EPSG:{})로 변환하지 못했습니다.",
                self.work_crs.epsg_code()
            ));
            self.ribbon.app_bar.region_popup_open = false;
            self.ribbon.app_bar.address_popup_open = false;
            return false;
        };
        self.home_map.viewport.center_xy = xy;
        self.active_tab = MainTab::Map;
        self.home_map.draw_guide_message = Some(format!("지역·지번 「{}」 위치로 이동했습니다.", self.ribbon.app_bar.query));
        self.ribbon.app_bar.region_popup_open = false;
        self.ribbon.app_bar.address_popup_open = false;
        true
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
            self.active_tab = MainTab::Map;
            self.home_map.draw_guide_message = Some(format!("지역·지번 「{}」 위치로 이동했습니다.", self.ribbon.app_bar.query));
        } else if let Some(tile) = PENINSULA_REGION_TILES.iter().find(|t| t.name == self.ribbon.app_bar.selected_sido) {
            self.apply_region_tile_move(5187, tile.center_5187);
            return;
        } else {
            self.home_map.draw_guide_message = Some(format!("지역·지번 「{}」 위치를 찾지 못했습니다.", self.ribbon.app_bar.query));
        }
        self.ribbon.app_bar.region_popup_open = false;
        self.ribbon.app_bar.address_popup_open = false;
    }
}

#[cfg(test)]
#[path = "gui_ribbon_search_tests.rs"]
mod tests;
