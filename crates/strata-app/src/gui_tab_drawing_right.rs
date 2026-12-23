//! 도면 탭 오른쪽 패널(도면 항목·범례 설정·방위표) 앞부분.

use eframe::egui::{self, RichText, Stroke, Vec2};
use strata_layout::sheet_composer::NorthArrowStyle;
use strata_layout::sheet_legend_flow::{LEGEND_FONT_MAX_PT, LEGEND_FONT_MIN_PT};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::tab_drawing::SheetItem;

pub(super) use super::gui_tab_drawing_right_b::drawing_primary_gold_button;
use super::gui_tab_drawing_right_icons::{
    drawing_section_card, drawing_vector_card, paint_legend_icon, paint_north_arrow_preview,
    paint_title_block_icon,
};

impl StrataAppState {
    /// 오른쪽 「도면 항목」 패널 껍데기 (내부 폭 고정 + 플로팅 스크롤바로 2↔4열 진동 방지).
    pub(crate) fn paint_drawing_right_panel(&mut self, ui: &mut egui::Ui) {
        self.drawing.panel_legend_drag_active = false;
        egui::Panel::right("ka_drawing_right_panel")
            .resizable(!self.modal_window_open())
            .default_size(286.0)
            .size_range(200.0_f32.min(ui.available_width())..=560.0_f32.min(ui.available_width()))
            .show(ui, |ui| {
                let inner_rect = ui.available_rect_before_wrap();
                let _ = ui.allocate_exact_size(inner_rect.size(), egui::Sense::hover());
                let footer_h = 48.0_f32.min(inner_rect.height());
                let scroll_rect = egui::Rect::from_min_max(
                    inner_rect.min,
                    egui::Pos2::new(inner_rect.right(), (inner_rect.bottom() - footer_h).max(inner_rect.top())),
                );
                let footer_rect = egui::Rect::from_min_max(
                    egui::Pos2::new(inner_rect.left(), scroll_rect.bottom()),
                    inner_rect.max,
                );
                let mut scroll_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(scroll_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                scroll_ui.set_clip_rect(scroll_rect.intersect(ui.clip_rect()));
                scroll_ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                scroll_ui.style_mut().spacing.scroll = egui::style::ScrollStyle::floating();
                scroll_ui.spacing_mut().interact_size.y = 24.0;
                scroll_ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut scroll_ui, |ui| {
                    ui.add_space(4.0);
                    self.paint_drawing_right_items(ui);
                    self.paint_drawing_right_items_b(ui);
                    ui.add_space(6.0);
                });
                let mut footer_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(footer_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                footer_ui.set_clip_rect(footer_rect.intersect(ui.clip_rect()));
                footer_ui.spacing_mut().interact_size.y = 24.0;
                self.paint_drawing_output_actions(&mut footer_ui);
            });
    }

    /// 도면 항목 카드, 범례 설정 카드, 방위표 카드.
    fn paint_drawing_right_items(&mut self, ui: &mut egui::Ui) {
        drawing_section_card(ui, "도면 항목", |ui| {
            let col_w = ((ui.available_width() - 6.0) * 0.5).max(60.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // beginPlaceLegend (KaDrawingStudio.cpp:1606-1616): puts it on, never takes it off.
                if drawing_vector_card(
                    ui,
                    Vec2::new(col_w, 34.0),
                    self.drawing.sheet.legend_visible,
                    "범례",
                    false,
                    paint_legend_icon,
                )
                .clicked()
                {
                    self.put_item_on_sheet(SheetItem::Legend);
                }
                // placeTitleBlock (KaDrawingStudioSheets.cpp:35-69): puts it on; Delete takes it off.
                if drawing_vector_card(
                    ui,
                    Vec2::new(col_w, 34.0),
                    self.drawing.sheet.title_block_visible,
                    "표제란",
                    false,
                    paint_title_block_icon,
                )
                .clicked()
                {
                    self.put_item_on_sheet(SheetItem::TitleBlock);
                }
            });
        });

        ui.add_space(5.0);
        self.paint_drawing_legend_card(ui);
        ui.add_space(5.0);

        drawing_section_card(ui, "방위 (도북)", |ui| {
            let columns = if ui.available_width() < 268.0 { 2 } else { 4 };
            let width = ((ui.available_width() - 4.0 * (columns - 1) as f32) / columns as f32).max(46.0);
            egui::Grid::new("drawing_north_styles")
                .num_columns(columns)
                .spacing([4.0, 4.0])
                .show(ui, |ui| {
                    for (i, style) in NorthArrowStyle::ALL.into_iter().enumerate() {
                        let sel = self.drawing.sheet.north_arrow_style == style;
                        let resp = drawing_vector_card(
                            ui,
                            Vec2::new(width, 40.0),
                            sel,
                            style.label_ko(),
                            true,
                            |p, r, fg, bg| paint_north_arrow_preview(p, r, style, fg, bg),
                        );
                        if resp.clicked() {
                            self.drawing.sheet.north_arrow_style = style;
                            self.put_item_on_sheet(SheetItem::NorthArrow);
                        }
                        if (i + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("크기").size(11.5).color(ui_colors::ink_muted()));
                ui.add(
                    egui::DragValue::new(&mut self.drawing.sheet.north_arrow_size_mm)
                        .range(3.0..=80.0)
                        .speed(1.0)
                        .fixed_decimals(0)
                        .suffix(" mm"),
                );
            });
        });
    }

    /// Locks auto-sized legend geometry into explicit `legend_size_mm` without shifting its
    /// screen position, keeping legend box size and `Text` font size strictly independent.
    /// Returns the applied horizontal rebase delta when transitioning from `None -> Some`.
    fn lock_legend_manual_size(&mut self, prev_wh: [f32; 2]) -> Option<([f32; 2], f32)> {
        if self.drawing.legend_size_mm.is_some() {
            return None;
        }
        let locked = [prev_wh[0].clamp(16.0, 100_000.0), prev_wh[1].clamp(12.0, 100_000.0)];
        let map = self.drawing.sheet.map_frame;
        let prev_auto_x = (map.right() - f64::from(locked[0]) - 3.0).max(map.x_mm + 2.0);
        let delta_x = (prev_auto_x - self.drawing.sheet.legend_rect.x_mm) as f32;
        let cur = self.drawing.item_offsets_mm.get(&SheetItem::Legend).copied().unwrap_or([0.0, 0.0]);
        self.drawing.item_offsets_mm.insert(SheetItem::Legend, [cur[0] + delta_x, cur[1]]);
        self.drawing.legend_size_mm = Some(locked);
        Some((locked, delta_x))
    }

    fn paint_drawing_legend_card(&mut self, ui: &mut egui::Ui) {
        drawing_section_card(ui, "범례 설정", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(RichText::new("범례 제목").size(11.5).color(ui_colors::ink_muted()));
            ui.add(
                egui::TextEdit::singleline(&mut self.drawing.sheet.legend_title)
                    .desired_width(f32::INFINITY),
            );

            let default_wh = [
                self.drawing.sheet.legend_rect.width_mm as f32,
                self.drawing.sheet.legend_rect.height_mm as f32,
            ];
            let prev_wh = self.drawing.legend_size_mm.or(self.drawing.last_legend_size_mm).unwrap_or(default_wh);

            // Text typography control (completely independent of legend window dimensions).
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new("Text").size(11.5).strong().color(ui_colors::ink()));
                let mut pt = self.drawing.sheet.legend_font_pt;
                if ui
                    .add(
                        egui::DragValue::new(&mut pt)
                            .range(LEGEND_FONT_MIN_PT..=LEGEND_FONT_MAX_PT)
                            .speed(0.2)
                            .suffix(" pt"),
                    )
                    .changed()
                {
                    if let Some((locked, dx)) = self.lock_legend_manual_size(prev_wh) {
                        self.pin_unpinned_legend_undo(locked, dx);
                    }
                    self.drawing.sheet.legend_font_pt = pt;
                    self.drawing.sheet.legend_heritage_font_pt = pt;
                    self.drawing.mark_user_composed();
                }
                ui.checkbox(&mut self.drawing.sheet.legend_bold, "B");
                ui.checkbox(&mut self.drawing.sheet.legend_italic, "I");
            });

