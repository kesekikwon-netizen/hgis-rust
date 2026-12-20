//! 「주변유적 받기」 상세 로그와 하단 단추 — 상세 보기·설정·받기·취소.
//!
//! `dlg_heritage_browser.rs` 가 300줄 규칙에 맞춰 나눈 파일이다.
//! 원래 창 안의 상세 로그·하단 단추 줄을 **그대로** 옮겼고, 순서·문구·동작은
//! 하나도 바꾸지 않았다. 견본 결과 표의 「검색 결과 N건」 글은 F1 에서 표와 함께 없앴다.

use eframe::egui::{self, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::dialogs_modal::{primary_cta_button, secondary_modal_button, ActiveModalDialog};
use crate::gui_theme_fonts::ui_colors;

/// 상세 로그(켜져 있을 때)와 하단 단추 줄.
pub(crate) fn render_heritage_footer(app: &mut StrataAppState, ui: &mut egui::Ui) {
    if app.modals.heritage_show_details {
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(ui_colors::alt_row())
            .stroke(Stroke::new(1.0, ui_colors::border()))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                for line in &app.modals.heritage_request_log {
                    ui.label(
                        egui::RichText::new(line)
                            .monospace()
                            .size(10.5)
                            .color(ui_colors::ink_muted()),
                    );
                }
            });
    }

    ui.add_space(6.0);
    ui.separator();
    // 6) 하단 버튼 행: [상세 보기] [설정] ··· [받기] [취소]
    ui.horizontal(|ui| {
        let detail_btn = if app.modals.heritage_show_details {
            egui::Button::new(
                egui::RichText::new("상세 보기")
                    .color(ui_colors::gold_bright())
                    .strong(),
            )
            .fill(ui_colors::gold_wash())
            .stroke(Stroke::new(1.0, ui_colors::gold_bright()))
            .corner_radius(ui_colors::RADIUS_CTRL)
            .min_size(Vec2::new(84.0, 32.0))
        } else {
            secondary_modal_button(egui::RichText::new("상세 보기"))
                .min_size(Vec2::new(84.0, 32.0))
        };
        if ui.add(detail_btn).clicked() {
            app.modals.heritage_show_details = !app.modals.heritage_show_details;
        }
        if ui.button("설정").clicked() {
            app.modals.active = Some(ActiveModalDialog::AccountSettings);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let cancel_btn = secondary_modal_button(egui::RichText::new("취소"))
                .min_size(Vec2::new(68.0, 32.0));
            if ui.add(cancel_btn).clicked() {
                app.modals.active = None;
            }
            let fetch_btn = primary_cta_button(egui::RichText::new("받기").size(13.5))
                .min_size(Vec2::new(96.0, 32.0));
            // The run needs an account and a survey to write the receipt into
            // (`KaHeritageBrowser.cpp:596-600` checks the account before it starts).
            let (enabled, why) = fetch_state(app);
            let response = ui.add_enabled(enabled, fetch_btn);
            if enabled {
                if response.clicked() {
                    crate::heritage_run_start::start_heritage_fetch(app);
                }
            } else if let Some(why) = why {
                response.on_disabled_hover_text(why);
            }
        });
    });
}

/// Whether the 「받기」 button may be pressed, and the words to show when it may not.
///
/// The C++ checks the account before it starts a run (`KaHeritageBrowser.cpp:596-600`) and
/// refuses to begin without a survey to write the receipt into (`MainWindow.cpp:3082-3099`).
#[must_use]
pub(crate) fn fetch_state(app: &StrataAppState) -> (bool, Option<&'static str>) {
    if app.heritage.is_busy() {
        return (false, None);
    }
    if !app.accounts.heritage_configured {
        return (
            false,
            Some("「설정」에서 국가유산 인트라넷 아이디·비밀번호를 먼저 넣어 주세요."),
        );
    }
    if app.survey_path.is_none() {
        return (
            false,
            Some("조사를 먼저 열거나 저장해 주세요. 받은 자료는 그 조사에 넣습니다."),
        );
    }
    if app.modals.heritage_sido.is_empty() || app.modals.heritage_city.is_empty() {
        return (false, Some("시·도와 시·군·구를 골라 주세요."));
    }
    (true, None)
}

#[cfg(test)]
#[path = "dlg_heritage_browser_footer_tests.rs"]
mod tests;
