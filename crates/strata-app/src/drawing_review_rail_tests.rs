//! Rail and QMenu ownership, target/cpp-ref/src/app/KaLayerOpacityRail.cpp:18-28,229-260; KaDrawingStudio.cpp:318-350.
use super::*;
use crate::gui_theme_fonts::ui_colors;

fn rail(h: &mut Harness) -> Rect {
    let surf = ui_colors::surface();
    let card_fill = egui::Color32::from_rgba_unmultiplied(surf.r(), surf.g(), surf.b(), 246);
    h.frame(vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.fill == card_fill => Some(r.rect),
            _ => None,
        })
        .expect("painted drawing rail")
}

#[test]
fn second_review_rail_hover_keeps_menu_until_outside_click_and_cannot_open_one() {
    let mut h = start();
    let before = map_history(&h);
    let card = rail(&mut h);
    let center = map(&h).center();
    drag(
        &mut h,
        card.min + egui::vec2(5.0, 5.0),
        center - card.center(),
    );
    let card = rail(&mut h);
    assert!(
        map(&h).contains(card.center()),
        "rail must actually cover the map in this regression"
    );
    let at = map(&h).right_top() + egui::vec2(-12.0, 12.0);
    assert!(!card.contains(at));
    h.press(at, PointerButton::Secondary);
    assert!(text(&mut h, "그린 것 가운데로"));
    h.frame(vec![Event::PointerMoved(card.center())]);
    assert!(h.app.drawing.rail_pointer_owns, "actual rail hover owner");
    assert!(
        h.app.drawing.context_menu_pos.is_some(),
        "hover closed the open menu"
    );
    assert!(text(&mut h, "그린 것 가운데로"));
    h.save("wu14-review2-menu-rail-hover");
    h.press(card.center(), PointerButton::Primary);
    assert!(
        h.app.drawing.context_menu_pos.is_none(),
        "outside press must dismiss"
    );
    h.press(card.center(), PointerButton::Secondary);
    assert!(
        h.app.drawing.context_menu_pos.is_none(),
        "rail opened a new menu over the map"
    );
    assert!(!text(&mut h, "그린 것 가운데로"));
    assert_eq!(map_history(&h), before);
}
