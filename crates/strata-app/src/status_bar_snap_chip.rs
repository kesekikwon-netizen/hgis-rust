//! Status bar snap toggle chip (`자석 켬`/`자석 끔`) and map rendering pause toggle (`지도갱신 켜짐`/`지도갱신 멈춤`)
//! (`target/cpp-ref/src/app/KaStatusBar.cpp:48-52,121-150`, `MainWindow.cpp:717-721`).

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;

impl StrataAppState {
    /// Toggle snapping state and synchronize marker cleanup + status message
    /// (`KaSnapSettingsWidget.cpp`, `KaStatusBar.cpp:144-150`).
    pub(crate) fn toggle_snap_enabled(&mut self) {
        self.home_map.cad.snap_enabled = !self.home_map.cad.snap_enabled;
        if !self.home_map.cad.snap_enabled {
            self.clear_map_snap_state();
        }
        self.show_status_message(if self.home_map.cad.snap_enabled {
            "자석 켜짐 — 조사 도형·지적 선에 붙습니다. 위성 그림은 제외"
        } else {
            "자석 꺼짐"
        });
    }

    /// Status bar snap chip (`KaStatusBar.cpp:48-52,144-150`): Accent when on, Neutral when off, clickable toggle.
    pub(crate) fn render_status_snap_chip(&mut self, ui: &mut egui::Ui) {
        let on = self.home_map.cad.snap_enabled;
        let (label, fill, stroke_col, ink) = if on {
            (
                "자석 켬",
                Color32::from_rgb(252, 240, 235),
                Color32::from_rgb(181, 87, 58),
                Color32::from_rgb(156, 74, 47),
            )
        } else {
            (
                "자석 끔",
                Color32::WHITE,
                Color32::from_rgb(185, 182, 172),
                Color32::from_rgb(94, 93, 89),
            )
        };
        let text = if on {
            egui::RichText::new(label).size(11.5).strong().color(ink)
        } else {
            egui::RichText::new(label).size(11.5).color(ink)
        };
        let btn = egui::Button::new(text)
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke_col))
            .corner_radius(4.0)
            .min_size(Vec2::new(58.0, 22.0));
        let resp = ui
            .push_id(egui::Id::new("ka_status_snap_chip_scope"), |ui| {
                let r = ui.add(btn);
                // Stable deterministic id for headless UI tests and accessibility
                let _ = ui.interact(r.rect, egui::Id::new("ka_status_snap_chip"), egui::Sense::hover());
                r
            })
            .inner
            .on_hover_text("누르면 자석(스냅)을 켜거나 끕니다. 그리기 도구 줄의 자석 설정에서 바꿀 수도 있습니다.");
        if resp.clicked() {
            self.toggle_snap_enabled();
            ui.ctx().request_repaint();
        }
    }

    /// Status bar map-rendering pause toggle (`KaStatusBar.cpp:121-134`, `MainWindow.cpp:717-721`).
    pub(crate) fn render_status_render_toggle(&mut self, ui: &mut egui::Ui) {
        let on = self.map_rendering_enabled;
        let lbl = if on { "지도갱신 켜짐" } else { "지도갱신 멈춤" };
        let col = if on { Color32::from_rgb(75, 74, 70) } else { Color32::from_rgb(181, 87, 58) };
        let text = if on {
            egui::RichText::new(lbl).size(11.5).color(col)
        } else {
            egui::RichText::new(lbl).size(11.5).strong().color(col)
        };
        let resp = ui
            .add(egui::Button::new(text).frame(false))
            .on_hover_text("지도 다시 그리기를 잠시 멈춥니다. 레이어를 여러 개 켜고 끌 때 편합니다.");
        let _ = ui.interact(resp.rect, egui::Id::new("ka_status_render_toggle"), egui::Sense::hover());
        if resp.clicked() {
            self.map_rendering_enabled = !self.map_rendering_enabled;
            if !self.map_rendering_enabled {
                self.clear_map_snap_state();
            }
            ui.ctx().request_repaint();
        }
    }

    /// Canvas notice while `map_rendering_enabled == false` (`MainWindow.cpp:717-721`).
    pub(crate) fn paint_map_render_paused(&self, p: &egui::Painter, rect: Rect) {
        let msg = "지도갱신 멈춤 — 상태줄에서 「지도갱신 멈춤」을 다시 누르면 지도를 다시 그립니다.";
        let galley = p.layout_no_wrap(msg.to_owned(), FontId::proportional(12.5), Color32::from_rgb(75, 74, 70));
        let pad = Vec2::new(16.0, 10.0);
        let box_rect = Rect::from_center_size(rect.center(), galley.size() + pad * 2.0);
        p.rect_filled(box_rect, 8.0, Color32::from_rgba_unmultiplied(248, 246, 240, 246));
        p.rect_stroke(box_rect, 8.0, Stroke::new(1.0, Color32::from_rgb(185, 182, 172)), egui::StrokeKind::Middle);
        p.galley(
            Pos2::new(box_rect.center().x - galley.size().x * 0.5, box_rect.center().y - galley.size().y * 0.5),
            galley,
            Color32::from_rgb(75, 74, 70),
        );
    }
}
