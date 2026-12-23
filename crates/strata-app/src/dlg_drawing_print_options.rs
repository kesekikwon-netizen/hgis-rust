//! Responsive form, target/cpp-ref/src/app/KaPrintDialog.cpp:122-188,255-309,464-520
//! and KaPrintDialogPlate.cpp:84-150.

use eframe::egui;
use strata_layout::sheet_composer::SheetPaperSize;

use super::print_output_scale::{
    decimal_1, output_choices, paper_scale_text, percent_int, print_warning, PrintOutputTarget,
};
use super::print_plan::PrintPlan;
use super::print_state::{paper_for, CatalogState};
use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

#[cfg(test)]
pub(crate) fn render_print_options(app: &mut StrataAppState, ui: &mut egui::Ui) {
    render_print_options_with_plan(app, ui, None);
}

pub(crate) fn render_print_options_with_plan(
    app: &mut StrataAppState,
    ui: &mut egui::Ui,
    cached_plan: Option<PrintPlan>,
) -> Option<PrintPlan> {
    let mut drawing = [app.drawing.sheet.width_mm, app.drawing.sheet.height_mm];
    let drawing_scale = f64::from(app.drawing.sheet.scale_denominator);
    let mut sheet_resized = false;
    let before = (
        app.printing.selected.clone(),
        app.printing.single_sheet,
        app.printing.output_target,
        app.printing.paper,
        app.printing.overlap_mm.to_bits(),
        app.printing.marks,
        app.printing.overview,
    );

    ui.strong("프린터");
    let text = app.printing.selected.as_deref().unwrap_or("(설치된 프린터 없음)");
    egui::ComboBox::from_id_salt("print_device_choice")
        .width(ui.available_width())
        .truncate()
        .selected_text(text)
        .show_ui(ui, |ui| {
            if let CatalogState::Ready(printers) = &app.printing.catalog {
                for printer in printers {
                    ui.selectable_value(&mut app.printing.selected, Some(printer.name.clone()), &printer.name);
                }
            }
        });
    match &app.printing.catalog {
        CatalogState::Loading(_) => {
            ui.spinner();
        }
        CatalogState::Failed(why) => {
            ui.label(why);
        }
        CatalogState::Unrequested | CatalogState::Ready(_) => {}
    }
    if !matches!(app.printing.catalog, CatalogState::Loading(_)) && ui.small_button("새로고침").clicked() {
        app.printing.catalog = CatalogState::Unrequested;
        app.printing.ensure_catalog();
    }
    if app.printing.selected_printer().is_some_and(|p| p.file_output) {
        ui.label("파일");
        ui.horizontal(|ui| {
            let edit_w = (ui.available_width() - 68.0).max(80.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.printing.output_path)
                    .desired_width(edit_w)
                    .hint_text("도면.pdf"),
            );
            if ui.button("찾기…").clicked() {
                let mut dlg = rfd::FileDialog::new()
                    .set_title("도면 PDF 저장")
                    .set_file_name("도면.pdf")
                    .add_filter("PDF", &["pdf"]);
                if let Some(dir) = app.survey_path.as_ref().and_then(|p| p.parent()) {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(picked) = dlg.save_file() {
                    app.printing.output_path = picked.to_string_lossy().into_owned();
                }
            }
        });
    }

    ui.add_space(14.0);
    ui.strong("방법");
    let r_tiled = ui.radio_value(&mut app.printing.single_sheet, false, "여러 장으로 나눠 크게 인쇄 (붙여서 큰 도면)");
    let r_single = ui.radio_value(&mut app.printing.single_sheet, true, "한 장에 인쇄 (용지에 맞게 자동 맞춤)");
    if r_tiled.clicked() || r_tiled.changed() || r_single.clicked() || r_single.changed() {
        app.printing.single_sheet_user_chosen = true;
    }

    if !app.printing.single_sheet {
        ui.add_space(10.0);
        ui.strong("붙였을 때 크기");
        let choices = output_choices(drawing, drawing_scale);
        if !choices.iter().any(|(t, _)| *t == app.printing.output_target) {
            app.printing.output_target = PrintOutputTarget::Drawing;
        }
        let selected_label = choices
            .iter()
            .find(|(t, _)| *t == app.printing.output_target)
            .map(|(_, l)| l.as_str())
            .unwrap_or("도면 크기 그대로");
        egui::ComboBox::from_id_salt("print_output_target")
            .width(ui.available_width())
            .truncate()
            .selected_text(selected_label)
            .show_ui(ui, |ui| {
                for (target, label) in &choices {
                    ui.selectable_value(&mut app.printing.output_target, *target, label);
                }
            });
    }

    ui.add_space(14.0);
    ui.strong("용지");
    ui.horizontal_wrapped(|ui| {
        for paper in [SheetPaperSize::A4, SheetPaperSize::A3] {
            let supported = app.printing.selected_printer().is_none_or(|p| paper_for(p, paper).is_some());
            let button = egui::Button::new(paper.label_ko())
                .selected(app.printing.paper == paper)
                .min_size(egui::vec2(72.0, 32.0));
            if ui.add_enabled(supported, button).clicked() {
                app.printing.paper = paper;
                if app.printing.single_sheet {
                    // Auto-refit the working drawing sheet to the chosen ISO paper while preserving orientation.
                    let (pw, ph) = paper.portrait_dimensions_mm();
                    let (w, h) = if app.drawing.sheet.width_mm > app.drawing.sheet.height_mm {
                        (ph, pw)
                    } else {
                        (pw, ph)
                    };
                    app.drawing.sheet.reset_paper_mm(w, h);
                    app.drawing.last_findings = strata_check_export::checklist_engine::ChecklistEngine::evaluate_sheet(
                        &app.drawing.sheet,
                        strata_types::crs::SubmitCrs::Epsg5179,
                        true,
                    );
                    app.sheet_paper_changed();
                    app.drawing.mark_user_composed();
                    drawing = [app.drawing.sheet.width_mm, app.drawing.sheet.height_mm];
                    app.printing.single_sheet_default_drawing_mm = Some(drawing);
                    sheet_resized = true;
                }
            }
        }
    });
    if !app.printing.single_sheet {
        ui.horizontal(|ui| {
            ui.label("겹침");
            ui.add(egui::DragValue::new(&mut app.printing.overlap_mm).range(0.0..=30.0).speed(1.0).suffix(" mm"));
        });
    }

    ui.add_space(14.0);
    ui.strong("해상도");
    ui.horizontal_wrapped(|ui| {
        let dpi_w = ui.available_width().min(180.0);
        for (dpi, label) in [(300, "300 DPI (보통)"), (600, "600 DPI (가는 선이 많은 실측도)")] {
            if ui.add_sized([dpi_w, 32.0], egui::Button::new(label).selected(app.printing.dpi == dpi)).clicked() {
                app.printing.dpi = dpi;
            }
        }
    });
    if !app.printing.single_sheet {
        ui.checkbox(&mut app.printing.marks, "자르는 점선·장 번호·5 cm 확인선 넣기");
        ui.checkbox(&mut app.printing.overview, "맨 앞에 붙이는 순서 안내 한 장 넣기");
    }

    ui.add_space(14.0);
    ui.separator();
    ui.label(format!("도면 · {} × {} mm", drawing[0], drawing[1]));
    ui.label(format!("축척 · 1:{}", app.drawing.sheet.scale_denominator));
    let after = (
        app.printing.selected.clone(),
        app.printing.single_sheet,
        app.printing.output_target,
        app.printing.paper,
        app.printing.overlap_mm.to_bits(),
        app.printing.marks,
        app.printing.overview,
    );
    let plan = match cached_plan {
        Some(p) if before == after && !sheet_resized => Some(p),
        _ => app.printing.synced_plan(drawing, drawing_scale).ok(),
    };
    if let Some(plan) = &plan {
        let scale_text = paper_scale_text(app.printing.single_sheet, app.printing.output_target, drawing_scale, plan);
        if app.printing.single_sheet {
            let sheet_name = app.printing.paper.label_ko();
            let mut line = if (plan.ratio - 1.0).abs() < 1e-6 {
                format!("{sheet_name} 한 장에 실제 크기(100%)로 찍습니다")
            } else if plan.ratio > 1.0 {
                format!("{sheet_name} 한 장에 {}%로 키워 맞춰 찍습니다", percent_int(plan.ratio))
            } else {
                format!("{sheet_name} 한 장에 {}%로 줄여 맞춰 찍습니다", percent_int(plan.ratio))
            };
            if !scale_text.is_empty() {
                line.push_str(&format!(" · 종이 위 축척 {scale_text}"));
            }
            ui.label(line);
        } else {
            let orient = if plan.landscape { "가로" } else { "세로" };
            let out_w = drawing[0] * plan.ratio;
            let out_h = drawing[1] * plan.ratio;
            let mut summary = format!(
                "{} 용지 {}장 · {orient}로 놓고 가로 {}장 × 세로 {}장 · 붙이면 {} × {} cm",
                app.printing.paper.label_ko(),
                plan.pages.len(),
                plan.cols,
                plan.rows,
                decimal_1(out_w / 10.0),
                decimal_1(out_h / 10.0),
            );
            if (plan.ratio - 1.0).abs() < 0.005 {
                summary.push_str(" · 도면 크기 그대로");
            } else {
                summary.push_str(&format!(" · 도면의 {}%", percent_int(plan.ratio)));
            }
            if !scale_text.is_empty() {
                summary.push_str(&format!("\n종이 위 축척 {scale_text}"));
            }
            if !app.printing.skipped.is_empty() {
                let kept = plan.pages.len().saturating_sub(app.printing.skipped.len());
                summary.push_str(&format!(
                    "\n이번에는 {kept}장만 찍습니다 (미리보기에서 뺀 장 {}장)",
                    app.printing.skipped.len()
                ));
                if app.printing.overview {
                    summary.push_str(" · 안내 장은 다시 찍지 않습니다");
                }
            }
            ui.label(summary);
        }
        if let Some(warn) = print_warning(app.printing.single_sheet, app.printing.output_target, drawing_scale, plan) {
            ui.add_space(6.0);
            egui::Frame::NONE
                .fill(ui_colors::warn_bg())
                .stroke(egui::Stroke::new(1.0, ui_colors::warn()))
                .corner_radius(ui_colors::RADIUS_MARK)
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(warn).size(12.0).color(ui_colors::warn()));
                });
        }
    }
    plan
}
