//! Policy-aligned handlers for 「OSM 배경」 and 「Google 위성」 in the More menu
//! (`BasemapPolicy.h:126-148`, `MainWindowOffline.cpp:479-501`, `docs/NETWORK_ACCESS.md` §5, §10).

use std::path::Path;
use std::process::Command;

use eframe::egui;
use strata_net::tile_fetcher::{
    osm_tile_url, tile_headers_for_url, GOOGLE_POSITION_NOTICE,
};

use crate::app_state::{MainTab, StrataAppState};

fn google_notice_id() -> egui::Id {
    egui::Id::new("ka_more_menu_google_position_notice")
}

/// Builds a `curl` command for an OpenStreetMap tile using honest `ka-hgis` User-Agent and
/// strictly NO VWorld `Referer` (`BasemapPolicy.h:126-129`, `docs/NETWORK_ACCESS.md` §5).
#[allow(dead_code)]
pub(crate) fn osm_tile_curl(z: u8, x: u32, y: u32, dest: &Path) -> Command {
    let url = osm_tile_url(z, x, y);
    let mut cmd = Command::new("curl");
    strata_types::process::no_window(&mut cmd);
    cmd.args(["-sS", "-L", "--max-time", "12"]);
    for (k, v) in tile_headers_for_url(&url) {
        cmd.args(["-H", &format!("{k}: {v}")]);
    }
    cmd.arg("-o").arg(dest).arg(url);
    cmd
}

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
/// Google tiles and never disguises VWorld Satellite as Google; displays the verbatim C++
/// positional warning (`BasemapPolicy.h:143-146`).
pub(crate) fn select_google_basemap(app: &mut StrataAppState, ctx: &egui::Context) {
    app.active_tab = MainTab::Map;
    ctx.data_mut(|d| d.insert_temp(google_notice_id(), true));
    app.show_status_message(GOOGLE_POSITION_NOTICE);
}

pub(crate) fn render_google_notice(ctx: &egui::Context) {
    if !ctx.data(|d| d.get_temp::<bool>(google_notice_id()).unwrap_or(false)) {
        return;
    }
    let mut close = false;
    egui::Window::new("위치 주의")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.label(GOOGLE_POSITION_NOTICE);
            ui.add_space(6.0);
            ui.label(
                "이용조건(docs/NETWORK_ACCESS.md §10)에 따라 인증 없는 Google 타일 직접 수집은 하지 않으며 VWorld Referer도 보내지 않습니다.",
            );
            ui.add_space(6.0);
            if ui.button("확인").clicked() {
                close = true;
            }
        });
    if close {
        ctx.data_mut(|d| d.remove::<bool>(google_notice_id()));
    }
}
