//! Print tab actions, target/cpp-ref/src/app/KaPrintDialog.cpp:193-215, 447-460, 592-620.
use crate::app_state::{MainTab, StrataAppState};
use eframe::egui::{self, Color32, Stroke};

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
            .fill(Color32::from_rgb(239, 236, 228))
            .stroke(Stroke::new(1.0, Color32::from_rgb(214, 209, 196)))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(notice).size(12.5).color(Color32::from_rgb(30, 30, 28)));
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
    let busy = app.printing.job.0.is_some() || app.drawing.pdf.0.is_some();
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!busy, egui::Button::new("PDF 내보내기").min_size(egui::vec2(140.0, 36.0))).clicked() {
            app.export_sheet_pdf();
        }
        if !app.printing.single_sheet {
            let tiled_plan = app.printing.tiled_plan(drawing);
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
        let request = app.printing.request(&app.drawing.title_ko, drawing);
        let words = request.as_ref().map(|r| format!("인쇄 · {}장", r.plan.pages.len() + usize::from(r.plan.overview))).unwrap_or_else(|_| "인쇄".to_owned());
        let ready = request.is_ok() && !busy;
        let button = egui::Button::new(egui::RichText::new(words).color(Color32::WHITE)).fill(Color32::from_rgb(181, 87, 58)).min_size(egui::vec2(132.0, 36.0));
        let response = ui.add_enabled(ready, button);
        if let Err(why) = &request {
            response.clone().on_disabled_hover_text(why);
        }
        if response.clicked() {
            if let Err(why) = app.start_device_print_using(Box::new(super::print_device::dispatch)) {
                app.show_status_message(format!("인쇄하지 못했습니다 · {why}"));
            }
        }
        if ui.add_sized([80.0, 36.0], egui::Button::new("닫기")).clicked() {
            app.close_studio_tab(MainTab::Print);
        }
    });
}

#[cfg(test)]
#[path = "dlg_drawing_print_actions_tests.rs"]
mod tests;
