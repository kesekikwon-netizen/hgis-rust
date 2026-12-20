//! `dialogs_download_print` 에서 옮긴 「HeritageBrowser」 대화상자.
//!
//! 분할 전에는 `render_download_and_print_dialogs` 의 match arm 이었다.
//! Initial setup only. Running downloads use the existing bottom gauge, as authorized
//! by HER-CODEX-UI1 (`target/cpp-ref/src/app/MainWindow.cpp:3135-3148`).

use eframe::egui::{self, Pos2, Stroke};

use crate::app_state::StrataAppState;
use crate::dialogs_download_print::render_ka_download_header;
use crate::dialogs_modal::{render_strata_modal_header, ActiveModalDialog};
use crate::gui_theme_fonts::ui_colors;

#[path = "dlg_heritage_browser_footer.rs"]
pub(crate) mod dlg_heritage_browser_footer;

use dlg_heritage_browser_footer::render_heritage_footer;

pub(crate) fn render_heritage_browser(
    app: &mut StrataAppState,
    ctx: &egui::Context,
    open: &mut bool,
) {
    if app.heritage.is_busy() {
        *open = false;
        app.modals.active = None;
        return;
    }
    // KaHeritageBrowser.cpp:203-295, KaHeritageSetupDialogs.cpp:81-200, HeritagePledge.cpp:41-73
    // 창 크기를 정할 때 이미 DPI를 반영한 논리 픽셀을 쓴다. 여기서 다시 나누면
    // 150% 화면에서 대화상자가 2/3 크기로 줄어 글자가 넘친다.
    let full = ctx.content_rect();
    let (vis_w, vis_h) = (full.width(), full.height());
    let modal_w = 940.0_f32.min(vis_w - 32.0);
    let modal_h = 620.0_f32.min(vis_h - 32.0);
    let modal_pos = Pos2::new(
        ((vis_w - modal_w) * 0.5).max(16.0),
        ((vis_h - modal_h) * 0.5).max(16.0),
    );
    egui::Window::new("ka_modal_heritage_browser")
        .title_bar(false)
        .resizable(false)
        .fixed_pos(modal_pos)
        .fixed_size([modal_w, modal_h])
        .frame(ui_colors::active_window_frame(&ctx.global_style()))
        .show(ctx, |ui| {
            ui.set_min_width(modal_w - 24.0);
            ui.set_max_width(modal_w - 24.0);
            render_strata_modal_header(ui, "주변유적 받기", open);
            render_ka_download_header(
                ui,
                "주변유적 다운로드",
                "국가유산 공간정보 인트라넷 · 선택한 시·군의 자료를 순서대로 받습니다.",
                modal_w - 48.0,
            );

            // 1) 계정 설정 상태 안내 (KaHeritageAccountDialog)
            if !app.accounts.heritage_configured {
                egui::Frame::NONE
                    .fill(ui_colors::danger_bg())
                    .stroke(Stroke::new(1.0, ui_colors::danger()))
                    .corner_radius(ui_colors::RADIUS_CTRL)
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(
                                ui_colors::danger(),
                                egui::RichText::new(
                                    "▲ 국가유산 인트라넷 아이디·비밀번호가 설정되지 않았습니다. [설정]을 눌러 계정을 입력해 주세요.",
                                )
                                .size(12.0)
                                .strong(),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("설정").clicked() {
                                    app.modals.active = Some(ActiveModalDialog::AccountSettings);
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }

            // 2) 시·군 및 검색 범위 선택 ( 반경 1 / 3 / 5 / 10 km 또는 현재 지도 화면 기준 )
            egui::Frame::NONE
                .fill(ui_colors::alt_row())
                .stroke(Stroke::new(1.0, ui_colors::border_strong()))
                .corner_radius(ui_colors::RADIUS_CTRL)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("시·도").size(12.0).strong());
                        egui::ComboBox::from_id_salt("ka_hb_sido")
                            .selected_text(&app.modals.heritage_sido)
                            .width(110.0)
                            .show_ui(ui, |ui| {
                                for s in strata_net::address_search::KoreaRegionCatalog::all_sido() {
                                    ui.selectable_value(
                                        &mut app.modals.heritage_sido,
                                        s.name.to_owned(),
                                        s.name,
                                    );
                                }
                            });
                        ui.label(egui::RichText::new("시·군·구").size(12.0).strong());
                        egui::ComboBox::from_id_salt("ka_hb_city")
                            .selected_text(&app.modals.heritage_city)
                            .width(96.0)
                            .show_ui(ui, |ui| {
                                for c in strata_net::address_search::KoreaRegionCatalog::cities_of(
                                    &app.modals.heritage_sido,
                                ) {
                                    ui.selectable_value(
                                        &mut app.modals.heritage_city,
                                        c.clone(),
                                        &c,
                                    );
                                }
                            });
                        ui.separator();
                        ui.checkbox(
                            &mut app.modals.heritage_reuse_recent,
                            egui::RichText::new("최근 받은 자료 다시 쓰기").size(11.5),
                        );
                    });

                });

            // Owner-approved bottom gauge replaces the C++ progress card
            // (`target/cpp-ref/src/app/MainWindow.cpp:3135-3148`, HER-API1).
            ui.label("받기를 누르면 국가유산 인트라넷의 「원본자료 사용 서약서」에 자동으로 동의하고, 동의 시각과 서약서 원문을 조사폴더 주변유적/receipts 에 남깁니다. 받은 자료는 동국문화재연구원 소유입니다.");

            // F1: C++ 창에는 유적 결과 표가 없다(받은 자료는 지도에 올라간다) — 견본 유적 표를 없앴다.

            render_heritage_footer(app, ui);
        });
}

#[cfg(test)]
#[path = "dlg_heritage_browser_tests.rs"]
mod tests;
