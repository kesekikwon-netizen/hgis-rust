//! Contextual query composition and interactive search dispatch for top app bar and `지역` popup
//! (`MainWindow::searchLocation`). Map-camera helpers live in `gui_ribbon_search_zoom.rs`.

use std::sync::atomic::Ordering;

use strata_net::address_search::{
    is_bare_lot_only, looks_like_lot, normalize_parcel_input, parse_lot_parts, KoreaRegionCatalog,
};

use crate::app_state::StrataAppState;

#[path = "gui_ribbon_search_worker.rs"]
mod worker;

fn query_starts_with_known_sido(query: &str) -> bool {
    let Some(first) = query.split_whitespace().next() else {
        return false;
    };
    let canon = KoreaRegionCatalog::canonical_sido(first);
    KoreaRegionCatalog::is_known_sido(&canon)
}

impl StrataAppState {
    /// Prepends currently selected `지역` context when the user types a bare jibun (`123-4`, `산 12-3`)
    /// or shorthand dong+jibun (`방촌동 123-4`) in the top search box.
    pub(crate) fn compose_contextual_search_query(&self, raw: &str) -> String {
        let norm = normalize_parcel_input(raw);
        if norm.is_empty() || query_starts_with_known_sido(&norm) {
            return norm;
        }
        let sido = self.ribbon.app_bar.selected_sido.trim();
        if sido.is_empty() {
            return norm;
        }
        let city = self.ribbon.app_bar.city_input.trim();
        let dong = self.ribbon.app_bar.dong_input.trim();
        if is_bare_lot_only(&norm) {
            return KoreaRegionCatalog::compose_address(sido, city, dong, &norm);
        }
        let first_tok = norm.split_whitespace().next().unwrap_or("");
        let starts_with_admin = first_tok.ends_with('시') || first_tok.ends_with('군') || first_tok.ends_with('구');
        if looks_like_lot(&norm) && !starts_with_admin {
            let mut parts = vec![KoreaRegionCatalog::canonical_sido(sido)];
            if !city.is_empty() && !norm.contains(city) {
                parts.push(city.to_owned());
            }
            parts.push(norm);
            return parts.join(" ");
        }
        norm
    }

    /// `KaAppBar::returnPressed` (`KaAppBar.cpp:54-57`) -> `MainWindow::searchLocation`
    pub(crate) fn run_app_bar_search(&mut self) {
        let raw = self.ribbon.app_bar.query.trim().to_owned();
        if raw.is_empty() {
            self.home_map.draw_guide_message = Some("주소·지번·지역·상호를 입력하세요".to_owned());
            return;
        }
        let effective = self.compose_contextual_search_query(&raw);
        let parcel = looks_like_lot(&effective);
        // Only attach the popup's verified 10-digit code when the user typed a bare lot number.
        let bjd10 = if is_bare_lot_only(&raw) {
            let canon = KoreaRegionCatalog::canonical_sido(&self.ribbon.app_bar.selected_sido);
            self.ribbon
                .app_bar
                .verified_bjd_code_for(&canon, &self.ribbon.app_bar.city_input, &self.ribbon.app_bar.dong_input)
                .map(str::to_owned)
        } else {
            None
        };
        self.execute_interactive_location_search(&effective, parcel, bjd10, false);
    }

    /// `지역` popup primary action: direct boundary zoom when lot is empty, or Tier-0 PNU exact
    /// jibun search with inline popup feedback when a lot number is entered.
    pub(crate) fn run_region_popup_search(&mut self) {
        let sido = self.ribbon.app_bar.selected_sido.clone();
        let city = self.ribbon.app_bar.city_input.clone();
        let dong = self.ribbon.app_bar.dong_input.clone();
        let lot = self.ribbon.app_bar.effective_lot_string();
        let q = KoreaRegionCatalog::compose_address(&sido, &city, &dong, &lot);
        if q.is_empty() {
            return;
        }
        let canon = KoreaRegionCatalog::canonical_sido(&sido);
        if lot.is_empty() {
            let bbox = self.ribbon.app_bar.selected_admin_bbox.or_else(|| {
                KoreaRegionCatalog::overview_bounds(&canon).map(|b| [b.west, b.south, b.east, b.north])
            });
            if let Some(bb) = bbox {
                self.ribbon.app_bar.query = q.clone();
                let polys = self.ribbon.app_bar.selected_admin_polygons.clone();
                self.zoom_to_admin_boundary(&q, bb, polys);
                self.close_region_popup();
            } else {
                self.ribbon.app_bar.region_search_status =
                    Some(Err("선택한 지역의 좌표 범위를 찾지 못했습니다.".to_owned()));
            }
            return;
        }
        let dong_trimmed = dong.trim();
        if dong_trimmed.is_empty() {
            self.ribbon.app_bar.region_search_status =
                Some(Err("법정동·읍·면·리를 먼저 선택해 주세요.".to_owned()));
            return;
        }
        if dong_trimmed.ends_with('읍') || dong_trimmed.ends_with('면') {
            self.ribbon.app_bar.region_search_status =
                Some(Err("읍·면 지역은 리(里)를 먼저 선택한 뒤 지번을 입력해 주세요.".to_owned()));
            return;
        }
        if parse_lot_parts(&lot).is_none() {
            self.ribbon.app_bar.region_search_status =
                Some(Err("지번 형식을 확인해 주세요. (예: 123, 123-4, 산 12-3)".to_owned()));
            return;
        }
        let bjd10 = self
            .ribbon
            .app_bar
            .verified_bjd_code_for(&canon, &city, &dong)
            .map(str::to_owned);
        self.ribbon.app_bar.query = q.clone();
        self.execute_interactive_location_search(&q, true, bjd10, true);
    }

    fn execute_interactive_location_search(
        &mut self,
        query: &str,
        parcel: bool,
        bjd_code10: Option<String>,
        from_region_popup: bool,
    ) {
        let query_owned = query.to_owned();
        let key = self.accounts.vworld_key.clone();
        self.start_async_location_search_routed(query, from_region_popup, move |cancel| {
            strata_net::address_search::execute_location_search_with_bjd_until(
                &query_owned,
                parcel,
                bjd_code10.as_deref(),
                &key,
                &|| cancel.load(Ordering::Relaxed),
            )
        });
    }
}

#[cfg(test)]
#[path = "gui_ribbon_search_tests.rs"]
mod tests;
