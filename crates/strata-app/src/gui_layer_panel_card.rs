//! 레이어 카드의 「표시 설정」 접이식 부분(`KaLayerInformationPanel.cpp`, `LayerLabelControls.cpp`).
//! 하단 파일함은 `gui_layer_panel_files.rs` 로 분리했다.

use eframe::egui::{self, RichText};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::layer_menu_label::field_title;

#[path = "gui_layer_panel_label_state.rs"]
mod label_state;

const DISPLAY_OPEN_ID: &str = "ka_layer_display_settings_open";

pub(crate) fn is_display_settings_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::unique(DISPLAY_OPEN_ID))).unwrap_or(false)
}

pub(crate) fn set_display_settings_open(ctx: &egui::Context, open: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(DISPLAY_OPEN_ID), open));
}

impl StrataAppState {
    /// `KaLayerInformationPanel.cpp:42-190` — 「표시 설정」 접이식 머리글과 내용.
    pub(crate) fn paint_layer_display_settings(&mut self, ui: &mut egui::Ui) {
        ui.add_space(2.0);
        let open = is_display_settings_open(ui.ctx());
        let header = if open { "▼ 표시 설정" } else { "▶ 표시 설정" };
        let header_color = ui.visuals().text_color();
        let toggle = ui.add(
            egui::Label::new(RichText::new(header).size(11.5).color(header_color))
                .sense(egui::Sense::click()),
        );
        if toggle.clicked() {
            set_display_settings_open(ui.ctx(), !open);
        }
        if !is_display_settings_open(ui.ctx()) {
            return;
        }
        let scroll_h = (ui.available_height() - 4.0).clamp(40.0, 170.0);
        egui::ScrollArea::vertical()
            .id_salt("ka_layer_display_settings_scroll")
            .max_height(scroll_h)
            .show(ui, |ui| {
                ui.add_space(2.0);
                self.paint_layer_label_controls(ui, "left", true);
            });
    }

    /// Reusable label/display controls rendered inside both the left `표시 설정` drawer (`host = "left"`)
    /// and the right inspector layer properties panel (`host = "ri"`), with host-isolated egui IDs.
    pub(crate) fn paint_layer_label_controls(&mut self, ui: &mut egui::Ui, host: &str, show_title: bool) {
        let card = self.layer_label_card_state();
        let weak_color = ui_colors::ink_muted();
        let border_color = ui_colors::border_strong();
        if show_title {
            ui.add(egui::Label::new(RichText::new(&card.title).size(11.0).strong()).wrap());
        }
        let mut on = card.toggle_checked;
        let cb = egui::Checkbox::new(&mut on, RichText::new(&card.toggle_label).size(11.0));
        if ui.add_enabled(card.toggle_enabled, cb).changed() {
            if let Some(key) = card.key.as_deref() {
                if card.is_sheet_numbers {
                    self.toggle_sheet_numbers(&card.name);
                    self.is_dirty = true;
                } else {
                    self.layer_label_set_visible(key, &card.name, on);
                }
            }
        }
        if !card.reason.is_empty() {
            ui.add(egui::Label::new(RichText::new(&card.reason).size(10.5).color(weak_color)).wrap());
        }
        let Some(key) = card.key.as_deref() else { return };
        ui.push_id((host, key), |ui| {
            if card.field_editable {
                self.paint_label_field_row(ui, key, &card, host);
            }
            if card.area_editable {
                let mut area = card.show_area;
                let cb = egui::Checkbox::new(&mut area, RichText::new("면적(㎡) 함께 표시").size(11.0));
                if ui.add_enabled(card.layer_visible, cb).changed() {
                    self.layer_label_area(key);
                }
            }
            if card.styled {
                self.paint_label_style_rows(ui, key, &card, border_color, host);
            }
        });
    }

    fn paint_label_field_row(
        &mut self,
        ui: &mut egui::Ui,
        key: &str,
        card: &label_state::LabelCardState,
        host: &str,
    ) {
        let placeholder = if card.needs_field { "표시할 내용 선택…" } else { "현재 설정 유지" };
        let shown = if card.active_field.is_empty() {
            placeholder.to_owned()
        } else {
            field_title(&card.active_field)
        };
        let field_salt = if host == "left" {
            egui::IdSalt::new("ka_layer_label_field")
        } else {
            egui::IdSalt::new(("ka_layer_label_field", host))
        };
        let mut picked = None;
        ui.add_enabled_ui(card.layer_visible, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("내용").size(11.0));
                egui::ComboBox::from_id_salt(field_salt)
                    .width((ui.available_width() - 40.0).clamp(110.0, 180.0))
                    .selected_text(RichText::new(shown).size(11.0))
                    .show_ui(ui, |ui| {
                        let _ = ui.selectable_label(card.active_field.is_empty(), placeholder);
                        for f in &card.fields {
                            if ui.selectable_label(*f == card.active_field, field_title(f)).clicked() {
                                picked = Some(f.clone());
                            }
                        }
                    });
            });
        });
        if let Some(field) = picked {
            self.layer_label_field(key, &field);
        }
    }
}

#[cfg(test)]
#[path = "gui_layer_panel_card_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "gui_layer_panel_card_tests_b.rs"]
mod tests_b;
