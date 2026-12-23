//! 4-level drilldown state transitions (`apply_region_map_action`) and active-level boundary
//! prefetching for the unified `지역` popup (`gui_ribbon_region.rs`).

use strata_net::address_search::KoreaRegionCatalog;
use strata_net::vworld_client::terminal_emd_bjd10;

use crate::app_state::StrataAppState;
use crate::ribbon::RegionMapLevel;

use super::region_map_paint::RegionMapAction;
use super::region_map_worker::{
    request_emd_boundaries, request_ri_boundaries, request_sido_boundaries,
    request_sigungu_boundaries,
};

impl StrataAppState {
    pub(crate) fn close_region_popup(&mut self) {
        self.ribbon.app_bar.region_popup_open = false;
        self.ribbon.app_bar.address_popup_open = false;
        self.cancel_popup_location_search();
    }

    /// Re-triggers boundary fetch for the current active level when the user re-opens `지역`.
    pub(crate) fn ensure_active_region_level_loaded(&self) {
        let key = &self.accounts.vworld_key;
        request_sido_boundaries(key);
        let canon = KoreaRegionCatalog::canonical_sido(&self.ribbon.app_bar.selected_sido);
        match self.ribbon.app_bar.region_map_level {
            RegionMapLevel::Nation => {}
            RegionMapLevel::Sido => {
                if let Some(b) = KoreaRegionCatalog::overview_bounds(&canon) {
                    let code = (!self.ribbon.app_bar.selected_sido_code.is_empty())
                        .then_some(self.ribbon.app_bar.selected_sido_code.as_str());
                    request_sigungu_boundaries(key, &canon, [b.west, b.south, b.east, b.north], code);
                }
            }
            RegionMapLevel::Sigungu => {
                let code = (!self.ribbon.app_bar.selected_sig_code.is_empty())
                    .then_some(self.ribbon.app_bar.selected_sig_code.as_str());
                request_emd_boundaries(key, &canon, &self.ribbon.app_bar.city_input, code);
            }
            RegionMapLevel::Emd => {
                let code = (!self.ribbon.app_bar.selected_emd_code.is_empty())
                    .then_some(self.ribbon.app_bar.selected_emd_code.as_str());
                request_ri_boundaries(
                    key,
                    &canon,
                    &self.ribbon.app_bar.city_input,
                    &self.ribbon.app_bar.selected_emd_name,
                    code,
                );
            }
        }
    }

