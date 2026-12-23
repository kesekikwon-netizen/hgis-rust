//! 스튜디오 탭바 — 홈·지도·도면·인쇄·입체지형 탭과 열린 도면 탭.

use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

use super::gui_ribbon_consts::UX_VIEW_TAB_BAR_HEIGHT;

impl StrataAppState {
    /// Standalone tab-bar test entrypoint (keeps `rust_settings` and `ui_responsive` tests driving the real popup).
    #[cfg(test)]
    pub(crate) fn paint_ribbon_tab_bar(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        self.paint_ribbon_tab_bar_row(ctx, ui);
        if self.theme_menu_open {
            self.render_display_sound_popup(ctx, self.ribbon.context_menu_anchor, false);
        }
    }

    /// 탭바 한 줄 (production path; `ka_theme_menu_popup` is owned by `render_ribbon_context_menus_b`).
    pub(super) fn paint_ribbon_tab_bar_row(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let tabbar_h = if ui.available_width() < 1240.0 || ctx.pixels_per_point() > 1.2 { 34.0 } else { UX_VIEW_TAB_BAR_HEIGHT };
        let (tabbar_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), tabbar_h), egui::Sense::hover());
        {
            let tbp = ui.painter_at(tabbar_rect);
            tbp.rect_filled(tabbar_rect, 0.0, ui_colors::surface());
            tbp.line_segment(
                [Pos2::new(tabbar_rect.left(), tabbar_rect.bottom() - 1.0), Pos2::new(tabbar_rect.right(), tabbar_rect.bottom() - 1.0)],
                Stroke::new(1.0, ui_colors::border()),
            );
        }
        let survey_name = self
            .survey_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().trim().to_owned())
            .filter(|s| !s.is_empty());
        let tabbar_inner = tabbar_rect.shrink2(Vec2::new(12.0, 2.0));
        let compact = tabbar_rect.width() < 1000.0;
        let tabs_w = self.workspace_tabs_total_width(compact);
        let right_reserve = if compact || survey_name.is_none() { 0.0 } else { 210.0_f32.min(tabbar_inner.width() * 0.28) };

        if !compact && tabs_w + right_reserve + 16.0 <= tabbar_inner.width() {
            // Center the workspace tab strip (`홈 · 지도 · 도면`) along the full tab bar while keeping
            // a strictly disjoint right slot for the survey save badge.
            let right_guard = if right_reserve > 0.0 { right_reserve + 12.0 } else { 0.0 };
            let max_left = (tabbar_inner.right() - right_guard - tabs_w).max(tabbar_inner.left());
            let tabs_left = (tabbar_rect.center().x - tabs_w * 0.5).clamp(tabbar_inner.left(), max_left);
            let tabs_right = (tabs_left + tabs_w + 4.0).min(tabbar_inner.right());
            let tabs_rect = Rect::from_min_max(Pos2::new(tabs_left, tabbar_inner.top()), Pos2::new(tabs_right, tabbar_inner.bottom()));
            let mut center_ui = ui.new_child(egui::UiBuilder::new().max_rect(tabs_rect));
            center_ui.horizontal_centered(|ui| self.paint_workspace_tab_buttons(ui, tabbar_h, false));

            if let Some(name) = survey_name {
                let badge_left = (tabs_right + 12.0).min(tabbar_inner.right());
                let badge_rect = Rect::from_min_max(Pos2::new(badge_left, tabbar_inner.top()), tabbar_inner.max);
                if badge_rect.width() >= 40.0 {
                    let mut badge_ui = ui.new_child(egui::UiBuilder::new().max_rect(badge_rect));
                    self.paint_tabbar_survey_badge(&mut badge_ui, &name);
                }
            }
            return;
        }

        let mut tabbar_ui = ui.new_child(egui::UiBuilder::new().max_rect(tabbar_inner));
        tabbar_ui.horizontal_centered(|ui| {
            let tabs_width = (tabbar_inner.width() - right_reserve).max(100.0);
            egui::ScrollArea::horizontal().id_salt("workspace_tabs").max_width(tabs_width).max_height(tabbar_h - 4.0)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                    ui.horizontal_centered(|ui| self.paint_workspace_tab_buttons(ui, tabbar_h, compact));
                });
            if let Some(name) = survey_name.filter(|_| !compact) {
                self.paint_tabbar_survey_badge(ui, &name);
            }
        });
    }

    fn paint_tabbar_survey_badge(&mut self, ui: &mut egui::Ui, name: &str) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // KaSurveyBadge.cpp:32-62 — 조사 파일이 열려 있을 때만 「<파일 이름> 저장됨」(새 모양).
            if self.is_dirty {
                ui.label(egui::RichText::new("● 저장 안 됨").size(ui_colors::TYPE_LABEL).color(ui_colors::gold_bright()));
            } else {
                ui.label(egui::RichText::new("저장됨").size(ui_colors::TYPE_LABEL).color(ui_colors::ink_muted()));
            }
            let resp = ui
                .add(egui::Label::new(egui::RichText::new(name).size(ui_colors::TYPE_LABEL).color(ui_colors::ink_muted())).truncate().sense(egui::Sense::click()))
                .on_hover_text("열려 있는 조사입니다. 누르면 지도 탭으로 갑니다.");
            if resp.clicked() {
                self.active_tab = crate::app_state::MainTab::Map;
            }
        });
    }
}
