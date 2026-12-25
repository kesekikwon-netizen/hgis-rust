//! Unified large interactive Korea 4-level boundary map + exact Jibun search popup (`지역`).
//! Left pane: zoomable filled `전국 → 시·도 → 시·군·구 → 읍·면 → 리` map (`region_map_paint.rs`).
//! Right pane: synced filterable list + exact jibun form (`gui_ribbon_region_b.rs`).

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

use super::region_map_paint::{paint_region_map_pane, RegionMapAction};
use super::region_map_worker::poll_region_map_loader;

fn list_hover_id() -> egui::Id {
    egui::Id::unique("ka_region_list_hover_name")
}

impl StrataAppState {
    /// Unified `지역` popup: interactive Korea boundary map + synced list + exact jibun search,
    /// followed by top-bar result-picker and error modals (`gui_ribbon_region_modals.rs`).
    pub(crate) fn render_region_locator_popup(&mut self, ctx: &egui::Context) {
        let screen_r = ctx.content_rect();
        let popup_open = self.ribbon.app_bar.region_popup_open || self.ribbon.app_bar.address_popup_open;
        if popup_open {
            poll_region_map_loader(ctx);
            // Consume Escape only while this popup is open and no modal/combo popup sits above it
            // (`popup_escape_tests.rs`: preserves an unfinished map polygon sketch).
            if !self.modal_window_open()
                && !egui::Popup::is_any_open(ctx)
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.close_region_popup();
            } else {
                self.paint_unified_region_popup(ctx, screen_r);
            }
        }
        self.render_region_locator_popup_b(ctx);
    }

    fn paint_unified_region_popup(&mut self, ctx: &egui::Context, screen_r: Rect) {
        // Full-screen overlay inside the app window so dense urban dongs have ample room for labels,
        // while staying safely clamped on narrow viewports down to min_inner_size (480x320).
        let margin = 12.0_f32;
        let max_w = (screen_r.width() - 8.0).max(240.0);
        let max_h = (screen_r.height() - 8.0).max(220.0);
        let popup_w = (screen_r.width() - margin * 2.0).clamp(320.0_f32.min(max_w), max_w);
        let popup_h = (screen_r.height() - margin * 2.0).clamp(240.0_f32.min(max_h), max_h);
        let form_w = (popup_w * 0.24).clamp(220.0, 360.0).min((popup_w - 36.0) * 0.48);
        let map_w = (popup_w - 36.0 - form_w).max(160.0);
        let map_h = (popup_h - 80.0).max(150.0);
        let popup_pos = Pos2::new(
            (screen_r.left() + (screen_r.width() - popup_w) * 0.5).max(screen_r.left() + 4.0),
            (screen_r.top() + (screen_r.height() - popup_h) * 0.5).max(screen_r.top() + 4.0),
        );

        // Capture BEFORE Area::show so clicking an ephemeral child popup doesn't dismiss this panel.
        let popup_was_open = egui::Popup::is_any_open(ctx);
        let prev_list_hover: Option<String> = ctx.data(|d| d.get_temp(list_hover_id()));

        let mut map_action: Option<RegionMapAction> = None;
        let mut list_action: Option<RegionMapAction> = None;
        let mut next_list_hover: Option<String> = None;
        let mut run_search = false;
        let mut close_popup = false;

        let has_key = !self.accounts.vworld_key.trim().is_empty();
        let lot_empty = self.ribbon.app_bar.effective_lot_string().is_empty();
        let selected_sido = self.ribbon.app_bar.selected_sido.clone();
        let city_input = self.ribbon.app_bar.city_input.clone();
        let selected_emd = self.ribbon.app_bar.selected_emd_name.clone();
        let dong_input = self.ribbon.app_bar.dong_input.clone();
        let map_level = self.ribbon.app_bar.region_map_level;

        let area_resp = egui::Area::new(egui::Id::unique("ka_app_bar_region_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(popup_pos)
            .default_size(Vec2::new(popup_w, popup_h))
            .constrain(false)
            .show(ctx, |ui| {
                ui_colors::active_window_frame(ui.style())
                    .fill(ui_colors::surface())
                    .corner_radius(ui_colors::RADIUS_MODAL)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(popup_w - 24.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let mut pane_out = None;
                            ui.vertical(|ui| {
                                ui.set_width(map_w);
                                let out = paint_region_map_pane(
                                    ui,
                                    map_level,
                                    &selected_sido,
                                    &city_input,
                                    &selected_emd,
                                    &dong_input,
                                    prev_list_hover.as_deref(),
                                    has_key,
                                    lot_empty,
                                    Vec2::new(map_w, map_h),
                                );
                                map_action = out.action.clone();
                                pane_out = Some(out);
                            });
                            if let Some(out) = pane_out {
                                ui.vertical(|ui| {
                                    ui.set_width(form_w);
                                    let form_res = self.paint_region_address_form(
                                        ctx,
                                        ui,
                                        form_w,
                                        map_h,
                                        &out.items,
                                        out.hovered_name.as_deref(),
                                        out.ri_empty,
                                    );
                                    list_action = form_res.action;
                                    next_list_hover = form_res.hovered_name;
                                    run_search |= form_res.run_search;
                                    close_popup |= form_res.close_popup;
                                });
                            }
                        });
                    });
            });

        if next_list_hover != prev_list_hover {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| {
            if let Some(name) = next_list_hover {
                d.insert_temp(list_hover_id(), name);
            } else {
                d.remove::<String>(list_hover_id());
            }
        });

        if let Some(act) = map_action.or(list_action) {
            self.apply_region_map_action(act);
        }
        if close_popup {
            self.close_region_popup();
        }
        if run_search {
            self.run_region_popup_search();
        } else if !close_popup
            && !popup_was_open
            && !egui::Popup::is_any_open(ctx)
            && ctx.input(|i| i.pointer.any_pressed())
            && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
        {
            let btn_rect = self.ribbon.app_bar.region_button_rect.map(|b| {
                Rect::from_min_max(Pos2::new(b[0], b[1]), Pos2::new(b[2], b[3]))
            });
            let in_btn = btn_rect.is_some_and(|r| r.contains(pos));
            if !area_resp.response.rect.contains(pos) && !in_btn {
                self.close_region_popup();
            }
        }
    }
}
