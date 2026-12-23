//! 왼쪽 하단 파일함 카드 (`KaFileBrowserPanel.cpp:92-136`) — 남은 세로 높이를 모두 쓰고 전체 항목을 스크롤한다.

use std::path::PathBuf;

use eframe::egui::{self, Pos2, RichText, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

use super::gui_layer_panel_consts::{
    FILE_BTN_DESK_TIP, FILE_BTN_DOCS_TIP, FILE_BTN_DOWN_TIP, FILE_BTN_PC_TIP, FILE_BTN_PICK_TIP,
    FILE_BTN_UP_TIP, FILE_LIST_TIP,
};

impl StrataAppState {
    /// KaFileBrowserPanel.cpp:92-136 - 하단 파일함 카드(폴더 단추·현재 경로·전체 스크롤 목록).
    pub(crate) fn paint_file_drawer(&mut self, ui: &mut egui::Ui, panel_w: f32, drawer_h: f32) {
        let file_card_h = drawer_h.max(100.0);
        let (file_card_rect, _) = ui.allocate_exact_size(
            Vec2::new(panel_w, file_card_h),
            egui::Sense::hover(),
        );
        let mut f_ui = ui.new_child(egui::UiBuilder::new().max_rect(file_card_rect));
        f_ui.vertical(|ui| {
            let entry_count = self.home_map.real_survey.file_browser_entries.len();
            ui.horizontal(|ui| {
                ui.label(RichText::new("파일함").size(13.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{entry_count}개"))
                            .size(10.5)
                            .color(ui_colors::ink_muted()),
                    );
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                // KaFileBrowserPanel.cpp:92-111 — 여섯 폴더 단추의 안내말과 갈 곳(눌렀을 때만 찾는다).
                for (t, tip) in [("내 PC", FILE_BTN_PC_TIP), ("바탕화면", FILE_BTN_DESK_TIP), ("문서", FILE_BTN_DOCS_TIP)] {
                    if ui
                        .add(egui::Button::new(RichText::new(t).size(11.5)).frame(false))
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
                ui.spacing_mut().item_spacing.x = 12.0;
                for (t, tip) in [("내려받기", FILE_BTN_DOWN_TIP), ("폴더 직접 찾기", FILE_BTN_PICK_TIP)] {
                    if ui
                        .add(egui::Button::new(RichText::new(t).size(11.5)).frame(false))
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
                    let up_b = egui::Button::new(RichText::new("상위").size(11.5))
                        .corner_radius(ui_colors::RADIUS_MARK)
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
            let cur_dir = self.home_map.real_survey.file_browser_dir.display().to_string();
            if !cur_dir.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(&cur_dir).size(10.0).color(ui_colors::ink_muted()))
                        .truncate(),
                )
                .on_hover_text(&cur_dir);
            }
            let box_h = (file_card_rect.bottom() - ui.cursor().top() - 2.0).max(56.0);
            let entries = self.home_map.real_survey.file_browser_entries.clone();
            let mut open_dir: Option<PathBuf> = None;
            let mut activate_file: Option<PathBuf> = None;

            let frame_resp = egui::Frame::NONE
                .fill(ui_colors::surface())
                .stroke(Stroke::new(1.0, ui_colors::border_strong()))
                .corner_radius(ui_colors::RADIUS_MARK)
                .inner_margin(egui::Margin::symmetric(4, 3))
                .show(ui, |ui| {
                    let inner_h = (box_h - 6.0).max(40.0);
                    ui.set_min_height(inner_h);
                    ui.set_max_height(inner_h);
                    let no_drag = egui::scroll_area::ScrollSource {
                        drag: egui::scroll_area::DragScroll::Never,
                        ..Default::default()
                    };
                    egui::ScrollArea::vertical()
                        .id_salt("ka_file_drawer_scroll")
                        .scroll_source(no_drag)
                        .max_height(inner_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            if entries.is_empty() {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("표시할 파일이나 폴더가 없습니다.")
                                        .size(11.0)
                                        .color(ui_colors::ink_muted()),
                                );
                                return;
                            }
                            let row_w = ui.available_width();
                            for (fi, (fname, fpath, is_dir)) in entries.iter().enumerate() {
                                let (row_r, row_resp) = ui.allocate_exact_size(
                                    Vec2::new(row_w, 20.0),
                                    egui::Sense::click(),
                                );
                                let p = ui.painter_at(row_r);
                                if row_resp.hovered() {
                                    p.rect_filled(row_r, 2.0, ui_colors::gold_wash());
                                }
                                let prefix = if *is_dir { "📁 " } else { "📄 " };
                                p.text(
                                    Pos2::new(row_r.left() + 4.0, row_r.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    format!("{prefix}{fname}"),
                                    egui::FontId::proportional(11.5),
                                    if *is_dir { ui_colors::gold_bright() } else { ui_colors::ink() },
                                );
                                let tip = if *is_dir {
                                    format!("{fname}\n클릭하여 폴더 열기")
                                } else {
                                    format!("{fname}\n두 번 클릭하여 지도에 추가")
                                };
                                let row_resp = row_resp.on_hover_text(tip);
                                let _ = fi;
                                if *is_dir && row_resp.clicked() {
                                    open_dir = Some(fpath.clone());
                                } else if !*is_dir && row_resp.double_clicked() {
                                    activate_file = Some(fpath.clone());
                                }
                            }
                        });
                })
                .response;
            // KaFileBrowserPanel.cpp:136 — 목록 칸에 끌어 넣으면 레이어가 된다
            let _ = frame_resp.on_hover_text(FILE_LIST_TIP);

            if let Some(dir) = open_dir {
                self.home_map.real_survey.file_browser_dir = dir;
                self.home_map.real_survey.refresh_file_browser();
            } else if let Some(path) = activate_file {
                // KaFileBrowserPanel `fileActivated` (a double click): the file on the map (user_files.rs).
                self.activate_drawer_file(&path);
            }
        });
    }
}
