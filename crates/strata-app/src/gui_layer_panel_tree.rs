//! 왼쪽 레이어 카드의 바깥 틀과 머리줄.

use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

use super::gui_layer_panel_consts::UX_LEFT_PANEL_WIDTH;

impl StrataAppState {
    pub(crate) fn render_cpp_left_layer_panel(&mut self, ui: &mut egui::Ui, show_set_btn: bool) {
        if self.right_inspector.left_panel_collapsed || self.right_inspector.map_focused {
            return;
        }
        let max_w = (ui.available_width() - 320.0).clamp(240.0, 620.0);
        egui::Panel::left("ka_cpp_left_panel")
            .resizable(!self.modal_window_open())
            .default_size(UX_LEFT_PANEL_WIDTH)
            .size_range(220.0..=max_w)
            .frame(
                egui::Frame::NONE
                    .fill(ui_colors::chrome())
                    .inner_margin(egui::Margin::symmetric(6, 0)),
            )
            .show(ui, |ui| {
                // Keep reported content rect locked to current panel size so inner rows never cause auto-drift.
                let inner_rect = ui.available_rect_before_wrap();
                let _ = ui.allocate_exact_size(inner_rect.size(), egui::Sense::hover());
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(inner_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                child.set_clip_rect(inner_rect.intersect(ui.clip_rect()));
                let height = child.available_height();
                if height < 360.0 {
                    // target/cpp-ref/src/app/KaDrawingStudio.cpp:795: desktop controls do not drag-scroll their containing pane.
                    let no_drag = egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() };
                    egui::ScrollArea::vertical().id_salt("layer_pane_contents").scroll_source(no_drag).max_height(height).auto_shrink([false, false]).show(&mut child, |ui| {
                        ui.set_height(360.0);
                        self.paint_layer_pane_body(ui, show_set_btn);
                    });
                } else {
                    self.paint_layer_pane_body(&mut child, show_set_btn);
                }
            });
    }

