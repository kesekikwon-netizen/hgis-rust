//! Display, Theme, and Sound settings popup (`ka_theme_menu_popup`) opened via More menu.

use eframe::egui::{self, Color32, Pos2};
use strata_types::theme_display::SoundLevel;
use strata_types::theme_tokens::AppThemeKind;

use super::super::gui_ribbon_menus_a::menu_popup_frame;
use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

impl StrataAppState {
    /// Display, Theme, and Sound settings popup (`ka_theme_menu_popup`) opened via More menu.
    pub(crate) fn render_display_sound_popup(
        &mut self,
        ctx: &egui::Context,
        anchor: Pos2,
        just_opened: bool,
    ) {
        if !self.theme_menu_open {
            return;
        }
        let screen = ctx.content_rect();
        let pos = Pos2::new(
            anchor.x.clamp(screen.left() + 8.0, (screen.right() - 224.0).max(screen.left() + 8.0)),
            anchor.y.clamp(screen.top() + 8.0, (screen.bottom() - 260.0).max(screen.top() + 8.0)),
        );
        let id = egui::Id::unique("ka_theme_menu_popup");
        let area = egui::Area::new(id)
            .kind(egui::UiKind::Modal)
            .sense(egui::Sense::hover())
            .fixed_pos(pos)
            .order(egui::Order::Foreground);
        let shown = egui::Modal::new(id)
            .area(area)
            .backdrop_color(Color32::TRANSPARENT)
            .frame(menu_popup_frame(ctx).inner_margin(egui::Margin::symmetric(10, 8)))
            .show(ctx, |ui| {
                ui.set_min_width(198.0);
                if ui.checkbox(&mut self.display_options.large_text, "큰 글씨 (1.15배)").changed() {
                    self.large_font_mode = self.display_options.large_text;
                    ctx.set_zoom_factor(if self.large_font_mode { 1.15 } else { 1.0 });
                }
                ui.separator();
                ui.label(
                    egui::RichText::new("화면 테마")
                        .size(ui_colors::TYPE_CAPTION)
                        .strong()
                        .color(ui_colors::ink_muted()),
                );
                let mut picked_theme = self.display_options.app_theme;
                for kind in AppThemeKind::ALL {
                    let resp = ui
                        .radio_value(&mut picked_theme, kind, kind.label_ko())
                        .on_hover_text(kind.tooltip_ko());
                    if resp.changed() {
                        self.set_app_theme(picked_theme);
                        crate::gui_theme_fonts::apply_theme_tokens(ctx, &self.theme);
                        self.theme_dirty = false;
                        if self.snap.is_none() {
                            if let Some(rust_ini) = self
                                .settings_ini
                                .as_deref()
                                .and_then(crate::user_settings::rust_settings_ini_from_shared)
                            {
                                crate::rust_settings::save_app_theme(&rust_ini, picked_theme);
                            }
                        }
                    }
                }
                ui.separator();
                for sl in SoundLevel::ALL {
                    let changed = ui
                        .radio_value(&mut self.display_options.sound_level, sl, sl.label_ko())
                        .changed();
                    if changed && self.snap.is_none() {
                        if let Some(rust_ini) = self
                            .settings_ini
                            .as_deref()
                            .and_then(crate::user_settings::rust_settings_ini_from_shared)
                        {
                            crate::rust_settings::save_sound_level(
                                &rust_ini,
                                self.display_options.sound_level,
                            );
                        }
                    }
                }
                ui.min_rect().expand2(egui::vec2(12.0, 10.0))
            });
        let outside_click = ctx.input(|i| {
            (i.pointer.any_pressed() || i.pointer.any_click())
                && i.pointer.interact_pos().is_some_and(|p| !shown.inner.contains(p))
        });
        if !just_opened && (shown.should_close() || outside_click) {
            self.theme_menu_open = false;
        }
    }
}
