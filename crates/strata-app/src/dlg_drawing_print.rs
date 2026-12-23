//! App print tab. Owner 2026-11-17; target/cpp-ref/src/app/KaPrintDialogPlate.cpp:77-125.
use crate::app_state::StrataAppState;
use eframe::egui;
#[path = "dlg_drawing_print_actions.rs"]
mod dlg_drawing_print_actions;
#[path = "dlg_drawing_print_options.rs"]
mod dlg_drawing_print_options;
#[path = "dlg_drawing_print_preview.rs"]
mod dlg_drawing_print_preview;
#[path = "print_device.rs"]
pub(crate) mod print_device;
#[path = "print_job.rs"]
pub(crate) mod print_job;
#[path = "print_output_scale.rs"]
pub(crate) mod print_output_scale;
#[path = "print_plan.rs"]
pub(crate) mod print_plan;
#[path = "print_settings_ini.rs"]
pub(crate) mod print_settings_ini;
#[path = "print_state.rs"]
pub(crate) mod print_state;
#[cfg(test)]
#[path = "print_skip_tests.rs"]
mod print_skip_tests;

pub(crate) fn render_drawing_print(app: &mut StrataAppState, ui: &mut egui::Ui) {
    app.printing.ensure_catalog();
    app.printing.poll_catalog();
    if matches!(app.printing.catalog, print_state::CatalogState::Loading(_)) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    }
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    ui.spacing_mut().interact_size.y = 30.0;
    egui::Panel::top("print_tab_heading").show(ui, |ui| {
        ui.add_space(8.0);
        ui.heading("도면 인쇄");
        ui.label(&app.drawing.title_ko);
        ui.add_space(8.0);
    });
    egui::Panel::bottom("print_tab_actions").show(ui, |ui| {
        ui.add_space(8.0);
        dlg_drawing_print_actions::render_print_actions(app, ui);
        ui.add_space(8.0);
    });
    if ui.available_width() >= 600.0 {
        let mut plan = None;
        let max_opt_w = (ui.available_width() - 260.0).max(220.0);
        let default_opt_w = (ui.available_width() * 0.32).clamp(240.0, 330.0);
        egui::Panel::left("print_options_panel")
            .resizable(true)
            .default_size(default_opt_w)
            .size_range(220.0..=max_opt_w)
            .show(ui, |ui| {
                let inner_rect = ui.available_rect_before_wrap();
                let _ = ui.allocate_exact_size(inner_rect.size(), egui::Sense::hover());
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(inner_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                child.set_clip_rect(inner_rect.intersect(ui.clip_rect()));
                egui::ScrollArea::vertical().id_salt("print_options").auto_shrink([false, false]).show(&mut child, |ui| {
                    plan = dlg_drawing_print_options::render_print_options_with_plan(app, ui, None);
                });
            });
        egui::CentralPanel::default().show(ui, |ui| {
            let height = ui.available_height();
            dlg_drawing_print_preview::render_print_preview_with_plan(app, ui, height, plan.as_ref());
        });
    } else {
        egui::CentralPanel::default().show(ui, |ui| {
            let drawing = [app.drawing.sheet.width_mm, app.drawing.sheet.height_mm];
            let drawing_scale = f64::from(app.drawing.sheet.scale_denominator);
            let plan = app.printing.synced_plan(drawing, drawing_scale).ok();
            egui::ScrollArea::vertical().id_salt("print_compact").auto_shrink([false, false]).show(ui, |ui| {
                dlg_drawing_print_preview::render_print_preview_with_plan(app, ui, 220.0, plan.as_ref());
                ui.add_space(12.0);
                dlg_drawing_print_options::render_print_options_with_plan(app, ui, plan);
            });
        });
    }
}
