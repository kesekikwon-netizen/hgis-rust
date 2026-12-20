//! `dialogs_modal` 에서 옮긴 대화상자 묶음: DemDownload.
//!
//! 분할 전에는 `render_active_modal_dialogs` 의 match arm 이었다.

use crate::app_state::StrataAppState;
use eframe::egui;

pub(crate) fn render_dem_download(app: &mut StrataAppState, ctx: &egui::Context, open: &mut bool) {
    // C++ `MainWindowDownloads.cpp:123-197` `startDemDownload` — 조사 폴더
    // `DEM/원본` 에 Copernicus 30m 타일을 실제로 받는다. 타일 규칙·상한·404
    // 건너뛰기는 `DemDownloadService.cpp:85-305` 를 `strata-net::dem_copernicus`
    // 가 그대로 옮겼다.
    crate::dem_download_ui::render_dem_download(app, ctx, open);
}
