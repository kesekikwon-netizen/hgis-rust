//! 레이어 카드의 「표시 설정」 접이식 부분(`KaLayerInformationPanel.cpp`, `LayerLabelControls.cpp`)과 하단 파일함 카드.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::layer_menu_label::field_title;

use super::gui_layer_panel_consts::{
    FILE_BTN_DESK_TIP, FILE_BTN_DOCS_TIP, FILE_BTN_DOWN_TIP, FILE_BTN_PC_TIP, FILE_BTN_PICK_TIP,
    FILE_BTN_UP_TIP, FILE_LIST_TIP, UX_FILE_DRAWER_HEIGHT,
};

#[path = "gui_layer_panel_label_state.rs"]
mod label_state;

const DISPLAY_OPEN_ID: &str = "ka_layer_display_settings_open";

pub(crate) fn is_display_settings_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::new(DISPLAY_OPEN_ID))).unwrap_or(false)
}

pub(crate) fn set_display_settings_open(ctx: &egui::Context, open: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(DISPLAY_OPEN_ID), open));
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
        let card = self.layer_label_card_state();
        let scroll_h = (ui.available_height() - 4.0).clamp(40.0, 170.0);
        let weak_color = ui.visuals().weak_text_color();
        let border_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
        egui::ScrollArea::vertical()
            .id_salt("ka_layer_display_settings_scroll")
            .max_height(scroll_h)
            .show(ui, |ui| {
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(&card.title).size(11.0).strong()).wrap());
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
                    ui.add(
                        egui::Label::new(RichText::new(&card.reason).size(10.5).color(weak_color))
                            .wrap(),
                    );
                }
                let Some(key) = card.key.as_deref() else { return };
                ui.push_id(key, |ui| {
                    if card.field_editable {
                        self.paint_label_field_row(ui, key, &card);
                    }
                    if card.area_editable {
                        let mut area = card.show_area;
                        let cb = egui::Checkbox::new(
                            &mut area,
                            RichText::new("면적(㎡) 함께 표시").size(11.0),
                        );
                        if ui.add_enabled(card.layer_visible, cb).changed() {
                            self.layer_label_area(key);
                        }
                    }
                    if card.styled {
                        self.paint_label_style_rows(ui, key, &card, border_color);
                    }
                });
            });
    }

    fn paint_label_field_row(
        &mut self,
        ui: &mut egui::Ui,
        key: &str,
        card: &label_state::LabelCardState,
    ) {
        let placeholder = if card.needs_field { "표시할 내용 선택…" } else { "현재 설정 유지" };
        let shown = if card.active_field.is_empty() {
            placeholder.to_owned()
        } else {
            field_title(&card.active_field)
        };
        let mut picked = None;
        ui.add_enabled_ui(card.layer_visible, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("내용").size(11.0));
                egui::ComboBox::from_id_salt("ka_layer_label_field")
                    .width(160.0)
                    .selected_text(RichText::new(shown).size(11.0))
                    .show_ui(ui, |ui| {
                        let _ = ui.selectable_label(card.active_field.is_empty(), placeholder);
                        for f in &card.fields {
                            if ui.selectable_label(*f == card.active_field, field_title(f)).clicked()
                            {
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

    /// KaFileBrowserPanel.cpp:92-136 - 하단 파일함 카드(폴더 단추·목록 칸).
    pub(crate) fn paint_file_drawer(&mut self, ui: &mut egui::Ui, panel_w: f32) {
        // 2. 왼쪽 하단 파일함 카드 (w=351, h=168)
        let file_card_h = UX_FILE_DRAWER_HEIGHT.min(ui.available_height().max(140.0));
        let (file_card_rect, _) = ui.allocate_exact_size(
            Vec2::new(panel_w, file_card_h),
            egui::Sense::hover(),
        );
        let mut f_ui = ui.new_child(egui::UiBuilder::new().max_rect(file_card_rect));
        f_ui.vertical(|ui| {
            ui.label(egui::RichText::new("파일함").size(13.0).strong());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                // KaFileBrowserPanel.cpp:92-111 — 여섯 폴더 단추의 안내말과 갈 곳(눌렀을 때만 찾는다).
                // 「내 PC」는 C++ 이 드라이브 목록을 보이지만 파일함이 아직 드라이브 목록을 못 그려 홈 폴더로 간다.
                for (t, tip) in [("내 PC", FILE_BTN_PC_TIP), ("바탕화면", FILE_BTN_DESK_TIP), ("문서", FILE_BTN_DOCS_TIP)] {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(t).size(11.5))
                                .frame(false),
                        )
                        .on_hover_text(tip)
                        .clicked()
                    {
                        let target = match t {
                            "내 PC" => Some(crate::user_settings::home_path()),
                            "바탕화면" => Some(crate::user_settings::resolved_desktop_path()),
                            _ => crate::user_settings::documents_path(),
                        };
                        if let Some(dir) = target {
                            self.home_map.real_survey.file_browser_dir = dir;
                            self.home_map.real_survey.refresh_file_browser();
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for (t, tip) in [("내려받기", FILE_BTN_DOWN_TIP), ("폴더 직접 찾기", FILE_BTN_PICK_TIP)] {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(t).size(11.5))
                                .frame(false),
                        )
                        .on_hover_text(tip)
                        .clicked()
                    {
                        let target = if t == "내려받기" {
                            Some(crate::user_settings::downloads_path())
                        } else {
                            // :280-287 pickFolder — 지금 폴더에서 「조사 데이터 폴더 선택」.
                            rfd::FileDialog::new()
                                .set_title("조사 데이터 폴더 선택")
                                .set_directory(&self.home_map.real_survey.file_browser_dir)
                                .pick_folder()
                        };
                        if let Some(dir) = target {
                            self.home_map.real_survey.file_browser_dir = dir;
                            self.home_map.real_survey.refresh_file_browser();
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let up_b = egui::Button::new(egui::RichText::new("상위").size(11.5))
                        .fill(Color32::from_rgb(229, 224, 212))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(185, 182, 172)))
                        .corner_radius(5.0)
                        .min_size(Vec2::new(42.0, 22.0));
                    if ui.add(up_b).on_hover_text(FILE_BTN_UP_TIP).clicked() {
                        if let Some(parent) = self
                            .home_map
                            .real_survey
                            .file_browser_dir
                            .parent()
                            .map(PathBuf::from)
                        {
                            self.home_map.real_survey.file_browser_dir = parent;
                            self.home_map.real_survey.refresh_file_browser();
                        }
                    }
                });
            });
            let box_w = ui.available_width();
            let box_h = (file_card_rect.bottom() - ui.cursor().top() - 2.0).max(86.0);
            let (box_r, box_resp) =
                ui.allocate_exact_size(Vec2::new(box_w, box_h), egui::Sense::hover());
            // KaFileBrowserPanel.cpp:136 — 목록 칸에 끌어 넣으면 레이어가 된다
            box_resp.on_hover_text(FILE_LIST_TIP);
            let bp = ui.painter_at(box_r);
            bp.rect_filled(box_r, 4.0, Color32::WHITE);
            bp.rect_stroke(
                box_r,
                4.0,
                Stroke::new(1.0, Color32::from_rgb(185, 182, 172)),
                egui::StrokeKind::Middle,
            );
            for (fi, (fname, fpath, is_dir)) in self
                .home_map
                .real_survey
                .file_browser_entries
                .clone()
                .iter()
                .take(5)
                .enumerate()
            {
                let row_r = Rect::from_min_size(
                    Pos2::new(box_r.left() + 4.0, box_r.top() + 3.0 + fi as f32 * 18.0),
                    Vec2::new(box_w - 8.0, 17.0),
                );
                let prefix = if *is_dir { "📁 " } else { "📄 " };
                bp.text(
                    Pos2::new(row_r.left() + 4.0, row_r.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!("{prefix}{fname}"),
                    egui::FontId::proportional(11.0),
                    Color32::from_rgb(45, 44, 41),
                );
                let row = ui.interact(row_r, ui.id().with(("fb_entry", fi)), egui::Sense::click());
                if *is_dir && row.clicked() {
                    self.home_map.real_survey.file_browser_dir = fpath.clone();
                    self.home_map.real_survey.refresh_file_browser();
                } else if !*is_dir && row.double_clicked() {
                    // KaFileBrowserPanel `fileActivated` (a double click): the file on the map (user_files.rs).
                    self.activate_drawer_file(fpath);
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "gui_layer_panel_card_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "gui_layer_panel_card_tests_b.rs"]
mod tests_b;
