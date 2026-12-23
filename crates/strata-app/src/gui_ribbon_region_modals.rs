//! Top-bar search result picker (`위치 선택`) and error (`위치 검색`) modals,
//! plus the shared primary gold action button helper.

use eframe::egui::{self, RichText, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

impl StrataAppState {
    /// Top-bar search result picker and error modals (`gui_ribbon_region.rs`).
    pub(crate) fn render_region_locator_popup_b(&mut self, ctx: &egui::Context) {
        self.poll_location_search(ctx);
        let can_esc = !self.non_search_modal_open();
        if !self.ribbon.app_bar.search_results_modal.is_empty() {
            let (mut close_results, mut confirm_idx) = (false, None);
            let hits = self.ribbon.app_bar.search_results_modal.clone();
            if self.ribbon.app_bar.selected_hit_idx >= hits.len() {
                self.ribbon.app_bar.selected_hit_idx = 0;
            }
            let frame = ui_colors::active_window_frame(&ctx.global_style())
                .fill(ui_colors::surface())
                .corner_radius(ui_colors::RADIUS_MODAL)
                .inner_margin(egui::Margin::same(14));
            egui::Window::new("위치 선택")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(460.0)
                .frame(frame)
                .show(ctx, |ui| {
                    ui.label(format!("검색 결과 {}건 — 이동할 위치를 선택하세요", hits.len()));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                        for (idx, h) in hits.iter().enumerate() {
                            let line = if h.detail.is_empty() || h.detail == h.title {
                                h.title.clone()
                            } else {
                                format!("{}  —  {}", h.title, h.detail)
                            };
                            if ui.selectable_label(self.ribbon.app_bar.selected_hit_idx == idx, line).clicked() {
                                self.ribbon.app_bar.selected_hit_idx = idx;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if add_primary_gold_button(ui, "확인", ui_colors::TYPE_BODY, Vec2::new(72.0, 28.0)).clicked() {
                            confirm_idx = Some(self.ribbon.app_bar.selected_hit_idx);
                        }
                        if ui.add(egui::Button::new("취소").min_size(Vec2::new(72.0, 28.0))).clicked() {
                            close_results = true;
                        }
                    });
                });
            if can_esc
                && self.ribbon.app_bar.search_error_modal.is_none()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                close_results = true;
            }
            if let Some(idx) = confirm_idx {
                if let Some(hit) = hits.get(idx) {
                    self.zoom_to_location_hit(hit);
                }
                self.ribbon.app_bar.search_results_modal.clear();
            } else if close_results {
                self.ribbon.app_bar.search_results_modal.clear();
            }
        }

        if let Some(err_msg) = self.ribbon.app_bar.search_error_modal.clone() {
            let mut close_err = false;
            let frame = ui_colors::active_window_frame(&ctx.global_style())
                .fill(ui_colors::surface())
                .corner_radius(ui_colors::RADIUS_MODAL)
                .inner_margin(egui::Margin::same(14));
            egui::Window::new("위치 검색")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(380.0)
                .frame(frame)
                .show(ctx, |ui| {
                    ui.label(&err_msg);
                    ui.add_space(10.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if add_primary_gold_button(ui, "확인", ui_colors::TYPE_BODY, Vec2::new(72.0, 28.0)).clicked() {
                            close_err = true;
                        }
                    });
                });
            if can_esc && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                close_err = true;
            }
            if close_err {
                self.ribbon.app_bar.search_error_modal = None;
            }
        }
    }
}

pub(super) fn add_primary_gold_button(
    ui: &mut egui::Ui,
    label: &str,
    size: f32,
    min_size: Vec2,
) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (v, fill, sw) in [
            (&mut w.inactive, ui_colors::gold_solid(), 1.0),
            (&mut w.hovered, ui_colors::gold_hover(), 1.0),
            (&mut w.active, ui_colors::gold_deep(), 1.5),
        ] {
            v.bg_fill = fill;
            v.weak_bg_fill = fill;
            v.bg_stroke = Stroke::new(sw, ui_colors::gold_bright());
            v.fg_stroke = Stroke::new(1.0, ui_colors::gold_ink());
        }
        ui.add(
            egui::Button::new(RichText::new(label).color(ui_colors::gold_ink()).strong().size(size))
                .corner_radius(ui_colors::RADIUS_CTRL)
                .min_size(min_size),
        )
    })
    .inner
}
