//! 도면 용지 한 장의 바깥 틀·축척 계산, 무제한 줌·중간버튼 패닝, 구간 호출 순서.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

use super::gui_tab_drawing_frame::SheetFrame;

const SHEET_VIEW_ZOOM_MIN: f32 = 0.05;
const SHEET_VIEW_ZOOM_MAX: f32 = 40.0;

impl StrataAppState {
    /// Resets the Drawing Studio interactive viewport zoom and pan to the default 1.0x fit view.
    pub(crate) fn reset_sheet_view_transform(&mut self) {
        self.drawing.sheet_view_zoom = 1.0;
        self.drawing.sheet_view_pan_px = [0.0, 0.0];
        self.drawing.sheet_middle_panning = false;
    }

    /// Handles unclamped middle-mouse drag panning and cursor-anchored wheel zooming on the desk.
    fn handle_sheet_view_zoom_and_pan(
        &mut self,
        ui: &egui::Ui,
        interact_rect: Rect,
        fit_center: Pos2,
        ui_disabled: bool,
    ) {
        if !self.drawing.sheet_view_zoom.is_finite() || self.drawing.sheet_view_zoom <= 0.0 {
            self.drawing.sheet_view_zoom = 1.0;
        }
        if !self.drawing.sheet_view_pan_px[0].is_finite()
            || !self.drawing.sheet_view_pan_px[1].is_finite()
        {
            self.drawing.sheet_view_pan_px = [0.0, 0.0];
        }

        let (mid_pressed, mid_down, focused, hover_pos, press_origin, delta) = ui.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Middle),
                i.pointer.button_down(egui::PointerButton::Middle),
                i.focused,
                i.pointer.hover_pos(),
                i.pointer.press_origin(),
                i.pointer.delta(),
            )
        });
        if ui_disabled || !focused || !mid_down {
            self.drawing.sheet_middle_panning = false;
        } else if mid_pressed
            && !self.drawing.rail_pointer_owns
            && press_origin.or(hover_pos).is_some_and(|p| interact_rect.contains(p))
        {
            self.drawing.sheet_middle_panning = true;
        }
        if self.drawing.sheet_middle_panning && mid_down {
            self.drawing.sheet_view_pan_px[0] += delta.x;
            self.drawing.sheet_view_pan_px[1] += delta.y;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }

        let can_wheel_zoom = !ui_disabled
            && !self.drawing.map_adjust_active
            && !self.drawing.rail_pointer_owns
            && self.drawing.context_menu_pos.is_none()
            && !self.app_popup_menu_open()
            && !self.ribbon.app_bar.address_popup_open
            && !egui::Popup::is_any_open(ui.ctx());
        if !can_wheel_zoom {
            return;
        }
        let Some(cursor) = hover_pos.filter(|p| interact_rect.contains(*p)) else {
            return;
        };
        let Some(wheel_mpp) = crate::map_wheel_zoom::wheel_mpp_factor_of_frame(ui) else {
            return;
        };
        let old_zoom = self.drawing.sheet_view_zoom;
        let new_zoom = (old_zoom / (wheel_mpp as f32)).clamp(SHEET_VIEW_ZOOM_MIN, SHEET_VIEW_ZOOM_MAX);
        if (new_zoom - old_zoom).abs() < 1e-6 {
            return;
        }
        let ratio = new_zoom / old_zoom;
        let pan = Vec2::from(self.drawing.sheet_view_pan_px);
        let sheet_center_old = fit_center + pan;
        let new_pan = (cursor - fit_center) - (cursor - sheet_center_old) * ratio;
        self.drawing.sheet_view_zoom = new_zoom;
        self.drawing.sheet_view_pan_px = [new_pan.x, new_pan.y];
    }

    /// 용지 사각형을 잡고 조판 구간들을 순서대로 그린다.
    pub(crate) fn paint_drawing_sheet(&mut self, ui: &mut egui::Ui) {
        // Child popup windows keep their own input (target/cpp-ref/src/app/KaDrawingStudioSheets.cpp:81-115,160-165).
        let ui_disabled = self.modal_window_open()
            || self.modals.active.is_some()
            || self.drawing.sheet_set_menu_open;
        if ui_disabled {
            ui.disable();
        }
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        let p = ui.painter_at(rect);
        // Desk backdrop around the white printed sheet (adapts across Dark/White/Gray themes).
        p.rect_filled(rect, 0.0, ui_colors::abyss());
        // The card replaces the fixed hint. Own the press before the sheet map can pan (`KaDrawingStudio.cpp:1191-1197`).
        self.sync_drawing_rail_layer(ui.ctx());
        let rail_owns = self.handle_drawing_opacity_pointer(ui, rect);
        self.drawing.rail_pointer_owns = rail_owns;

        // 1. 용지(mm) 비율에 맞춘 1.0x 기준 축척과 인터랙티브 줌/패닝 적용 사각형
        let paper_w_mm = (self.drawing.sheet.width_mm.max(100.0)) as f32;
        let paper_h_mm = (self.drawing.sheet.height_mm.max(100.0)) as f32;
        let compact_v = rect.height() < 460.0;
        let top_bound = if compact_v { rect.top() + 8.0 } else { rect.top() + 48.0 };
        let toolbar_h = if compact_v { 34.0 } else { 42.0 };
        let bottom_bound = (rect.bottom() - toolbar_h - 16.0).max(top_bound + 120.0);
        let avail_w = (rect.width() - 28.0).max(80.0);
        let avail_h = (bottom_bound - top_bound).max(80.0);
        let fit_px_per_mm = (avail_w / paper_w_mm).min(avail_h / paper_h_mm).clamp(0.25, 3.2);
        let fit_center = Pos2::new(rect.center().x, 0.5 * (top_bound + bottom_bound));

        // Exclude bottom 7-button toolbar and active top map-adjust bar from sheet hit-testing.
        let interact_top = if self.drawing.map_adjust_active { (rect.top() + 42.0).min(rect.bottom()) } else { rect.top() };
        let interact_bottom = (rect.bottom() - toolbar_h - 6.0).max(interact_top);
        let interact_rect = Rect::from_min_max(
            Pos2::new(rect.left(), interact_top),
            Pos2::new(rect.right(), interact_bottom),
        );
        self.handle_sheet_view_zoom_and_pan(ui, interact_rect, fit_center, ui_disabled);

        let view_zoom = self.drawing.sheet_view_zoom;
        let pan = Vec2::from(self.drawing.sheet_view_pan_px);
        let is_default_view = (view_zoom - 1.0).abs() < 1e-4 && pan.x.abs() < 1e-3 && pan.y.abs() < 1e-3;
        let px_per_mm = fit_px_per_mm * view_zoom;
        let sheet_w = paper_w_mm * px_per_mm;
        let sheet_h = paper_h_mm * px_per_mm;
        let raw_sheet_rect = Rect::from_center_size(fit_center + pan, Vec2::new(sheet_w, sheet_h));
        let sheet_rect = if is_default_view {
            Rect::from_min_max(
                Pos2::new(raw_sheet_rect.left().max(rect.left()), raw_sheet_rect.top().max(rect.top())),
                Pos2::new(raw_sheet_rect.right().min(rect.right()), raw_sheet_rect.bottom().min(bottom_bound.min(rect.bottom()))),
            )
        } else {
            raw_sheet_rect
        };
        let shadow_alpha = if ui_colors::active_theme().is_dark() { 120 } else { 42 };
        p.rect_filled(sheet_rect.translate(Vec2::new(4.0, 5.0)), 1.0, Color32::from_black_alpha(shadow_alpha));
        p.rect_filled(sheet_rect, 1.0, Color32::WHITE);
        p.rect_stroke(sheet_rect, 1.0, Stroke::new(1.0, ui_colors::border_strong()), egui::StrokeKind::Middle);

        let chrome = self.drawing.sheet.standard_chrome();
        let map_frame = if self.drawing.sheet.map_frame.is_valid() {
            self.drawing.sheet.map_frame
        } else {
            chrome.map
        };
        let map_rect = super::gui_tab_drawing_frame::mm_to_rect(sheet_rect, px_per_mm, map_frame);
        self.open_sheet_context_menu(ui, interact_rect, map_rect.intersect(interact_rect));
        self.adjust_sheet_map(ui, map_rect, map_rect.intersect(interact_rect), px_per_mm);
        crate::basemap_tile_key::set_sheet_drag_in_progress(
            ui.ctx(),
            self.drawing.sheet_middle_panning || self.drawing.map_adjust_dragging,
        );
        let item_interaction = self.handle_sheet_item_interactions(ui, sheet_rect, px_per_mm, interact_rect);
        // Keep `screen_px_per_mm` strictly at the 1.0x fit scale for print/PDF consistency.
        self.drawing.screen_px_per_mm = Some(fit_px_per_mm);
        self.drawing.paper_on_screen = Some([sheet_rect, map_rect]);
        self.drawing.item_rects.clear();
        self.drawing.item_base_mm.clear();
        self.drawing.legend_row_rects.clear();
        self.drawing.legend_row_rects_mm.clear();
        let mut f = self.sheet_frame_for_view(
            rect,
            interact_rect,
            sheet_rect,
            px_per_mm,
            fit_px_per_mm,
            true,
            p.clone(),
            compact_v,
        );
        // The editor includes the pasteboard (clipped strictly to desk `rect`).
        f.sheet_p = f.p.clone();
        let resolved_legend = self.resolve_sheet_legend(&f);
        self.paint_sheet_map_layers_with(&f, Some(&resolved_legend));
        self.paint_sheet_grid(&f);
        self.paint_sheet_legend_with(&f, Some(&resolved_legend));
        self.paint_sheet_chrome(&f);
        self.paint_sheet_coord_points(&f);
        self.paint_sheet_item_overlays(&f, item_interaction);
        self.paint_sheet_toolbar(ui, &f);
        self.paint_sheet_popups(ui, &f);
        let ctx = ui.ctx().clone();
        self.paint_drawing_opacity_rail(&ctx, ui, &p, rect);
        self.paint_sheet_context_menu(ui);
    }

    /// Offscreen/print `SheetFrame` builder (1.0x fit scale, non-interactive).
    pub(crate) fn sheet_frame_for(&mut self, rect: Rect, sheet_rect: Rect, px_per_mm: f32, p: egui::Painter, compact_v: bool) -> SheetFrame {
        self.sheet_frame_for_view(rect, rect, sheet_rect, px_per_mm, px_per_mm, false, p, compact_v)
    }

    #[allow(clippy::too_many_arguments)]
    fn sheet_frame_for_view(
        &mut self,
        rect: Rect,
        interact_rect: Rect,
        sheet_rect: Rect,
        px_per_mm: f32,
        fit_px_per_mm: f32,
        interactive: bool,
        p: egui::Painter,
        compact_v: bool,
    ) -> SheetFrame {
        let sheet_p = p.with_clip_rect(sheet_rect.intersect(rect));
        let chrome = self.drawing.sheet.standard_chrome();
        let map_frame = if self.drawing.sheet.map_frame.is_valid() {
            self.drawing.sheet.map_frame
        } else {
            chrome.map
        };
        let map_rect = super::gui_tab_drawing_frame::mm_to_rect(sheet_rect, px_per_mm, map_frame);
        let (map_bg, [scx, scy]) = {
            let rs = &self.home_map.real_survey;
            let map_bg = if rs.is_layer_visible("지형 음영") || rs.is_layer_visible("지표모델(DSM) 30m · Coperni...") {
                Color32::from_rgb(241, 244, 235)
            } else {
                Color32::from_rgb(252, 251, 248)
            };
            (map_bg, self.sheet_map_center())
        };
        sheet_p.rect_filled(map_rect, 0.0, map_bg);
        let scale_denom = f64::from(self.drawing.sheet.scale_denominator.max(1));
        let px_per_meter = (1000.0 / scale_denom) * f64::from(px_per_mm);
        let half_w_m = f64::from(map_rect.width()) * 0.5 / px_per_meter.max(1e-6) + 250.0;
        let half_h_m = f64::from(map_rect.height()) * 0.5 / px_per_meter.max(1e-6) + 250.0;
        let ink = Color32::from_rgb(17, 24, 39);
        let mc = map_rect.center();
        let map_p = sheet_p.with_clip_rect(map_rect.intersect(rect));
        let view_zoom = (px_per_mm / fit_px_per_mm.max(1e-4)).max(SHEET_VIEW_ZOOM_MIN);
        SheetFrame {
            sheet_rect,
            map_rect,
            map_frame,
            px_per_mm,
            fit_px_per_mm,
            view_zoom,
            px_per_meter,
            scale_denom,
            mc,
            scx,
            scy,
            half_w_m,
            half_h_m,
            chrome,
            ink,
            rect,
            interact_rect,
            interactive,
            p,
            sheet_p,
            map_p,
            compact_v,
        }
    }
}
