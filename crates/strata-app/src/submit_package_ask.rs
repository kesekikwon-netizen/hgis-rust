//! The three questions in front of the folder dialog (`KaSubmitFlow.cpp:84-122`).

use eframe::egui::{self, Stroke, Vec2};
use strata_engine::SubmitEncoding;

use super::SubmitPhase;
use crate::app_state::StrataAppState;
use crate::dialogs_modal::{primary_cta_button, secondary_modal_button};
use crate::gui_theme_fonts::ui_colors;

fn primary_btn(label: &str) -> egui::Button<'static> {
    primary_cta_button(egui::RichText::new(label).size(12.0)).min_size(Vec2::new(88.0, 28.0))
}

fn secondary_btn(label: &str) -> egui::Button<'static> {
    secondary_modal_button(egui::RichText::new(label).size(12.0)).min_size(Vec2::new(68.0, 28.0))
}

pub(crate) fn paint_submit_phase(app: &mut StrataAppState, ui: &mut egui::Ui) {
    let Some(phase) = app.submit_phase.clone() else {
        if let Some(banner) = app.modals.submit_result_banner.clone() {
            let (bg, border, text) = match &banner {
                Ok(msg) => (ui_colors::ok_bg(), ui_colors::ok(), msg.as_str()),
                Err(err) => (ui_colors::danger_bg(), ui_colors::danger(), err.as_str()),
            };
            ui.add_space(4.0);
            egui::Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(ui_colors::RADIUS_CTRL)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(secondary_btn("확인")).clicked() {
                            app.modals.submit_result_banner = None;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text).size(12.0).color(ui_colors::ink()),
                                )
                                .wrap(),
                            );
                        });
                    });
                });
            ui.add_space(4.0);
        }
        return;
    };
    let (bg, border) = match &phase {
        SubmitPhase::Errors { .. } => (ui_colors::danger_bg(), ui_colors::danger()),
        SubmitPhase::Unsaved { .. } => (ui_colors::warn_bg(), ui_colors::warn()),
        SubmitPhase::Encoding { .. } => (ui_colors::alt_row(), ui_colors::border_strong()),
    };
    ui.add_space(4.0);
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(ui_colors::RADIUS_CTRL)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| match phase {
            SubmitPhase::Errors { errors, .. } => {
                ui.label(
                    egui::RichText::new(format!(
                        "검수 오류 {errors}건이 남아 있습니다.\n그래도 EPSG:5179 제출 꾸러미를 만들까요? 꾸러미 안내 파일(README)에 적힙니다."
                    ))
                    .size(12.0)
                    .color(ui_colors::ink()),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add(primary_btn("그래도 만들기")).clicked() {
                        app.accept_submit_errors();
                    }
                    if ui.add(secondary_btn("취소")).clicked() {
                        app.cancel_submit_package();
                    }
                });
            }
            SubmitPhase::Unsaved { .. } => {
                ui.label(
                    egui::RichText::new(
                        "저장하지 않은 편집이 있습니다.\n제출 꾸러미는 지금 화면의 도형으로 만들어져 조사 파일(마지막 저장본)과 다를 수 있습니다.",
                    )
                    .size(12.0)
                    .color(ui_colors::ink()),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add(primary_btn("저장하고 만들기")).clicked() {
                        app.answer_submit_unsaved(true);
                    }
                    if ui.add(secondary_btn("저장하지 않고 만들기")).clicked() {
                        app.answer_submit_unsaved(false);
                    }
                    if ui.add(secondary_btn("취소")).clicked() {
                        app.cancel_submit_package();
                    }
                });
            }
            SubmitPhase::Encoding { .. } => {
                ui.label(
                    egui::RichText::new("SHP 글자 인코딩 (모르면 UTF-8)")
                        .size(12.0)
                        .color(ui_colors::ink()),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add(primary_btn("UTF-8")).clicked() {
                        if let Err(err) = app.choose_submit_encoding(SubmitEncoding::Utf8) {
                            if !err.is_empty() && app.modals.submit_result_banner.is_none() {
                                app.modals.submit_result_banner = Some(Err(err));
                            }
                        }
                    }
                    if ui.add(secondary_btn("EUC-KR")).clicked() {
                        if let Err(err) = app.choose_submit_encoding(SubmitEncoding::EucKr) {
                            if !err.is_empty() && app.modals.submit_result_banner.is_none() {
                                app.modals.submit_result_banner = Some(Err(err));
                            }
                        }
                    }
                    if ui.add(secondary_btn("취소")).clicked() {
                        app.cancel_submit_package();
                    }
                });
            }
        });
    ui.add_space(4.0);
}
