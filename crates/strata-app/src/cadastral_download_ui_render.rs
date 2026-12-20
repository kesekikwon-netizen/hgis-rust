//! 지적 내려받기 창 그리기 (`ActiveModalDialog::CadastralDownload`).
//!
//! C++ `MainWindowCadastral.cpp:122-174` 1:1.
//! `cadastral_download_ui.rs` 가 300줄 규칙에 맞춰 나눈 파일이다. 옮긴 항목은 그대로다.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};
use strata_net::vworld_client::VworldClient;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::{primary_cta_button, render_strata_modal_header, secondary_modal_button};
use crate::gui_theme_fonts::ui_colors;

use super::cadastral_download_ui_state::{cadastral_state, poll, start_download};

/// `ActiveModalDialog::CadastralDownload` 창 (C++ `MainWindowCadastral.cpp:122-174`)
pub fn render_cadastral_download(app: &mut StrataAppState, ctx: &egui::Context, open: &mut bool) {
    poll(app, ctx);
    let mut start = false;
    let mut cancel = false;
    let mut close = false;
    let key_present = !strata_secrets::vworld::VworldSettings::load_api_key()
        .trim()
        .is_empty();
    let mut state = match cadastral_state().lock() {
        Ok(state) => state,
        Err(_) => return,
    };
    egui::Window::new("ka_modal_cadastral")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .default_width(540.0)
        .frame(ui_colors::active_window_frame(&ctx.global_style()))
        .show(ctx, |ui| {
            // C++ `MainWindowCadastral.cpp:122-123` 창 제목·부제
            render_strata_modal_header(ui, "지적도 다운로드 - Strata", open);
            ui.label(
                egui::RichText::new(VworldClient::CADASTRAL_DIALOG_TITLE)
                    .size(16.0)
                    .strong()
                    .color(ui_colors::ink()),
            );
            ui.label(
                egui::RichText::new(VworldClient::CADASTRAL_DIALOG_SUBTITLE)
                    .size(12.5)
                    .color(ui_colors::ink_muted()),
            );
            ui.add_space(10.0);
            egui::Frame::NONE
                .fill(ui_colors::alt_row())
                .stroke(Stroke::new(1.0, ui_colors::border_strong()))
                .corner_radius(ui_colors::RADIUS_CARD)
                .inner_margin(egui::Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.set_min_width(508.0);
                    ui.label(
                        egui::RichText::new("자료 준비 및 다운로드")
                            .size(14.5)
                            .strong()
                            .color(ui_colors::ink()),
                    );
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(&state.status).size(13.5).color(ui_colors::ink()));
                    // C++ `BasemapOps.cpp:1015` — 키가 없으면 같은 안내를 그대로 보인다.
                    if !key_present {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(VworldClient::NO_KEY_MESSAGE)
                                .size(12.5)
                                .color(ui_colors::warn()),
                        );
                    }
                    ui.add_space(8.0);
                    let (bar_r, _) =
                        ui.allocate_exact_size(Vec2::new(492.0, 26.0), egui::Sense::hover());
                    let p = ui.painter_at(bar_r);
                    p.rect_filled(bar_r, ui_colors::RADIUS_MARK, ui_colors::surface());
                    p.rect_stroke(
                        bar_r,
                        ui_colors::RADIUS_MARK,
                        Stroke::new(1.0, ui_colors::border_strong()),
                        egui::StrokeKind::Middle,
                    );
                    let fraction = state.progress.clamp(0.0, 1.0);
                    let fill_w = (bar_r.width() - 2.0) * fraction;
                    if fraction > 0.0 {
                        p.rect_filled(
                            Rect::from_min_size(
                                bar_r.min + Vec2::new(1.0, 1.0),
                                Vec2::new(fill_w, 24.0),
                            ),
                            3.0,
                            ui_colors::gold_solid(),
                        );
                    }
                    let pct = (fraction * 100.0).round() as u32;
                    let pct_text = format!("{pct}%");
                    let font = egui::FontId::proportional(13.0);
                    let split_x = if fraction > 0.0 {
                        (bar_r.left() + 1.0 + fill_w).clamp(bar_r.left(), bar_r.right())
                    } else {
                        bar_r.left()
                    };
                    if split_x > bar_r.left() {
                        let left_clip = p
                            .clip_rect()
                            .intersect(Rect::from_min_max(bar_r.min, Pos2::new(split_x, bar_r.bottom())));
                        p.with_clip_rect(left_clip).text(
                            bar_r.center(),
                            egui::Align2::CENTER_CENTER,
                            &pct_text,
                            font.clone(),
                            ui_colors::gold_ink(),
                        );
                    }
                    if split_x < bar_r.right() {
                        let right_clip = p
                            .clip_rect()
                            .intersect(Rect::from_min_max(Pos2::new(split_x, bar_r.top()), bar_r.max));
                        p.with_clip_rect(right_clip).text(
                            bar_r.center(),
                            egui::Align2::CENTER_CENTER,
                            &pct_text,
                            font,
                            ui_colors::ink(),
                        );
                    }
                    if !state.downloaded.is_empty() {
                        ui.add_space(6.0);
                        for path in state.downloaded.iter().take(4) {
                            ui.label(
                                egui::RichText::new(format!("· {path}"))
                                    .size(11.5)
                                    .color(ui_colors::ink_muted()),
                            );
                        }
                    }
                });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let start_btn = primary_cta_button(egui::RichText::new("지적도 받기").size(13.5))
                    .min_size(Vec2::new(124.0, 34.0));
                if ui
                    .add_enabled(!state.running, start_btn)
                    .on_hover_text("조사구역 주변 5km 시·군·구 지적도 ZIP 을 조사 폴더 지적도/원본 에 받습니다.")
                    .clicked()
                {
                    start = true;
                }
                if ui
                    .add_enabled(state.running, secondary_modal_button(egui::RichText::new("취소")))
                    .clicked()
                {
                    cancel = true;
                }
                if ui
                    .add(secondary_modal_button(egui::RichText::new("계정 설정")))
                    .clicked()
                {
                    app.modals.active = Some(crate::dialogs_modal::ActiveModalDialog::AccountSettings);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            secondary_modal_button(egui::RichText::new("닫기").size(13.5))
                                .min_size(Vec2::new(62.0, 34.0)),
                        )
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
        });
    if start {
        start_download(app, &mut state);
    }
    if cancel {
        state.cancel.store(true, Ordering::Relaxed);
        state.status = "지적도 받기를 취소하는 중입니다.".to_owned();
    }
    if close {
        state.cancel.store(true, Ordering::Relaxed);
        *open = false;
    }
}
