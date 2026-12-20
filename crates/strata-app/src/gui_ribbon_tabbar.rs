//! 스튜디오 탭바 — 홈·지도·도면·인쇄·입체지형 탭과 열린 도면 탭.

use eframe::egui::{self, Pos2, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

use super::gui_ribbon_consts::UX_VIEW_TAB_BAR_HEIGHT;

impl StrataAppState {
    /// 탭바 한 줄.
    pub(crate) fn paint_ribbon_tab_bar(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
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
        let mut tabbar_ui = ui.new_child(egui::UiBuilder::new().max_rect(tabbar_inner));
        tabbar_ui.horizontal_centered(|ui| {
            let compact = tabbar_rect.width() < 1000.0;
            let right_reserve = if compact || survey_name.is_none() { 0.0 } else { 200.0 };
            let tabs_width = (tabbar_inner.width() - right_reserve).max(100.0);
            egui::ScrollArea::horizontal().id_salt("workspace_tabs").max_width(tabs_width).max_height(tabbar_h - 4.0)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                    ui.horizontal_centered(|ui| self.paint_workspace_tab_buttons(ui, tabbar_h, compact));
                });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // Display & Sound settings popup opened via More menu (「화면·소리 설정 (큰 글씨·효과음)…」).
                // Preserves large-text accessibility and SoundLevel radios while locking the single Ash-Gold theme
                // (`Strata_잿빛_황금_단일테마_전환_계획서.md` §1.2, §4 THEME-2; keeps `paper_look = true`).
                let mut theme_popup_rect: Option<egui::Rect> = None;
                if self.theme_menu_open {
                    let popup_pos = Pos2::new((tabbar_rect.right() - 220.0).max(16.0), tabbar_rect.bottom() + 4.0);
                    let area_resp = egui::Area::new(ui.id().with("ka_theme_menu_popup")).fixed_pos(popup_pos).order(egui::Order::Foreground).show(ctx, |ui| {
                        ui_colors::active_window_frame(ui.style())
                            .fill(ui_colors::surface())
                            .corner_radius(ui_colors::RADIUS_CTRL)
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(198.0);
                                if ui.checkbox(&mut self.display_options.large_text, "큰 글씨 (1.15배)").changed() {
                                    self.large_font_mode = self.display_options.large_text;
                                    ctx.set_zoom_factor(if self.large_font_mode { 1.15 } else { 1.0 });
                                }
                                ui.separator();
                                for sl in strata_types::theme_display::SoundLevel::ALL {
                                    let changed = ui.radio_value(&mut self.display_options.sound_level, sl, sl.label_ko()).changed();
                                    if changed && self.snap.is_none() {
                                        if let Some(rust_ini) = self.settings_ini.as_deref().and_then(crate::user_settings::rust_settings_ini_from_shared) {
                                            crate::rust_settings::save_sound_level(&rust_ini, self.display_options.sound_level);
                                        }
                                    }
                                }
                            });
                    });
                    theme_popup_rect = Some(area_resp.response.rect);
                }
                // KaThemeOptions.cpp — QMenu closes on Escape or outside click.
                if self.theme_menu_open {
                    let close = ctx.input(|i| {
                        i.key_pressed(egui::Key::Escape)
                            || ((i.pointer.any_pressed() || i.pointer.any_click())
                                && i.pointer.interact_pos().is_some_and(|p| theme_popup_rect.is_some_and(|r| !r.contains(p))))
                    });
                    if close {
                        self.theme_menu_open = false;
                    }
                }
                // KaSurveyBadge.cpp:32-62 — 조사 파일이 열려 있을 때만 「<파일 이름> 저장됨」(새 모양).
                if let Some(name) = survey_name.filter(|_| !compact) {
                    if self.is_dirty {
                        ui.label(egui::RichText::new("● 저장 안 됨").size(ui_colors::TYPE_LABEL).color(ui_colors::gold_bright()));
                    } else {
                        ui.label(egui::RichText::new("저장됨").size(ui_colors::TYPE_LABEL).color(ui_colors::ink_muted()));
                    }
                    ui.add(egui::Label::new(egui::RichText::new(name).size(ui_colors::TYPE_LABEL).color(ui_colors::ink_muted())).truncate()).on_hover_text("열려 있는 조사입니다. 누르면 지도 탭으로 갑니다.");
                }
            });
        });
    }
}
