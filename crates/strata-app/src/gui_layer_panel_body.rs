//! Shared layer contents, target/cpp-ref/src/app/MainWindow.cpp:798-811 and KaFileBrowserPanel.cpp:87-151.
use super::gui_layer_panel_consts::{UX_FILE_DRAWER_HEIGHT, UX_LAYER_CARD_HEIGHT};
use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};

const SPLIT_RATIO_ID: &str = "ka_left_pane_split_ratio";
const SPLITTER_H: f32 = 6.0;
const MIN_PANE_H: f32 = 120.0;

impl StrataAppState {
    pub(crate) fn paint_compact_layer_menu(&mut self, ui: &mut egui::Ui, show_set_btn: bool) {
        crate::gui_shell::native_menu_button(ui, "레이어", |ui| {
            ui.set_width(340.0);
            let height = (ui.ctx().content_rect().height() - 160.0).clamp(100.0, 440.0);
            let no_drag = egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() };
            egui::ScrollArea::vertical().id_salt("compact_layer_pane").scroll_source(no_drag).max_height(height).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_height(UX_LAYER_CARD_HEIGHT + UX_FILE_DRAWER_HEIGHT + 8.0);
                self.paint_layer_pane_body(ui, show_set_btn);
            });
        });
    }

    pub(super) fn paint_layer_pane_body(&mut self, ui: &mut egui::Ui, show_set_btn: bool) {
        ui.spacing_mut().item_spacing.y = 1.0;
        let panel_w = ui.available_width();
        let avail_total_h = ui.available_height().max(MIN_PANE_H);
        let files_open = self.home_map.files_open;

        let split_id = egui::Id::unique(SPLIT_RATIO_ID);
        let usable_h = (avail_total_h - SPLITTER_H - 2.0).max(MIN_PANE_H * 2.0);
        let min_layer_h = MIN_PANE_H.min(usable_h * 0.5);
        let max_layer_h = (usable_h - MIN_PANE_H).max(min_layer_h);

        let layer_card_h = if !files_open {
            avail_total_h
        } else if let Some(ratio) = ui.ctx().data(|d| d.get_temp::<f32>(split_id)) {
            (usable_h * ratio).clamp(min_layer_h, max_layer_h)
        } else if avail_total_h <= 684.0 {
            UX_LAYER_CARD_HEIGHT.min((avail_total_h - UX_FILE_DRAWER_HEIGHT - SPLITTER_H).max(min_layer_h))
        } else {
            // Taller desktop windows split ~56% layers / ~44% file drawer by default so the file list is spacious.
            (usable_h * 0.56).clamp(min_layer_h, max_layer_h)
        };

        // 1. 왼쪽 상단 레이어 카드
        let (layer_card_rect, _) = ui.allocate_exact_size(Vec2::new(panel_w, layer_card_h), egui::Sense::hover());
        let mut l_ui = ui.new_child(egui::UiBuilder::new().max_rect(layer_card_rect));
        l_ui.vertical(|ui| {
            ui.add_space(2.0);
            self.paint_layer_card_header(ui, show_set_btn);
            if self.left_layers.entries.is_empty() {
                // MainWindow.cpp:798-811, MainWindowSession.cpp:752-760 refreshLayerEmptyState —
                // 레이어가 없으면 목록 대신 가운데 맞춘 안내. 「표시 설정」은 찾기 칸 바로 아래.
                self.paint_layer_display_settings(ui);
                let rest = Rect::from_min_max(ui.cursor().min, layer_card_rect.max);
                let lines: Vec<&str> = super::gui_layer_panel_row_spec::layer_panel_empty_hint().lines().collect();
                let line_h = 17.0;
                let top = rest.center().y - line_h * (lines.len() as f32) * 0.5;
                for (i, line) in lines.iter().enumerate() {
                    ui.painter().text(
                        Pos2::new(rest.center().x, top + line_h * (i as f32 + 0.5)),
                        egui::Align2::CENTER_CENTER,
                        *line,
                        egui::FontId::proportional(12.0),
                        ui_colors::ink_muted(),
                    );
                }
            } else {
                self.paint_layer_tree(ui, layer_card_rect);
                self.paint_layer_display_settings(ui);
            }
        });

        if !files_open {
            return;
        }

        // Interactive vertical splitter between layer tree and file drawer.
        let (div_r, div_resp) = ui.allocate_exact_size(Vec2::new(panel_w, SPLITTER_H), egui::Sense::click_and_drag());
        let active = div_resp.hovered() || div_resp.dragged();
        if active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        let line_col = if active { ui_colors::gold_solid() } else { ui_colors::border() };
        let cy = div_r.center().y;
        ui.painter().line_segment(
            [Pos2::new(div_r.left(), cy), Pos2::new(div_r.right(), cy)],
            Stroke::new(if active { 2.0 } else { 1.0 }, line_col),
        );
        let grip_w = 34.0_f32.min(panel_w * 0.25);
        ui.painter().rect_filled(
            Rect::from_center_size(div_r.center(), Vec2::new(grip_w, 3.0)),
            1.5,
            if active { ui_colors::gold_bright() } else { ui_colors::border_strong() },
        );
        if div_resp.dragged() {
            let next_h = (layer_card_h + div_resp.drag_delta().y).clamp(min_layer_h, max_layer_h);
            let next_ratio = (next_h / usable_h).clamp(0.15, 0.85);
            ui.ctx().data_mut(|d| d.insert_temp(split_id, next_ratio));
        } else if div_resp.double_clicked() {
            ui.ctx().data_mut(|d| d.remove::<f32>(split_id));
        }
        div_resp.on_hover_text("위아래로 끌어 레이어 목록과 파일함 크기를 조절합니다 (두 번 클릭하면 기본 비율)");

        // 2. 왼쪽 하단 파일함 카드 — 남은 세로 공간을 모두 사용
        let drawer_h = (avail_total_h - layer_card_h - SPLITTER_H - 2.0).max(MIN_PANE_H);
        self.paint_file_drawer(ui, panel_w, drawer_h);
    }
}
