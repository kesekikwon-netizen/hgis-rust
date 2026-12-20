//! Print tab actions, target/cpp-ref/src/app/KaPrintDialog.cpp:193-215, 447-460, 521-526, 592-620, 659.

use eframe::egui::{self, Stroke};

use crate::app_state::user_error::FieldError;
use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::{primary_cta_button, secondary_modal_button};
use crate::gui_theme_fonts::ui_colors;

pub(crate) fn render_print_actions(app: &mut StrataAppState, ui: &mut egui::Ui) {
    if let Some(words) = app.printing.job.words() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(words);
            if ui.button("멈추기").clicked() {
                app.printing.job.cancel();
            }
        });
    }
    if let Some(notice) = app.printing.saved_tiles_notice.clone() {
        let mut dismiss = false;
        egui::Frame::NONE
            .fill(ui_colors::ok_bg())
            .stroke(Stroke::new(1.0, ui_colors::ok()))
            .corner_radius(ui_colors::RADIUS_CTRL)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(notice).size(12.5).color(ui_colors::ink()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("확인").clicked() {
                            dismiss = true;
                        }
                    });
                });
            });
        if dismiss {
            app.printing.saved_tiles_notice = None;
        }
        ui.add_space(6.0);
    }
    let drawing = [app.drawing.sheet.width_mm, app.drawing.sheet.height_mm];
    let drawing_scale = f64::from(app.drawing.sheet.scale_denominator);
    let busy = app.printing.job.0.is_some() || app.drawing.pdf.0.is_some();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!busy, egui::Button::new("PDF 내보내기").min_size(egui::vec2(140.0, 36.0))).clicked() {
            app.export_sheet_pdf();
        }
        if !app.printing.single_sheet {
            let tiled_plan = app.printing.filtered_tiled_plan(drawing, drawing_scale);
            let can_save = tiled_plan.is_ok() && !busy;
            let tip = match &tiled_plan {
                Ok(_) => "프린터가 없는 PC나 출력소에서 찍을 수 있게 한 장이 한 쪽인 PDF로 저장합니다.",
                Err(why) => why.as_str(),
            };
            let save_resp = ui
                .add_enabled(can_save, egui::Button::new("나눈 장을 PDF로 저장…").min_size(egui::vec2(170.0, 36.0)))
                .on_hover_text(tip)
                .on_disabled_hover_text(tip);
            if save_resp.clicked() {
                app.export_tiled_sheet_pdf();
            }
        }
        let request = app.printing.request_with_scale(&app.drawing.title_ko, drawing, drawing_scale);
        let words = match &request {
            Ok(req) => super::print_state::PrintTabState::button_text_for_plan(app.printing.single_sheet, &req.plan),
            Err(_) => "인쇄".to_owned(),
        };
        let ready = request.is_ok() && !busy;
        let button = primary_cta_button(egui::RichText::new(words))
            .min_size(egui::vec2(132.0, 36.0));
        let response = ui.add_enabled(ready, button);
        if let Err(why) = &request {
            response.clone().on_disabled_hover_text(why);
        }
        if response.clicked() {
            if let Err(why) = app.start_device_print_using(Box::new(super::print_device::dispatch)) {
                app.warn_field(FieldError::warn("인쇄", "인쇄하지 못했습니다", &why, ""));
                app.show_status_message(format!("인쇄하지 못했습니다 · {why}"));
            }
        }
        if ui.add_sized([80.0, 36.0], secondary_modal_button(egui::RichText::new("닫기"))).clicked() {
            app.close_studio_tab(MainTab::Print);
        }
    });
}

#[cfg(test)]
#[path = "dlg_drawing_print_actions_tests.rs"]
mod tests;
