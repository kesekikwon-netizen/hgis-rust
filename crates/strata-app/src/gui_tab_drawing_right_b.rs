//! 도면 탭 오른쪽 패널(축척·도면 정보·출력 단추) 뒷부분.

use eframe::egui::{self, RichText, Stroke, Vec2};
use strata_layout::sheet_composer::ScaleBarStyle;

use crate::app_state::{MainTab, StrataAppState};
use crate::gui_theme_fonts::ui_colors;
use crate::tab_drawing::SheetItem;

use super::gui_tab_drawing_right_icons::{
    drawing_section_card, drawing_vector_card, paint_scale_bar_preview,
};

fn add_button(ui: &mut egui::Ui, exact_size: Option<Vec2>, btn: egui::Button<'_>) -> egui::Response {
    match exact_size {
        Some(sz) => ui.add_sized(sz, btn),
        None => ui.add(btn),
    }
}

/// Primary CTA button (`gold_solid` fill + `gold_ink` text; disabled-safe without `.strong()`).
pub(super) fn drawing_primary_gold_button(
    ui: &mut egui::Ui,
    exact_size: Option<Vec2>,
    btn: egui::Button<'_>,
) -> egui::Response {
    let btn = btn.corner_radius(ui_colors::RADIUS_CTRL);
    if !ui.is_enabled() {
        return add_button(ui, exact_size, btn);
    }
    let saved = ui.visuals().widgets.clone();
    let w = &mut ui.visuals_mut().widgets;
    for (v, fill, sw) in [
        (&mut w.inactive, ui_colors::gold_solid(), 1.0),
        (&mut w.hovered, ui_colors::gold_hover(), 1.0),
        (&mut w.active, ui_colors::gold_deep(), 1.5),
    ] {
        v.bg_fill = fill;
        v.weak_bg_fill = fill;
        v.bg_stroke = Stroke::new(sw, ui_colors::gold_bright());
        v.fg_stroke = Stroke::new(1.0, ui_colors::gold_ink());
    }
    let resp = add_button(ui, exact_size, btn);
    ui.visuals_mut().widgets = saved;
    resp
}

impl StrataAppState {
    /// 축척 프리셋·축척자·도면 정보 카드.
    pub(crate) fn paint_drawing_right_items_b(&mut self, ui: &mut egui::Ui) {
        ui.add_space(5.0);
        drawing_section_card(ui, "축척 · 도면 정보", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("1 :").size(11.5).color(ui_colors::ink_muted()));
                let mut entry = self.sheet_scale_entry();
                let response = ui.add(egui::DragValue::new(&mut entry).range(10..=5_000_000).speed(50.0));
                if response.changed() {
                    self.edit_sheet_scale(entry);
                }
                let finished = response.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape));
                if ui.add_sized([44.0, 22.0], egui::Button::new(RichText::new("적용").size(11.0))).clicked() || finished {
                    self.apply_sheet_scale_entry();
                }
            });
            ui.add_space(3.0);

            // Equal chips wrap cleanly within the inspector (`KaDrawingStudio.cpp:1100-1103`).
            let columns = ((ui.available_width() / 44.0) as usize).clamp(1, 5);
            let width = ((ui.available_width() - 3.0 * (columns - 1) as f32) / columns as f32).max(32.0);
            egui::Grid::new("ka_drawing_scale_presets")
                .num_columns(columns)
                .spacing([3.0, 3.0])
                .show(ui, |ui| {
                    for (index, value) in [20, 30, 50, 100, 200, 250, 300, 400, 500, 1000, 2000, 5000, 10000, 25000].into_iter().enumerate() {
                        let chip = egui::Button::new(RichText::new(value.to_string()).size(10.0))
                            .selected(value == self.drawing.sheet.scale_denominator)
                            .corner_radius(ui_colors::RADIUS_MARK);
                        if ui.add_sized([width, 24.0], chip).clicked() {
                            self.pick_sheet_scale(value);
                        }
                        if (index + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });
            ui.add_space(5.0);

            let sb_w = ((ui.available_width() - 8.0) / 3.0).max(48.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for style in ScaleBarStyle::ALL {
                    let sel = self.drawing.sheet.scale_bar_style == style;
                    let resp = drawing_vector_card(
                        ui,
                        Vec2::new(sb_w, 38.0),
                        sel,
                        style.label_ko(),
                        true,
                        |p, r, fg, bg| paint_scale_bar_preview(p, r, style, fg, bg),
                    );
                    if resp.clicked() {
                        self.drawing.sheet.scale_bar_style = style;
                        self.put_item_on_sheet(SheetItem::ScaleBar);
                    }
                }
            });
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("선택 항목 크기").size(11.5).color(ui_colors::ink_muted()));
                ui.add(
                    egui::DragValue::new(&mut self.drawing.decoration_size_percent)
                        .range(25..=200)
                        .speed(1.0)
                        .suffix(" %"),
                )
                .on_hover_text("용지의 축척자·축척·좌표계·방위표를 선택해 크기를 조절합니다. 위치는 끌어서 옮깁니다.");
            });
            ui.add_space(4.0);

            let btn_w = ((ui.available_width() - 8.0) / 3.0).max(48.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, lbl) in ["축척 글자", "좌표계", "좌표 격자"].into_iter().enumerate() {
                    let clicked = ui
                        .add_sized(
                            [btn_w, 24.0],
                            egui::Button::new(RichText::new(lbl).size(10.5))
                                .wrap_mode(egui::TextWrapMode::Truncate)
                                .corner_radius(ui_colors::RADIUS_MARK),
                        )
                        .clicked();
                    if clicked && i < 2 {
                        let item = if i == 0 { SheetItem::ScaleText } else { SheetItem::CrsLabel };
                        self.put_item_on_sheet(item);
                    }
                    if clicked && i == 2 {
                        let next_follow = !self.drawing.sheet.grid_follow_map;
                        if next_follow {
                            self.drawing.sheet.apply_map_coordinate_grid(true, 0.0, 20.0, [0.0, 0.0]);
                            self.home_map.draw_guide_message =
                                Some("도면 격자를 지도 좌표격자와 같게 설정했습니다 (20 m).".to_owned());
                        } else {
                            self.drawing.sheet.grid_follow_map = false;
                        }
                    }
                }
            });
            ui.checkbox(
                &mut self.drawing.sheet.grid_follow_map,
                RichText::new("지도 좌표격자와 같게 (20 m)").size(11.0),
            );
        });
    }

    pub(crate) fn paint_drawing_output_actions(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let room = (ui.available_width() - ui.spacing().item_spacing.x).max(0.0);
            let pdf_size = Vec2::new(room * 0.64, 36.0);
            let pdf_btn = egui::Button::new(RichText::new("PDF 내보내기").size(13.0))
                .min_size(pdf_size);
            if drawing_primary_gold_button(ui, Some(pdf_size), pdf_btn)
                .on_hover_text("지금 용지를 PDF 파일로 저장합니다")
                .clicked()
            {
                self.export_sheet_pdf();
            }
            let prt_size = Vec2::new(room * 0.36, 36.0);
            let prt_btn = egui::Button::new(RichText::new("인쇄").size(12.5))
                .corner_radius(ui_colors::RADIUS_CTRL)
                .min_size(prt_size);
            if ui.add_sized(prt_size, prt_btn).clicked() {
                self.open_studio_tab(MainTab::Print);
            }
        });
    }
}
