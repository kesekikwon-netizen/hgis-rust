//! 앱바 — [📍 지역] 단추 + [🔍 주소·지번 찾기] 입력칸 (C++ `KaAppBar.cpp:25-58`).

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;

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
            let search_placeholder = if self.display_options.paper_look {
                "주소·지번 찾기"
            } else {
                "도로명·지번 (예: 하회종가길 40)  Ctrl+F"
            };
            let search_id = crate::ribbon::search_edit_id();
            let resp = ui
                .add_sized(
                    [156.0, 32.0],
                    egui::TextEdit::singleline(&mut self.ribbon.app_bar.query)
                        .id(search_id)
                        .hint_text(format!("     {search_placeholder}"))
                        .vertical_align(egui::Align::Center),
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
            // 검색칸 안쪽 왼쪽 돋보기 아이콘(16px, KaAppBar.cpp:41)
            {
                let sp = ui.painter();
                let c = Pos2::new(resp.rect.left() + 12.0, resp.rect.center().y - 1.0);
                let ink = Color32::from_rgb(94, 93, 89);
                sp.circle_stroke(c, 4.8, Stroke::new(1.5, ink));
                sp.line_segment(
                    [
                        Pos2::new(c.x + 3.4, c.y + 3.4),
                        Pos2::new(c.x + 7.2, c.y + 7.2),
                    ],
                    Stroke::new(1.6, ink),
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
                let active_or_hover = reg_resp.hovered()
                    || pressed
                    || self.ribbon.app_bar.region_popup_open
                    || self.ribbon.app_bar.address_popup_open;
                let lift_dy = if active_or_hover && !pressed {
                    -1.2
                } else if pressed {
                    0.5
                } else {
                    -0.3
                };
                if active_or_hover {
                    let bg = if pressed {
                        Color32::from_rgb(232, 229, 220)
                    } else {
                        Color32::from_rgb(240, 238, 230)
                    };
                    let border_col = Color32::from_rgb(181, 87, 58);
                    rp.rect_filled(
                        reg_rect.translate(Vec2::new(0.0, 1.5)),
                        8.0,
                        Color32::from_black_alpha(18),
                    );
                    rp.rect_filled(reg_rect, 8.0, bg);
                    rp.rect_stroke(
                        reg_rect,
                        8.0,
                        Stroke::new(1.0, border_col),
                        egui::StrokeKind::Inside,
                    );
                }
                // 지도 핀 아이콘 (KaIcons "gps", 16px, KaAppBar.cpp:32) — 부드러운 그림자로 떠있는 느낌
                let draw_pin = |c: Pos2, col: Color32, w: f32| {
                    rp.circle_stroke(c, 4.5, Stroke::new(w, col));
                    rp.circle_filled(c, 1.6, col);
                    rp.line_segment(
                        [Pos2::new(c.x - 3.2, c.y + 3.2), Pos2::new(c.x, c.y + 8.0)],
                        Stroke::new(w, col),
                    );
                    rp.line_segment(
                        [Pos2::new(c.x + 3.2, c.y + 3.2), Pos2::new(c.x, c.y + 8.0)],
                        Stroke::new(w, col),
                    );
                };
                let pin_base = Pos2::new(reg_rect.left() + 19.0, reg_rect.center().y - 2.0);
                draw_pin(
                    pin_base + Vec2::new(0.0, 1.4),
                    Color32::from_rgba_unmultiplied(32, 30, 26, 32),
                    1.8,
                );
                draw_pin(
                    pin_base + Vec2::new(0.0, lift_dy),
                    Color32::from_rgb(80, 79, 75),
                    1.5,
                );
                rp.text(
                    Pos2::new(reg_rect.left() + 31.0, reg_rect.center().y + lift_dy * 0.4),
                    egui::Align2::LEFT_CENTER,
                    "지역",
                    egui::FontId::proportional(13.0),
                    Color32::from_rgb(20, 20, 19),
                );
            }
            if reg_resp
                .on_hover_text("시·도를 고른 뒤 시·군·동과 지번으로 찾아갑니다")
                .clicked()
            {
                self.ribbon.app_bar.region_popup_open = !self.ribbon.app_bar.region_popup_open;
                if self.ribbon.app_bar.region_popup_open {
                    self.ribbon.app_bar.address_popup_open = false;
                }
            }
        });
    }
}
