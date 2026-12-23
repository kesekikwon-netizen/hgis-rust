//! Map-camera navigation helpers for location search and administrative boundary zoom
//! (`gui_ribbon_search.rs`). All coordinates reproject into `work_crs` via PROJ `Transformer`.

use std::sync::atomic::{AtomicU64, Ordering};

use strata_net::address_search::LocationHit;
use strata_types::crs::WorkCrs;

use crate::app_state::{MainTab, StrataAppState};
use crate::ribbon::PENINSULA_REGION_TILES;
use crate::tabs_home_map::SearchHighlight;

static NEXT_HIGHLIGHT_REV: AtomicU64 = AtomicU64::new(1);

fn next_highlight_rev() -> u64 {
    NEXT_HIGHLIGHT_REV.fetch_add(1, Ordering::Relaxed)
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
    /// Zooms the main map directly to a selected administrative boundary (`is_parcel = false`,
    /// `pad = 1.2`, clamp `0.5..=250.0 m/px`, outline-only highlight) without POI/Nominatim hijack.
    pub(crate) fn zoom_to_admin_boundary(
        &mut self,
        title: &str,
        bbox: [f64; 4],
        polygons_wgs84: Vec<Vec<Vec<[f64; 2]>>>,
    ) {
        let [west, south, east, north] = bbox;
        let (lon, lat) = ((west + east) * 0.5, (south + north) * 0.5);
        let work_epsg = self.work_crs.epsg_code();
        let Ok(xf) = strata_engine::Transformer::new(4326, work_epsg) else {
            self.home_map.draw_guide_message =
                Some(format!("좌표 변환기(EPSG:4326→EPSG:{work_epsg})를 초기화하지 못했습니다."));
            return;
        };
        let (Ok(sw), Ok(ne), Ok(center)) = (
            xf.transform([west, south]),
            xf.transform([east, north]),
            xf.transform([lon, lat]),
        ) else {
            self.home_map.draw_guide_message =
                Some(format!("지역 좌표를 작업 좌표계(EPSG:{work_epsg})로 변환하지 못했습니다."));
            return;
        };
        if !center[0].is_finite() || !center[1].is_finite() {
            return;
        }
        self.home_map.korea_view_pending = false;
        self.home_map.viewport.center_xy = center;
        let span_m = (ne[0] - sw[0]).abs().max((ne[1] - sw[1]).abs()) * 1.2;
        if span_m.is_finite() {
            self.home_map.viewport.meters_per_pixel = (span_m / 900.0).clamp(0.5, 250.0);
        }
        self.home_map.search_highlight = (!polygons_wgs84.is_empty()).then(|| SearchHighlight {
            title: title.to_owned(),
            lon,
            lat,
            ring_wgs84: Vec::new(),
            polygons_wgs84,
            is_parcel: false,
            rev: next_highlight_rev(),
        });
        self.active_tab = MainTab::Map;
        self.home_map.draw_guide_message = Some(format!("지역 이동: {title}"));
    }

    /// `MainWindow::zoomToLocation` (`MainWindow.cpp:2833-2890`) 1:1 + parcel bbox zoom & map highlight.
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
        self.home_map.korea_view_pending = false;
        self.home_map.viewport.center_xy = p;
        let is_parcel_hit = !hit.pnu.is_empty() || !hit.ring_wgs84.is_empty();
        if let Some([west, south, east, north]) = hit.bbox {
            if let (Ok(sw), Ok(ne)) = (xf.transform([west, south]), xf.transform([east, north])) {
                let pad = if is_parcel_hit { 1.8 } else { 1.2 };
                let span_m = (ne[0] - sw[0]).abs().max((ne[1] - sw[1]).abs()) * pad;
                if span_m.is_finite() {
                    let (lo, hi) = if is_parcel_hit { (0.15, 25.0) } else { (0.5, 250.0) };
                    self.home_map.viewport.meters_per_pixel = (span_m / 900.0).clamp(lo, hi);
                }
            }
        } else if is_parcel_hit {
            self.home_map.viewport.meters_per_pixel = 0.65;
        } else {
            self.home_map.viewport.meters_per_pixel = 1.25;
        }
        self.home_map.search_highlight = (is_parcel_hit || hit.bbox.is_none()).then(|| SearchHighlight {
            title: hit.title.clone(),
            lon,
            lat,
            ring_wgs84: hit.ring_wgs84.clone(),
            polygons_wgs84: Vec::new(),
            is_parcel: is_parcel_hit,
            rev: next_highlight_rev(),
        });
        self.active_tab = MainTab::Map;
        self.home_map.draw_guide_message = Some(format!("위치 이동: {}", hit.title));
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
        self.home_map.korea_view_pending = false;
        self.home_map.viewport.center_xy = xy;
        self.active_tab = MainTab::Map;
        self.home_map.draw_guide_message =
            Some(format!("지역·지번 「{}」 위치로 이동했습니다.", self.ribbon.app_bar.query));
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
        if let Some(parcel) = self
            .home_map
            .real_survey
            .cadastral_parcels
            .iter()
            .find(|p| !lot.is_empty() && p.jibun.contains(lot))
        {
            self.home_map.korea_view_pending = false;
            self.home_map.viewport.center_xy = parcel.center;
            self.home_map.viewport.meters_per_pixel = 1.25;
            self.active_tab = MainTab::Map;
            self.home_map.draw_guide_message =
                Some(format!("지역·지번 「{}」 위치로 이동했습니다.", self.ribbon.app_bar.query));
        } else if let Some(tile) = PENINSULA_REGION_TILES.iter().find(|t| t.name == self.ribbon.app_bar.selected_sido) {
            self.apply_region_tile_move(5187, tile.center_5187);
            return;
        } else {
            self.home_map.draw_guide_message =
                Some(format!("지역·지번 「{}」 위치를 찾지 못했습니다.", self.ribbon.app_bar.query));
        }
        self.ribbon.app_bar.region_popup_open = false;
        self.ribbon.app_bar.address_popup_open = false;
    }
}
