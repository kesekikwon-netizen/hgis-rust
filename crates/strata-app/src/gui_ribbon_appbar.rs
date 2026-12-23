//! 앱바 — [📍 지역] 단추 + [🔍 주소·지번 찾기] 입력칸 (C++ `KaAppBar.cpp:25-58`).

use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::svg_path_paint::paint_svg_icon;

use super::gui_ribbon_top::RibbonFrame;

impl StrataAppState {
    /// 지역 단추와 검색칸.
    pub(crate) fn paint_ribbon_app_bar(
        &mut self,
        ui: &mut egui::Ui,
        f: &RibbonFrame,
    ) {
        let ribbon_rect = f.ribbon_rect;
        let h_scale = f.h_scale;
        // KaAppBar.cpp:25-58 — [📍 지역] 버튼 + [🔍 주소·지번 찾기] 입력칸
        let right_left = (ribbon_rect.left()
            + super::gui_ribbon_consts::ux_ribbon_appbar_start_x() * h_scale)
            .max(ribbon_rect.right() - 264.0);
        let right_rect = Rect::from_min_max(
            Pos2::new(right_left, ribbon_rect.top() + 1.0),
            Pos2::new(ribbon_rect.right() - 8.0, ribbon_rect.bottom() - 1.0),
        );
        let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(right_rect));
        right_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let search_id = crate::ribbon::search_edit_id();
            let search_margin = egui::Margin { left: 24, right: 6, top: 4, bottom: 4 };
            let resp = ui
                .add_sized(
                    [156.0, 32.0],
                    egui::TextEdit::singleline(&mut self.ribbon.app_bar.query)
                        .id(search_id)
                        .margin(search_margin)
                        .hint_text("주소·지번 찾기")
                        .align(egui::Align2::LEFT_CENTER),
                )
                .on_hover_text("도로명·지번으로 찾습니다 (예: 하회종가길 40) · Ctrl+F");
            // KaAppBar::focusSearch (KaAppBar.cpp:84-87): focus and selectAll.
            if std::mem::take(&mut self.ribbon.app_bar.focus_search) {
                resp.request_focus();
                let chars = self.ribbon.app_bar.query.chars().count();
                let mut state = egui::TextEdit::load_state(ui.ctx(), search_id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(chars),
                    )));
                state.store(ui.ctx(), search_id);
            }
            // Lucide "search" SVG icon centered inside the 24px left margin (`egui-0.31.1/src/widgets/text_edit/builder.rs:434`:
            // `resp.rect` is `outer_rect - margin`, so `resp.rect.left() - 12.0` sits cleanly left of typed text).
            {
                let search_ink = if resp.has_focus() {
                    ui_colors::gold_bright()
                } else {
                    ui_colors::ink_muted()
                };
                let _ = paint_svg_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(resp.rect.left() - f32::from(search_margin.left) * 0.5, resp.rect.center().y),
                        Vec2::splat(ui_colors::ICON_SM),
                    ),
                    "search",
                    search_ink,
                );
            }
            crate::ime_guard::refocus_if_ime_blocked(ui.ctx(), &resp);
            if resp.lost_focus() && crate::ime_guard::enter_confirmed(ui.ctx()) {
                self.run_app_bar_search();
            }
            let (reg_rect, reg_resp) =
                ui.allocate_exact_size(Vec2::new(76.0, 36.0), egui::Sense::click());
            self.ribbon.app_bar.region_button_rect = Some([
                reg_rect.min.x,
                reg_rect.min.y,
                reg_rect.max.x,
                reg_rect.max.y,
            ]);
            {
                let rp = ui.painter_at(reg_rect);
                let pressed = reg_resp.is_pointer_button_down_on();
                let hovered = reg_resp.hovered();
                let open = self.ribbon.app_bar.region_popup_open
                    || self.ribbon.app_bar.address_popup_open;
                let lift_dy = if (hovered || open) && !pressed {
                    -1.0
                } else if pressed {
                    0.5
                } else {
                    0.0
                };
                let fg = if open {
                    let bg = if pressed {
                        ui_colors::gold_deep()
                    } else if hovered {
                        ui_colors::gold_hover()
                    } else {
                        ui_colors::gold_solid()
                    };
                    rp.rect(
                        reg_rect,
                        ui_colors::RADIUS_CARD,
                        bg,
                        Stroke::new(1.5, ui_colors::gold_bright()),
                        egui::StrokeKind::Inside,
                    );
                    ui_colors::gold_ink()
                } else if pressed {
                    rp.rect(
                        reg_rect,
                        ui_colors::RADIUS_CARD,
                        ui_colors::gold_wash(),
                        Stroke::new(1.0, ui_colors::gold_bright()),
                        egui::StrokeKind::Inside,
                    );
                    ui_colors::gold_bright()
                } else if hovered {
                    rp.rect(
                        reg_rect,
                        ui_colors::RADIUS_CARD,
                        ui_colors::tile(),
                        Stroke::new(1.0, ui_colors::border_strong()),
                        egui::StrokeKind::Inside,
                    );
                    ui_colors::ink()
                } else {
                    ui_colors::glyph_idle()
                };
                // Lucide "region" SVG icon (`ribbon_icon_svg_part2.rs`, KaAppBar.cpp:32 16px).
                let _ = paint_svg_icon(
                    &rp,
                    Rect::from_center_size(
                        Pos2::new(reg_rect.left() + 18.0, reg_rect.center().y + lift_dy),
                        Vec2::splat(ui_colors::ICON_MD),
                    ),
                    "region",
                    fg,
                );
                rp.text(
                    Pos2::new(reg_rect.left() + 31.0, reg_rect.center().y + lift_dy * 0.4),
                    egui::Align2::LEFT_CENTER,
                    "지역",
                    egui::FontId::proportional(ui_colors::TYPE_BODY),
                    fg,
                );
            }
            if reg_resp
                .on_hover_text("전국 지도에서 지역 경계를 고른 뒤 지번으로 정확히 찾아갑니다")
                .clicked()
            {
                let was_open = self.ribbon.app_bar.region_popup_open || self.ribbon.app_bar.address_popup_open;
                if was_open {
                    self.close_region_popup();
                } else {
                    self.ribbon.app_bar.region_popup_open = true;
                    self.ribbon.app_bar.address_popup_open = false;
                    self.ribbon.app_bar.region_filter.clear();
                    self.ribbon.app_bar.region_search_status = None;
                    self.ribbon.app_bar.region_inline_hits.clear();
                    if self.ribbon.app_bar.selected_sido.is_empty() {
                        self.ribbon.app_bar.region_map_level = crate::ribbon::RegionMapLevel::Nation;
                    }
                    self.ensure_active_region_level_loaded();
                }
            }
        });
    }
}