    pub(crate) fn apply_region_map_action(&mut self, action: RegionMapAction) {
        let key = self.accounts.vworld_key.clone();
        self.cancel_popup_location_search();
        self.ribbon.app_bar.region_filter.clear();

        match action {
            RegionMapAction::BackToNation => {
                self.ribbon.app_bar.region_map_level = RegionMapLevel::Nation;
                self.ribbon.app_bar.selected_sido.clear();
                self.ribbon.app_bar.selected_sido_code.clear();
                self.ribbon.app_bar.city_input.clear();
                self.ribbon.app_bar.selected_sig_code.clear();
                self.ribbon.app_bar.dong_input.clear();
                self.ribbon.app_bar.selected_emd_name.clear();
                self.ribbon.app_bar.selected_emd_code.clear();
                self.ribbon.app_bar.clear_bjd_binding();
                self.ribbon.app_bar.selected_admin_bbox = None;
                self.ribbon.app_bar.selected_admin_polygons.clear();
                request_sido_boundaries(&key);
            }
            RegionMapAction::BackToSido => {
                let canon = KoreaRegionCatalog::canonical_sido(&self.ribbon.app_bar.selected_sido);
                self.ribbon.app_bar.selected_emd_name.clear();
                self.ribbon.app_bar.selected_emd_code.clear();
                self.ribbon.app_bar.dong_input.clear();
                self.ribbon.app_bar.clear_bjd_binding();
                self.ribbon.app_bar.selected_admin_polygons.clear();
                if canon == "세종특별자치시" {
                    self.ribbon.app_bar.region_map_level = RegionMapLevel::Nation;
                    self.ribbon.app_bar.selected_sido.clear();
                    self.ribbon.app_bar.selected_sido_code.clear();
                    self.ribbon.app_bar.city_input.clear();
                    self.ribbon.app_bar.selected_sig_code.clear();
                    self.ribbon.app_bar.selected_admin_bbox = None;
                    request_sido_boundaries(&key);
                    return;
                }
                self.ribbon.app_bar.region_map_level = RegionMapLevel::Sido;
                self.ribbon.app_bar.city_input.clear();
                self.ribbon.app_bar.selected_sig_code.clear();
                self.ribbon.app_bar.selected_admin_bbox =
                    KoreaRegionCatalog::overview_bounds(&canon).map(|b| [b.west, b.south, b.east, b.north]);
                if let Some(bb) = self.ribbon.app_bar.selected_admin_bbox {
                    let code = (!self.ribbon.app_bar.selected_sido_code.is_empty())
                        .then_some(self.ribbon.app_bar.selected_sido_code.as_str());
                    request_sigungu_boundaries(&key, &canon, bb, code);
                }
            }
            RegionMapAction::BackToSigungu => {
                self.ribbon.app_bar.region_map_level = RegionMapLevel::Sigungu;
                self.ribbon.app_bar.selected_emd_name.clear();
                self.ribbon.app_bar.selected_emd_code.clear();
                self.ribbon.app_bar.dong_input.clear();
                self.ribbon.app_bar.clear_bjd_binding();
                self.ribbon.app_bar.selected_admin_polygons.clear();
                let canon = KoreaRegionCatalog::canonical_sido(&self.ribbon.app_bar.selected_sido);
                self.ribbon.app_bar.selected_admin_bbox =
                    KoreaRegionCatalog::overview_bounds(&canon).map(|b| [b.west, b.south, b.east, b.north]);
                let code = (!self.ribbon.app_bar.selected_sig_code.is_empty())
                    .then_some(self.ribbon.app_bar.selected_sig_code.as_str());
                request_emd_boundaries(&key, &canon, &self.ribbon.app_bar.city_input, code);
            }
            RegionMapAction::PickSido { short_name, code, bbox, polygons, jump_now } => {
                let canon = KoreaRegionCatalog::canonical_sido(&short_name);
                self.ribbon.app_bar.selected_sido = short_name;
                self.ribbon.app_bar.selected_sido_code = code.clone();
                self.ribbon.app_bar.selected_sig_code.clear();
                self.ribbon.app_bar.selected_emd_name.clear();
                self.ribbon.app_bar.selected_emd_code.clear();
                self.ribbon.app_bar.city_input.clear();
                self.ribbon.app_bar.dong_input.clear();
                self.ribbon.app_bar.lot_input.clear();
                self.ribbon.app_bar.lot_mountain = false;
                self.ribbon.app_bar.clear_bjd_binding();
                self.ribbon.app_bar.selected_admin_bbox = Some(bbox);
                self.ribbon.app_bar.selected_admin_polygons = polygons.clone();
                // Keep popup_escape_tests.rs contract: clicking a province opens the address form.
                self.ribbon.app_bar.region_popup_open = false;
                self.ribbon.app_bar.address_popup_open = true;

                if canon == "세종특별자치시" {
                    self.ribbon.app_bar.city_input = "세종시".to_owned();
                    self.ribbon.app_bar.selected_sig_code = "36110".to_owned();
                    self.ribbon.app_bar.region_map_level = RegionMapLevel::Sigungu;
                    request_emd_boundaries(&key, &canon, "세종시", Some("36110"));
                } else {
                    self.ribbon.app_bar.region_map_level = RegionMapLevel::Sido;
                    request_sigungu_boundaries(&key, &canon, bbox, (!code.is_empty()).then_some(code.as_str()));
                }
                if jump_now {
                    self.zoom_to_admin_boundary(&canon, bbox, polygons);
                    self.close_region_popup();
                }
            }
            RegionMapAction::PickSigungu { city, code, bbox, polygons, jump_now } => {
                let canon = KoreaRegionCatalog::canonical_sido(&self.ribbon.app_bar.selected_sido);
                self.ribbon.app_bar.city_input = city.clone();
                self.ribbon.app_bar.selected_sig_code = code.clone();
                self.ribbon.app_bar.selected_emd_name.clear();
                self.ribbon.app_bar.selected_emd_code.clear();
                self.ribbon.app_bar.dong_input.clear();
                self.ribbon.app_bar.clear_bjd_binding();
                self.ribbon.app_bar.selected_admin_bbox = bbox;
                self.ribbon.app_bar.selected_admin_polygons = polygons.clone();
                self.ribbon.app_bar.region_map_level = RegionMapLevel::Sigungu;
                request_emd_boundaries(&key, &canon, &city, (!code.is_empty()).then_some(code.as_str()));
                if jump_now {
                    if let Some(bb) = bbox {
                        self.zoom_to_admin_boundary(&format!("{canon} {city}"), bb, polygons);
                        self.close_region_popup();
                    }
                }
            }
            RegionMapAction::PickEmd { dong, code, bbox, polygons, jump_now } => {
                let canon = KoreaRegionCatalog::canonical_sido(&self.ribbon.app_bar.selected_sido);
                let city = self.ribbon.app_bar.city_input.clone();
                self.ribbon.app_bar.selected_admin_bbox = bbox;
                self.ribbon.app_bar.selected_admin_polygons = polygons.clone();
                if dong.ends_with('읍') || dong.ends_with('면') {
                    self.ribbon.app_bar.selected_emd_name = dong.clone();
                    self.ribbon.app_bar.selected_emd_code = code.clone();
                    self.ribbon.app_bar.dong_input = dong.clone();
                    self.ribbon.app_bar.clear_bjd_binding();
                    self.ribbon.app_bar.region_map_level = RegionMapLevel::Emd;
                    request_ri_boundaries(&key, &canon, &city, &dong, (!code.is_empty()).then_some(code.as_str()));
                } else {
                    self.ribbon.app_bar.selected_emd_name.clear();
                    self.ribbon.app_bar.selected_emd_code.clear();
                    self.ribbon.app_bar.dong_input = dong.clone();
                    if let Some(bjd10) = terminal_emd_bjd10(&dong, &code) {
                        self.ribbon.app_bar.set_bjd_binding(&canon, &city, &dong, &bjd10);
                    } else {
                        self.ribbon.app_bar.clear_bjd_binding();
                    }
                    self.ribbon.app_bar.focus_lot_input = true;
                }
                if jump_now {
                    if let Some(bb) = bbox {
                        let title = KoreaRegionCatalog::compose_address(&self.ribbon.app_bar.selected_sido, &city, &dong, "");
                        self.zoom_to_admin_boundary(&title, bb, polygons);
                        self.close_region_popup();
                    }
                }
            }
            RegionMapAction::PickRi { ri, code, bbox, polygons, jump_now } => {
                let canon = KoreaRegionCatalog::canonical_sido(&self.ribbon.app_bar.selected_sido);
                let city = self.ribbon.app_bar.city_input.clone();
                let emd = self.ribbon.app_bar.selected_emd_name.trim().to_owned();
                let dong_ri = if emd.is_empty() { ri } else { format!("{emd} {ri}") };
                self.ribbon.app_bar.dong_input = dong_ri.clone();
                self.ribbon.app_bar.selected_admin_bbox = bbox;
                self.ribbon.app_bar.selected_admin_polygons = polygons.clone();
                self.ribbon.app_bar.set_bjd_binding(&canon, &city, &dong_ri, &code);
                self.ribbon.app_bar.focus_lot_input = true;
                if jump_now {
                    if let Some(bb) = bbox {
                        let title = KoreaRegionCatalog::compose_address(&self.ribbon.app_bar.selected_sido, &city, &dong_ri, "");
                        self.zoom_to_admin_boundary(&title, bb, polygons);
                        self.close_region_popup();
                    }
                }
            }
        }
    }
}
