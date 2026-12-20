//! Policy-aligned handlers for 「OSM 배경」 and 「Google 위성」 in the More menu
//! (`BasemapPolicy.h:126-148`, `MainWindowOffline.cpp:479-501`, `docs/NETWORK_ACCESS.md` §5, §10).

use eframe::egui::{self, Color32};
use strata_net::tile_fetcher::{osm_tile_url, tile_headers_for_url};

use super::ui_state;
use crate::app_state::{MainTab, StrataAppState};

const GOOGLE_BLOCKED_NOTICE: &str =
    "Google 위성 타일은 이용조건(docs/NETWORK_ACCESS.md §10)과 공식 API 키 미설정으로 추가하지 않았습니다. \
     또한 Google 사진은 국내 정사영상이 아니라서 지적선과 곳에 따라 수 m~15 m 넘게 어긋날 수 있습니다. \
     지적·조사구역 위치 확인과 제출 도면에는 VWorld 위성을 쓰세요.";

/// Handles clicking 「OSM 배경」 without disguising VWorld Base as OSM.
pub(crate) fn select_osm_basemap(app: &mut StrataAppState) {
    app.active_tab = MainTab::Map;
    let sample_url = osm_tile_url(0, 0, 0);
    let has_referer = tile_headers_for_url(&sample_url)
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("Referer"));
    debug_assert!(!has_referer, "OSM requests must never send VWorld Referer");
    app.show_status_message(
        "OSM 배경(tile.openstreetmap.org) 요청 정책이 적용되어 VWorld Referer를 보내지 않습니다. 캔버스 타일 연결은 별도 지시에서 이어집니다.",
    );
}

/// Handles clicking 「Google 위성」: per `docs/NETWORK_ACCESS.md` §10, direct keyless scraping of
/// `mt1.google.com` is restricted under Google Maps Platform Terms of Service. Never scrapes
/// Google tiles and never claims a Google layer was added.
pub(crate) fn select_google_basemap(app: &mut StrataAppState) {
    app.active_tab = MainTab::Map;
    ui_state::set_google_notice(true);
    app.show_status_message(GOOGLE_BLOCKED_NOTICE);
}

pub(crate) fn render_google_notice(ctx: &egui::Context) {
    if !ui_state::google_notice_open() {
        return;
    }
    let mut close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    egui::Modal::new(egui::Id::unique("ka_more_menu_google_position_notice"))
        .backdrop_color(Color32::TRANSPARENT)
        .frame(egui::Frame::window(&ctx.global_style()))
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            ui.heading("위치 주의");
            ui.add_space(4.0);
            ui.label(GOOGLE_BLOCKED_NOTICE);
            ui.add_space(6.0);
            if ui.button("확인").clicked() {
                close = true;
            }
        });
    if close {
        ui_state::set_google_notice(false);
    }
}
