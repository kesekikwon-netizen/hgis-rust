//! Studio tab geometry, target/cpp-ref/src/app/KaSurveyBadge.cpp:32-62; owner monitor-layout correction.
use crate::app_state::{MainTab, StrataAppState};
use crate::gui_theme_fonts::ui_colors;
use crate::svg_path_paint::paint_svg_icon;
use eframe::egui::{self, Pos2, Rect, Vec2};

impl StrataAppState {
    pub(super) fn paint_workspace_tab_buttons(&mut self, ui: &mut egui::Ui, tabbar_h: f32, compact: bool) {
        ui.spacing_mut().item_spacing.x = if compact { 6.0 } else { 16.0 };
        for (tab, icon_id, txt) in [(MainTab::Home, "home", "홈"), (MainTab::Map, "map", "지도")] {
            let sel = self.active_tab == tab;
            let (tr, resp) = ui.allocate_exact_size(Vec2::new(if compact { 52.0 } else { 64.0 }, tabbar_h - 4.0), egui::Sense::click());
            let fg = tab_fg(sel, resp.hovered(), resp.is_pointer_button_down_on());
            let tp = ui.painter_at(tr);
            let _ = paint_svg_icon(&tp, Rect::from_center_size(Pos2::new(tr.left() + 12.0, tr.center().y), Vec2::splat(ui_colors::ICON_TAB)), icon_id, fg);
            tp.text(Pos2::new(tr.left() + 28.0, tr.center().y), egui::Align2::LEFT_CENTER, txt, egui::FontId::proportional(ui_colors::TYPE_BODY), fg);
            if sel {
                tp.rect_filled(Rect::from_min_max(Pos2::new(tr.left(), tr.bottom() - 2.5), tr.max), 0.0, ui_colors::gold_solid());
            }
            if resp.clicked() {
                self.active_tab = tab;
            }
        }
        let open_tabs = self.open_studio_tabs.clone();
        for (extra, icon_id, lbl) in
            [(MainTab::Drawing, "pdf", "도면"), (MainTab::Print, "print", "인쇄"), (MainTab::Terrain3d, "export_convert", "입체지형")]
        {
            if open_tabs.contains(&extra) || self.active_tab == extra {
                let sel = self.active_tab == extra;
                let width = if compact {
                    match extra {
                        MainTab::Drawing | MainTab::Print => 78.0,
                        _ => 106.0,
                    }
                } else {
                    106.0
                };
                let (tr, resp) = ui.allocate_exact_size(Vec2::new(width, tabbar_h - 4.0), egui::Sense::click());
                let fg = tab_fg(sel, resp.hovered(), resp.is_pointer_button_down_on());
                let tp = ui.painter_at(tr);
                let _ = paint_svg_icon(&tp, Rect::from_center_size(Pos2::new(tr.left() + 12.0, tr.center().y), Vec2::splat(ui_colors::ICON_TAB)), icon_id, fg);
                tp.text(Pos2::new(tr.left() + 28.0, tr.center().y), egui::Align2::LEFT_CENTER, lbl, egui::FontId::proportional(ui_colors::TYPE_BODY), fg);
                let close_rect = Rect::from_min_max(Pos2::new(tr.right() - 18.0, tr.top()), tr.max);
                let close_hovered = resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| close_rect.contains(p));
                let close_col = if close_hovered { ui_colors::gold_bright() } else { ui_colors::ink_muted() };
                tp.text(close_rect.center(), egui::Align2::CENTER_CENTER, "×", egui::FontId::proportional(13.5), close_col);
                if sel {
                    tp.rect_filled(Rect::from_min_max(Pos2::new(tr.left(), tr.bottom() - 2.5), tr.max), 0.0, ui_colors::gold_solid());
                }
                if resp.clicked() {
                    if resp.interact_pointer_pos().is_some_and(|p| close_rect.contains(p)) {
                        self.close_studio_tab(extra);
                    } else {
                        self.active_tab = extra;
                    }
                }
            }
        }
    }
}

fn tab_fg(selected: bool, hovered: bool, pressed: bool) -> egui::Color32 {
    if selected || pressed {
        ui_colors::gold_bright()
    } else if hovered {
        ui_colors::ink()
    } else {
        ui_colors::ink_muted()
    }
}
