//! 지도 오버레이 — 우상단 줌 단추, 좌하단 도북 화살표·축척막대, 우하단 좌표격자.
//!
//! `gui_tab_map_canvas` 에서 300줄을 지키려고 나눴다. 캔버스 본문 뒤쪽 구간을
//! 그대로 옮겼고, 쓰던 지역변수(p·rect·is_style)는 인자로 받는다.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

use super::gui_tab_map_geom::{scale_bar_metres, scale_bar_tick_text};

impl StrataAppState {
    /// 줌 단추·도북 화살표·축척막대·좌표격자 컨트롤 (원문 캔버스 본문 뒤쪽).
    pub(crate) fn paint_map_overlays(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        rect: Rect,
    ) {
        // KaMapControls.cpp:70-109 — 우상단 + / − / 맞춤 버튼
        let surf = ui_colors::surface();
        let zoom_r = Rect::from_min_size(
            Pos2::new(rect.right() - 44.0, rect.top() + 12.0),
            Vec2::new(32.0, 96.0),
        );
        p.rect_filled(
            zoom_r,
            ui_colors::RADIUS_CTRL,
            Color32::from_rgba_unmultiplied(surf.r(), surf.g(), surf.b(), 246),
        );
        p.rect_stroke(
            zoom_r,
            ui_colors::RADIUS_CTRL,
            Stroke::new(1.0, ui_colors::border_strong()),
            egui::StrokeKind::Middle,
        );
        for (i, (sym, tip)) in [
            ("+", "확대 (마우스 휠을 앞으로)"),
            ("−", "축소 (마우스 휠을 뒤로)"),
            ("□", "조사구역이 화면에 꽉 차게 봅니다"),
        ]
        .into_iter()
        .enumerate()
        {
            let zr = Rect::from_min_size(
                Pos2::new(zoom_r.left(), zoom_r.top() + (i as f32) * 32.0),
                Vec2::new(32.0, 32.0),
            );
            let resp = ui
                .interact(zr, ui.scope_id().with(("map_zoom_btn", i)), egui::Sense::click())
                .on_hover_text(tip);
            let pressed = resp.is_pointer_button_down_on();
            if pressed {
                p.rect_filled(zr.shrink(1.0), ui_colors::RADIUS_MARK, ui_colors::gold_wash());
            } else if resp.hovered() {
                p.rect_filled(zr.shrink(1.0), ui_colors::RADIUS_MARK, ui_colors::hover());
            }
            if i > 0 {
                p.line_segment(
                    [
                        Pos2::new(zr.left() + 4.0, zr.top()),
                        Pos2::new(zr.right() - 4.0, zr.top()),
                    ],
                    Stroke::new(1.0, ui_colors::border()),
                );
            }
            p.text(
                zr.center(),
                egui::Align2::CENTER_CENTER,
                sym,
                FontId::proportional(15.0),
                if pressed { ui_colors::gold_bright() } else { ui_colors::ink() },
            );
            if resp.clicked() {
                let center_px = [
                    f64::from(rect.width()) * 0.5,
                    f64::from(rect.height()) * 0.5,
                ];
                // target/cpp-ref/src/app/KaMapControls.cpp:87-88 -> QgsMapCanvas::zoomIn / zoomOut
                // using qgis/zoom_factor = LayerOps::kWheelZoomFactor (target/cpp-ref/src/core/LayerOps.h:44).
                match i {
                    0 => self.home_map.viewport.zoom_at(crate::map_wheel_zoom::ZOOM_IN_MPP_FACTOR, center_px),
                    1 => self.home_map.viewport.zoom_at(crate::map_wheel_zoom::ZOOM_OUT_MPP_FACTOR, center_px),
                    _ => self.fit_to_survey_area(),
                }
            }
        }

        // KaMapScaleBar (KaMapControls.cpp:138-260) — 좌하단 도북 화살표 · 1·2·5 decade 축척 막대
        let bl = Pos2::new(rect.left() + 18.0, rect.bottom() - 20.0);
        let scale_bar = scale_bar_metres(self.home_map.viewport.meters_per_pixel).map(|round_m| {
            let per_pixel = self.home_map.viewport.meters_per_pixel.max(1e-6);
            let pixels = (round_m / per_pixel).clamp(40.0, 220.0) as f32;
            let sb = Rect::from_min_size(Pos2::new(bl.x + 48.0, bl.y - 4.0), Vec2::new(pixels, 6.0));
            (round_m, sb)
        });
        let pill_right = scale_bar.map_or(bl.x + 44.0, |(_, sb)| sb.right() + 10.0);
        let scale_pill = Rect::from_min_max(
            Pos2::new(rect.left() + 12.0, rect.bottom() - 40.0),
            Pos2::new(pill_right, rect.bottom() - 10.0),
        );
        p.rect_filled(
            scale_pill,
            ui_colors::RADIUS_CTRL,
            Color32::from_rgba_unmultiplied(surf.r(), surf.g(), surf.b(), 236),
        );
        p.rect_stroke(
            scale_pill,
            ui_colors::RADIUS_CTRL,
            Stroke::new(1.0, ui_colors::border_strong()),
            egui::StrokeKind::Middle,
        );
        let ink = ui_colors::ink();
        p.text(
            bl,
            egui::Align2::LEFT_CENTER,
            "▲ 도북",
            FontId::proportional(11.0),
            ink,
        );
        if let Some((round_m, sb)) = scale_bar {
            // 인쇄 축척 막대처럼 진한 칸·밝은 칸을 번갈아 네 칸
            let quarter = sb.width() / 4.0;
            for i in 0..4 {
                p.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(sb.left() + quarter * i as f32, sb.top()),
                        Vec2::new(quarter, sb.height()),
                    ),
                    0.0,
                    if i % 2 == 0 { ink } else { surf },
                );
            }
            p.rect_stroke(sb, 0.0, Stroke::new(1.0, ink), egui::StrokeKind::Middle);
            let (start_txt, mid_txt, end_txt) = scale_bar_tick_text(round_m);
            let tick_font = FontId::monospace(10.0);
            p.text(
                Pos2::new(sb.left(), sb.top() - 7.0),
                egui::Align2::LEFT_CENTER,
                start_txt,
                tick_font.clone(),
                ink,
            );
            p.text(
                Pos2::new(sb.center().x, sb.top() - 7.0),
                egui::Align2::CENTER_CENTER,
                mid_txt,
                tick_font.clone(),
                ink,
            );
            p.text(
                Pos2::new(sb.right(), sb.top() - 7.0),
                egui::Align2::RIGHT_CENTER,
                end_txt,
                tick_font,
                ink,
            );
        }

        // 3. KaShellGridControls (KaShellGridControls.cpp:41-193) — 우하단 좌표격자 토글 · 격자 종류 · 간격 선택 · 라벨 표시 · 선 색상
        self.paint_shell_grid_controls(ctx, ui, p, rect);
    }
}
