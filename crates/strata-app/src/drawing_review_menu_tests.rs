use super::*;
use crate::gui_theme_fonts::ui_colors;

#[test]
fn review_context_rows_are_flat_full_width_and_hoverable() {
    for width in [800, 1680] {
        let mut h = start();
        h.size = [width, if width == 800 { 600 } else { 960 }];
        for _ in 0..3 {
            h.frame(vec![]);
        }
        let at = map(&h).center();
        h.press(at, PointerButton::Secondary);
        let label = menu_point(&mut h, "지도 조정");
        let far_right = label + egui::vec2(100.0, 0.0);
        h.frame(vec![Event::PointerMoved(far_right)]);
        let output = h.frame(vec![]);
        let row = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r)
                    if r.fill == ui_colors::hover()
                        && r.rect.contains(far_right) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("full-width flat menu hover row");
        assert_eq!(
            row.height(),
            24.0,
            "existing common popup uses 24 logical-pixel rows"
        );
        let next = menu_point(&mut h, "그린 것 가운데로");
        h.frame(vec![Event::PointerMoved(next)]);
        let output = h.frame(vec![]);
        let next_row = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r)
                    if r.fill == ui_colors::hover()
                        && r.rect.contains(next) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("second flat row");
        assert_eq!(next_row.width(), row.width(), "uniform full-width rows");
        assert_eq!(next_row.top(), row.bottom(), "zero vertical row spacing");
        h.save(&format!("wu14-review-flat-{width}"));
        h.press(far_right, PointerButton::Primary);
        assert!(
            h.app.drawing.map_adjust_active,
            "row's right side must activate it"
        );
    }
}

#[test]
fn review_context_menu_keeps_four_pixel_viewport_margin() {
    for width in [800, 1680] {
        let mut h = start();
        h.size = [width, if width == 800 { 600 } else { 960 }];
        for _ in 0..3 {
            h.frame(vec![]);
        }
        h.app.drawing.context_menu_pos = Some(h.ctx.content_rect().max - egui::vec2(1.0, 1.0));
        for _ in 0..3 {
            h.frame(vec![]);
        }
        let rect = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::unique("drawing_map_context_menu").with(0)))
            .expect("common popup's rendered area");
        assert!(
            h.ctx.content_rect().shrink(4.0).contains_rect(rect),
            "menu exceeded the four-pixel inset: {rect:?}"
        );
        h.save(&format!("wu14-review-edge-{width}"));
    }
}
