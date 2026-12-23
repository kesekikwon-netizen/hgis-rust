//! `render_cpp_right_inspector` 의 본문(오른쪽 검사기 카드 전체).
//!
//! `right_inspector.rs` 가 300줄을 넘어 한 메서드의 본문을 옮겼다.
//! 실행 순서는 호출부가 보장한다(진입 메서드가 이 함수만 부른다).
use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::right_inspector::InspectorCardTab;
use eframe::egui::{self, Pos2, Stroke, Vec2};

#[path = "ri_layer_props.rs"]
mod ri_layer_props;
#[path = "ri_layer_props_label.rs"]
mod ri_layer_props_label;
#[path = "ri_layer_props_actions.rs"]
mod ri_layer_props_actions;

impl StrataAppState {
    pub(crate) fn render_ri_body(&mut self, ui: &mut egui::Ui) {
        ui.set_width(ui.available_width());
        let is_attr = self.right_inspector.active_card != InspectorCardTab::LayerStyleCard;
        let panel_rect = ui.max_rect();
        // Paint uniform Ash-Gold backdrop behind both tabs (`속성` and `스타일`), including compact popups.
        let bg = panel_rect.intersect(ui.clip_rect());
        ui.painter().rect_filled(bg, 0.0, ui_colors::chrome());
        ui.add_space(2.0);
        // KaInspectorPanel.cpp:152-173 — 제목은 카드의 것, 없으면 선택한 레이어 이름, 모두 비면 「선택한 유구」.
        self.drop_card_if_gone();
        let card_view = self.card_view_now();
        let selected_layer = self.selected_layer_entry_cloned();
        let title: String = match card_view.as_ref() {
            Some(v) => v.title.to_owned(),
            None => selected_layer
                .as_ref()
                .map_or_else(|| "선택한 유구".to_owned(), |e| e.label_ko.clone()),
        };
        let selected = usize::from(self.home_map.selected_shape.is_some());
        ui.horizontal(|ui| {
            let max_title_w = (ui.available_width() - 32.0 - if selected > 0 { 52.0 } else { 0.0 }).max(48.0);
            ui.add_sized(
                [max_title_w, 20.0],
                egui::Label::new(egui::RichText::new(&title).size(13.5).strong().color(ui_colors::ink()))
                    .truncate(),
            );
            if selected > 0 {
                ui.label(
                    egui::RichText::new(format!("{selected}개 선택"))
                        .size(11.5)
                        .color(ui_colors::ink_muted()),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b = egui::Button::new("›")
                    .corner_radius(ui_colors::RADIUS_MARK)
                    .min_size(Vec2::new(22.0, 22.0));
                if ui.add(b).on_hover_text("오른쪽 패널 접기 (F10)").clicked() {
                    self.right_inspector.right_panel_collapsed = true;
                }
            });
        });
        ui.add_space(4.0);

        ui.columns(2, |cols| {
            for (ci, (lbl, active, target)) in [
                ("속성", is_attr, InspectorCardTab::FeatureAttributeCard),
                ("스타일", !is_attr, InspectorCardTab::LayerStyleCard),
            ]
            .into_iter()
            .enumerate()
            {
                let (tr, resp) = cols[ci].allocate_exact_size(
                    Vec2::new(cols[ci].available_width(), 24.0),
                    egui::Sense::click(),
                );
                let tp = cols[ci].painter_at(tr);
                let text_col = if active {
                    ui_colors::gold_bright()
                } else if resp.hovered() {
                    ui_colors::ink()
                } else {
                    ui_colors::ink_muted()
                };
                tp.text(
                    tr.center(),
                    egui::Align2::CENTER_CENTER,
                    lbl,
                    egui::FontId::proportional(12.5),
                    text_col,
                );
                let line_col = if active {
                    ui_colors::gold_solid()
                } else {
                    ui_colors::border()
                };
                let line_w = if active { 2.0 } else { 1.0 };
                tp.line_segment(
                    [
                        Pos2::new(tr.left(), tr.bottom()),
                        Pos2::new(tr.right(), tr.bottom()),
                    ],
                    Stroke::new(line_w, line_col),
                );
                if resp.clicked() {
                    self.right_inspector.active_card = target;
                }
            }
        });
        ui.add_space(4.0);

        self.render_ri_body_cards(ui, is_attr, card_view);

        // Right-clicking anywhere inside the inspector opens the full context menu for the selected layer.
        if let Some(entry) = selected_layer {
            if !self.modal_window_open()
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.rect_contains_pointer(panel_rect)
                && ui.input(|i| i.pointer.secondary_clicked())
            {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    self.layer_context_menu_open = true;
                    self.layer_context_menu_pos = [pos.x, pos.y];
                    self.layer_context_menu_key = Some(entry.layer_key);
                    self.home_map.layer_menu_group = None;
                }
            }
        }
    }
}
