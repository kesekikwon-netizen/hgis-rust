//! `KaDrawGuideBand.cpp:55-69` — `[↶]` · `[↷]` 아이콘 단추 쌍.
//! 평상시 사각 테두리 없이 떠 있는 화살표로 그리고, 마우스가 올라가거나 눌릴 때만 둥근 프레임이 나타난다.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;

fn paint_curved_arrow(p: &egui::Painter, c: Pos2, dir: f32, col: Color32, width: f32) {
    let s = Stroke::new(width, col);
    p.line_segment([Pos2::new(c.x - 6.0 * dir, c.y - 2.0), Pos2::new(c.x + 3.0 * dir, c.y - 2.0)], s);
    p.line_segment([Pos2::new(c.x + 3.0 * dir, c.y - 2.0), Pos2::new(c.x + 6.0 * dir, c.y + 1.0)], s);
    p.line_segment([Pos2::new(c.x + 6.0 * dir, c.y + 1.0), Pos2::new(c.x + 3.0 * dir, c.y + 5.0)], s);
    p.line_segment([Pos2::new(c.x + 3.0 * dir, c.y + 5.0), Pos2::new(c.x - 3.0 * dir, c.y + 5.0)], s);
    p.line_segment([Pos2::new(c.x - 6.0 * dir, c.y - 2.0), Pos2::new(c.x - 2.5 * dir, c.y - 5.5)], s);
    p.line_segment([Pos2::new(c.x - 6.0 * dir, c.y - 2.0), Pos2::new(c.x - 2.5 * dir, c.y + 1.5)], s);
}

fn paint_floating_arrow_button(
    p: &egui::Painter,
    rect: Rect,
    dir: f32,
    hovered: bool,
    pressed: bool,
) {
    if hovered || pressed {
        let box_r = rect.shrink(1.0);
        let fill = if pressed {
            Color32::from_rgba_unmultiplied(232, 229, 220, 240)
        } else {
            Color32::from_rgba_unmultiplied(250, 249, 245, 236)
        };
        p.rect_filled(
            box_r.translate(Vec2::new(0.0, 1.5)),
            6.0,
            Color32::from_black_alpha(22),
        );
        p.rect_filled(box_r, 6.0, fill);
        p.rect_stroke(
            box_r,
            6.0,
            Stroke::new(1.0, Color32::from_rgb(176, 172, 162)),
            egui::StrokeKind::Inside,
        );
    }
    let lift_dy = if hovered && !pressed {
        -1.3
    } else if pressed {
        0.5
    } else {
        -0.3
    };
    let c = rect.center();
    // Soft ambient + crisp drop shadow for floating depth over both map tiles and light canvas.
    paint_curved_arrow(
        p,
        c + Vec2::new(0.0, 2.0),
        dir,
        Color32::from_rgba_unmultiplied(28, 26, 22, 34),
        2.6,
    );
    paint_curved_arrow(
        p,
        c + Vec2::new(0.0, 1.0),
        dir,
        Color32::from_rgba_unmultiplied(28, 26, 22, 52),
        1.9,
    );
    paint_curved_arrow(p, c + Vec2::new(0.0, lift_dy), dir, Color32::from_rgb(45, 44, 40), 1.6);
}

/// `KaDrawGuideBand.cpp:55-69` — `[↶]` · `[↷]` 정사각형 아이콘 버튼 쌍 (68×34, 실제 undo/redo 호출)
impl StrataAppState {
    pub(crate) fn paint_undo_redo_pill(&mut self, ui: &mut egui::Ui, p: &egui::Painter, min: Pos2) {
        let ur_r = Rect::from_min_size(min, Vec2::new(68.0, 34.0));
        let undo_r = Rect::from_min_max(ur_r.min, Pos2::new(ur_r.center().x, ur_r.max.y));
        let redo_r = Rect::from_min_max(Pos2::new(ur_r.center().x, ur_r.min.y), ur_r.max);

        let undo_resp = ui
            .interact(undo_r, ui.id().with("ka_canvas_undo_btn"), egui::Sense::click())
            .on_hover_text("마지막 그리기·정점·삭제를 되돌립니다 (Ctrl+Z)");
        let redo_resp = ui
            .interact(redo_r, ui.id().with("ka_canvas_redo_btn"), egui::Sense::click())
            .on_hover_text("다시 실행 (Ctrl+Y) — 되돌린 편집을 다시 적용합니다");

        paint_floating_arrow_button(
            p,
            undo_r,
            1.0,
            undo_resp.hovered(),
            undo_resp.is_pointer_button_down_on(),
        );
        paint_floating_arrow_button(
            p,
            redo_r,
            -1.0,
            redo_resp.hovered(),
            redo_resp.is_pointer_button_down_on(),
        );

        if undo_resp.clicked() {
            // KaDrawGuideBand::setActions(m_actUndo, m_actRedo) — Ctrl+Z 와 같은 undoMapAction.
            self.undo_map_action();
        }
        if redo_resp.clicked() {
            self.redo_map_action();
        }
    }
}
