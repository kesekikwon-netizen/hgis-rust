//! `dialogs_modal` 에서 옮긴 대화상자 묶음: ReferenceStatus.
//!
//! Backed by real filesystem metadata and loaded layer state (`KaReferenceStatusDialog.cpp:31-112`,
//! `ReferenceInventory.cpp:140-189`).

use crate::app_state::StrataAppState;
use crate::dialogs_modal::render_strata_modal_header;
use crate::dialogs_modal::ActiveModalDialog;
use crate::modal_reference_data::{collect_reference_status_rows, ReferenceAvailability};
use eframe::egui::{self, Color32, Pos2, Stroke};

pub(crate) fn render_reference_status(app: &mut StrataAppState, ctx: &egui::Context, open: &mut bool) {
    // KaReferenceStatusDialog.cpp:31-112 & ReferenceInventory.cpp:140-189 — "자료 준비 상태"
    let full = ctx.screen_rect();
    let (vis_w, vis_h) = (full.width(), full.height());
    let modal_w = 880.0_f32.min(vis_w - 40.0);
    let modal_h = 460.0_f32.min(vis_h - 40.0);
    let modal_pos = Pos2::new(
        ((vis_w - modal_w) * 0.5).max(16.0),
        ((vis_h - modal_h) * 0.5).max(16.0),
    );
    egui::Window::new("ka_modal_reference_status")
        .title_bar(false)
        .resizable(false)
        .fixed_pos(modal_pos)
        .fixed_size([modal_w, modal_h])
        .show(ctx, |ui| {
            ui.set_min_width(modal_w - 24.0);
            ui.set_max_width(modal_w - 24.0);
            render_strata_modal_header(ui, "자료 준비 상태", open);

            let rows = collect_reference_status_rows(app);
            let offline_cnt = rows.iter().filter(|r| r.is_offline()).count();
            let online_cnt = rows.iter().filter(|r| r.is_online()).count();
            let missing_cnt = rows.len().saturating_sub(offline_cnt + online_cnt);
            // ReferenceInventory::summary(items) — "현장 사용 가능 N개 · 인터넷 필요 M개 · 파일 없음 K개"
            let summary_txt = format!(
                "현장 사용 가능 {offline_cnt}개 · 인터넷 필요 {online_cnt}개 · 파일 없음 {missing_cnt}개"
            );
            ui.label(
                egui::RichText::new(&summary_txt)
                    .size(15.0)
                    .strong()
                    .color(Color32::from_rgb(0x16, 0x16, 0x16)),
            );
            // KaReferenceStatusDialog.cpp:39-42 — what + how 문구
            ui.label(
                egui::RichText::new(
                    "조사에 올린 참조 자료가 현장에서 인터넷 없이 열리는지 확인하는 표입니다. 이 창은 자료를 새로 받거나 지우지 않습니다.\n인터넷이 필요한 배경은 레이어를 오른쪽 클릭해 「오프라인 저장」으로 직접 받아 두세요.",
                )
                .size(11.5)
                .color(Color32::from_rgb(0x47, 0x55, 0x69)),
            );
            ui.add_space(8.0);

            // KaReferenceStatusDialog.cpp:56-60 — 표 헤더
            egui::Frame::NONE
                .fill(Color32::from_rgb(232, 229, 220))
                .stroke(Stroke::new(1.0, Color32::from_rgb(194, 192, 182)))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    egui::Grid::new("ka_ref_status_hdr")
                        .num_columns(7)
                        .min_col_width(48.0)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.set_min_width(modal_w - 44.0);
                            for (col_lbl, w) in [
                                ("자료", 176.0),
                                ("종류", 68.0),
                                ("범위", 96.0),
                                ("받은 날짜", 104.0),
                                ("크기", 60.0),
                                ("현장(오프라인)", 150.0),
                                ("받기 / 설정", 86.0),
                            ] {
                                ui.add_sized(
                                    [w, 18.0],
                                    egui::Label::new(
                                        egui::RichText::new(col_lbl).size(11.5).strong(),
                                    ),
                                );
                            }
                            ui.end_row();
                        });
                });

            let mut next_modal: Option<ActiveModalDialog> = None;
            egui::ScrollArea::vertical()
                .max_height(245.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (idx, row) in rows.into_iter().enumerate() {
                        let bg = if idx % 2 == 0 {
                            Color32::from_rgb(252, 251, 247)
                        } else {
                            Color32::WHITE
                        };
                        egui::Frame::NONE
                            .fill(bg)
                            .stroke(Stroke::new(0.5, Color32::from_rgb(220, 218, 210)))
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                egui::Grid::new(("ka_ref_status_row", idx))
                                    .num_columns(7)
                                    .spacing([8.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.add_sized(
                                            [176.0, 22.0],
                                            egui::Label::new(
                                                egui::RichText::new(row.name).size(11.5).strong(),
                                            )
                                            .truncate(),
                                        );
                                        ui.add_sized(
                                            [68.0, 22.0],
                                            egui::Label::new(
                                                egui::RichText::new(row.kind).size(11.5),
                                            ),
                                        );
                                        ui.add_sized(
                                            [96.0, 22.0],
                                            egui::Label::new(
                                                egui::RichText::new(row.extent_text).size(11.0),
                                            ),
                                        );
                                        ui.add_sized(
                                            [104.0, 22.0],
                                            egui::Label::new(
                                                egui::RichText::new(row.received_text)
                                                    .monospace()
                                                    .size(11.0),
                                            ),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.add_sized(
                                                    [60.0, 22.0],
                                                    egui::Label::new(
                                                        egui::RichText::new(row.size_text)
                                                            .monospace()
                                                            .size(11.5),
                                                    ),
                                                );
                                            },
                                        );
                                        let (status_prefix, status_col) = match row.availability {
                                            ReferenceAvailability::Offline => {
                                                ("● ", Color32::from_rgb(21, 128, 61))
                                            }
                                            ReferenceAvailability::Online
                                            | ReferenceAvailability::Missing => {
                                                ("▲ ", Color32::from_rgb(0x7A, 0x5A, 0x00))
                                            }
                                        };
                                        ui.add_sized(
                                            [150.0, 22.0],
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "{status_prefix}{}",
                                                    row.offline_text
                                                ))
                                                .size(11.0)
                                                .strong()
                                                .color(status_col),
                                            )
                                            .truncate(),
                                        );
                                        ui.horizontal(|ui| {
                                            if ui.small_button("받기").clicked() {
                                                next_modal = Some(row.download_modal);
                                            }
                                            if ui.small_button("설정").clicked() {
                                                next_modal = Some(row.config_modal);
                                            }
                                        });
                                        ui.end_row();
                                    });
                            });
                    }
                });

            if let Some(target_modal) = next_modal {
                app.modals.active = Some(target_modal);
            }

            ui.add_space(6.0);
            ui.separator();
            // KaReferenceStatusDialog.cpp:80-88 — 하단 [다시 확인] / [닫기] 버튼
            ui.horizontal(|ui| {
                if ui.button("다시 확인").clicked() {
                    app.home_map.draw_guide_message =
                        Some(format!("자료 준비 상태 다시 확인 완료: {summary_txt}"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("닫기").clicked() {
                        app.modals.active = None;
                    }
                });
            });
        });
}

#[cfg(test)]
#[path = "modal_reference_tests.rs"]
mod tests;