            // Legend box dimensions (no upper cap; completely independent of Text size).
            let mut wh = self.drawing.legend_size_mm.unwrap_or(prev_wh);
            let (mut changed, mut finished) = (false, false);
            ui.label(RichText::new("범례 창 (mm)").size(11.0).color(ui_colors::ink_muted()));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                for (i, (lbl, min_mm)) in [("폭", 16.0_f32), ("높이", 12.0_f32)].into_iter().enumerate() {
                    if i > 0 {
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new(lbl).size(11.0).color(ui_colors::ink_muted()));
                    let r = ui.add(
                        egui::DragValue::new(&mut wh[i])
                            .range(min_mm..=100_000.0)
                            .speed(0.5)
                            .fixed_decimals(0)
                            .update_while_editing(false)
                            .suffix(" mm"),
                    );
                    changed |= r.changed();
                    finished |= r.drag_stopped() || r.lost_focus();
                    self.drawing.panel_legend_drag_active |= r.dragged();
                }
            });
            if changed && wh[0].is_finite() && wh[1].is_finite() {
                let new_wh = [wh[0].clamp(16.0, 100_000.0), wh[1].clamp(12.0, 100_000.0)];
                self.begin_sheet_item_drag(SheetItem::Legend);
                let _ = self.lock_legend_manual_size(prev_wh);
                self.drawing.legend_size_mm = Some(new_wh);
                self.drawing.mark_user_composed();
            }
            if finished {
                self.finish_sheet_item_drag();
            }

            let hidden_cnt = self.drawing.hidden_legend_rows.len();
            if hidden_cnt > 0 {
                let restore = egui::Button::new(
                    RichText::new(format!("숨긴 항목 복원 ({hidden_cnt})"))
                        .size(11.0)
                        .color(ui_colors::gold_bright()),
                )
                .fill(ui_colors::gold_wash())
                .stroke(Stroke::new(1.0, ui_colors::gold_solid()))
                .corner_radius(ui_colors::RADIUS_MARK)
                .min_size(Vec2::new(ui.available_width(), 22.0));
                if ui.add(restore).clicked() {
                    self.drawing.hidden_legend_rows.clear();
                    self.drawing.mark_user_composed();
                    self.show_status_message("숨긴 범례 항목을 모두 복원했습니다.");
                }
            }
            let visible_rows = self.drawing.last_legend_all_rows.clone();
            if !visible_rows.is_empty() {
                egui::CollapsingHeader::new(
                    RichText::new(format!("범례 항목 삭제 ({})", visible_rows.len()))
                        .size(11.0)
                        .color(ui_colors::ink_muted()),
                )
                .id_salt("ka_drawing_legend_row_mgr")
                .default_open(false)
                .show(ui, |ui| {
                    let mut to_hide = None;
                    for (idx, (row_id, lbl)) in visible_rows.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let del_btn = egui::Button::new(RichText::new("×").size(11.0).color(ui_colors::danger()))
                                .fill(ui_colors::danger_bg())
                                .min_size(Vec2::new(20.0, 20.0));
                            if ui.push_id(idx, |ui| ui.add(del_btn).on_hover_text("이 줄을 범례에서 숨깁니다").clicked()).inner {
                                to_hide = Some(row_id.clone());
                            }
                            ui.add(egui::Label::new(RichText::new(lbl).size(11.0)).truncate());
                        });
                    }
                    if let Some(id) = to_hide {
                        self.hide_legend_row(id);
                    }
                });
            }

            ui.checkbox(
                &mut self.drawing.sheet.show_site_names_under_5000,
                RichText::new("1:5,000 이하에서 유적 이름으로 표시").size(11.0),
            )
            .on_hover_text("켜면 1:5,000과 더 크게 본 축척에서 주변유적 번호 대신 유적 이름을 쓰고, 범례에는 유적 종류만 남깁니다");
        });
    }
}