    /// 머리줄 - 레이어/파일함 단추, 전체 켜기, 세트, 레이어 찾기 칸.
    pub(crate) fn paint_layer_card_header(&mut self, ui: &mut egui::Ui, show_set_btn: bool) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("레이어").size(13.0).strong());
            ui.add_space(8.0);
            let files_open = self.home_map.files_open;
            let f_lbl = if files_open {
                egui::RichText::new("파일함").size(12.0).color(ui_colors::gold_bright())
            } else {
                egui::RichText::new("파일함").size(12.0)
            };
            let mut f_btn = egui::Button::new(f_lbl)
                .corner_radius(ui_colors::RADIUS_MARK)
                .min_size(Vec2::new(52.0, 24.0));
            if files_open {
                f_btn = f_btn
                    .fill(ui_colors::gold_wash())
                    .stroke(Stroke::new(1.0, ui_colors::gold_solid()));
            }
            if ui.add(f_btn).clicked() {
                self.home_map.files_open = !self.home_map.files_open;
            }
            let (toggle_all_label, has_layers) = self.toggle_all_state();
            if ui
                .add_enabled(
                    has_layers,
                    egui::Button::new(egui::RichText::new(toggle_all_label).size(12.0)).frame(false),
                )
                .clicked()
            {
                self.toggle_all_layers();
            }
            if show_set_btn {
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        self.paint_layer_set_menu(ui);
                    },
                );
            }
        });

        if !show_set_btn {
            ui.add_space(2.0);
            let lf = ui.add(
                egui::TextEdit::singleline(&mut self.home_map.layer_filter)
                    .hint_text("     레이어 찾기")
                    .desired_width(f32::INFINITY),
            );
            let sp = ui.painter();
            let c = Pos2::new(lf.rect.left() + 11.0, lf.rect.center().y - 1.0);
            let ink = if lf.has_focus() {
                ui_colors::gold_bright()
            } else {
                ui_colors::ink_muted()
            };
            sp.circle_stroke(c, 4.2, Stroke::new(1.4, ink));
            sp.line_segment(
                [Pos2::new(c.x + 3.0, c.y + 3.0), Pos2::new(c.x + 6.4, c.y + 6.4)],
                Stroke::new(1.5, ink),
            );
        }
        ui.add_space(3.0);
    }

    /// 레이어 카드의 테두리 상자와 스크롤 영역.
    pub(crate) fn paint_layer_tree(&mut self, ui: &mut egui::Ui, layer_card_rect: Rect) {
        let reserve = if super::gui_layer_panel_card::is_display_settings_open(ui.ctx()) {
            196.0
        } else {
            24.0
        };
        let tree_box_h =
            (layer_card_rect.bottom() - ui.cursor().top() - reserve).max(120.0);
        egui::Frame::NONE
            .fill(ui_colors::surface())
            .stroke(Stroke::new(1.0, ui_colors::border_strong()))
            .corner_radius(ui_colors::RADIUS_MARK)
            .inner_margin(egui::Margin::symmetric(4, 4))
            .show(ui, |ui| {
                ui.set_min_height(tree_box_h - 8.0);
                ui.set_max_height(tree_box_h - 8.0);
                let avail_w = ui.available_width();
                let (hdr_r, _) =
                    ui.allocate_exact_size(Vec2::new(avail_w, 22.0), egui::Sense::hover());
                let hp = ui.painter_at(hdr_r);
                hp.text(
                    Pos2::new(hdr_r.left() + 4.0, hdr_r.center().y),
                    egui::Align2::LEFT_CENTER,
                    "도면 · 레이어",
                    egui::FontId::proportional(11.0),
                    ui_colors::ink_muted(),
                );
                hp.text(
                    Pos2::new(
                        hdr_r.right() - super::gui_layer_panel_consts::UX_LABEL_COLUMN_WIDTH + 4.0,
                        hdr_r.center().y,
                    ),
                    egui::Align2::LEFT_CENTER,
                    "글자",
                    egui::FontId::proportional(11.0),
                    ui_colors::ink_muted(),
                );
                hp.line_segment(
                    [
                        Pos2::new(hdr_r.left(), hdr_r.bottom() - 1.0),
                        Pos2::new(hdr_r.right(), hdr_r.bottom() - 1.0),
                    ],
                    Stroke::new(1.0, ui_colors::border()),
                );
                egui::ScrollArea::vertical()
                    .id_salt("ka_layer_rows_scroll")
                    .max_height((tree_box_h - 32.0).max(80.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.paint_layer_rows(ui, avail_w);
                });
        });
    }
}

impl StrataAppState {
    /// C++ `refreshLayerCheckAllButton`(MainWindow.cpp:1272-1287) — 켜진 레이어가 하나라도 있으면
    /// 「전체 끄기」, 아니면 「전체 켜기」. 레이어가 없으면 단추를 흐리게(false).
    pub(crate) fn toggle_all_state(&self) -> (&'static str, bool) {
        let rs = &self.home_map.real_survey;
        let any_on = self.left_layers.entries.iter().any(|e| rs.is_layer_visible(&e.label_ko));
        (if any_on { "전체 끄기" } else { "전체 켜기" }, !self.left_layers.entries.is_empty())
    }

    /// C++ `toggleAllLayersChecked`(MainWindow.cpp:1242-1269) — 하나라도 켜져 있으면 모두 끄고, 모두
    /// 꺼져 있을 때만 모두 켠다. 상태줄에 「레이어 N개를 모두 켰습니다/껐습니다」.
    pub(crate) fn toggle_all_layers(&mut self) {
        let (label, has_layers) = self.toggle_all_state();
        if !has_layers {
            return;
        }
        let turn_on = label == "전체 켜기";
        let names: Vec<String> = self.left_layers.entries.iter().map(|e| e.label_ko.clone()).collect();
        let count = names.len();
        for n in names {
            self.home_map.real_survey.layer_visible.insert(n, turn_on);
        }
        self.home_map.real_survey.set_all_layers_visible(turn_on);
        self.left_layers.set_all_visible(turn_on);
        self.home_map.draw_guide_message = Some(if turn_on {
            format!("레이어 {count}개를 모두 켰습니다")
        } else {
            format!("레이어 {count}개를 모두 껐습니다")
        });
    }
}
