//! Cross-review regressions, target/cpp-ref/src/app/KaDrawingStudio.cpp:1806-1885,3195-3211,3476-3531.
use super::super::*;

#[path = "drawing_review_escape_tests.rs"]
mod escape;
#[path = "drawing_review_history_tests.rs"]
mod history;
#[path = "drawing_review_menu_tests.rs"]
mod menu;
#[path = "drawing_review_modal_tests.rs"]
mod modal;
#[path = "drawing_review_rail_tests.rs"]
mod rail;

fn key_event(key: Key, modifiers: Modifiers, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn down(h: &mut Harness, k: Key, modifiers: Modifiers) {
    h.frame_with_modifiers(vec![key_event(k, modifiers, true)], modifiers);
}

fn up(h: &mut Harness, k: Key, modifiers: Modifiers) {
    h.frame_with_modifiers(vec![key_event(k, modifiers, false)], modifiers);
}

fn click_with_undo(h: &mut Harness, title: &str) {
    let at = h.point_at(title);
    click_at_with_undo(h, at);
}

fn click_at_with_undo(h: &mut Harness, at: Pos2) {
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]);
    h.frame_with_modifiers(
        vec![
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::CTRL,
            },
            key_event(Key::Z, Modifiers::CTRL, true),
        ],
        Modifiers::CTRL,
    );
    up(h, Key::Z, Modifiers::CTRL);
}

fn menu_point(h: &mut Harness, title: &str) -> Pos2 {
    h.frame(vec![])
        .shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == title => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
        .expect("foreground menu action")
}

fn move_legend(h: &mut Harness) {
    let from = item(h, SheetItem::Legend).center();
    drag(h, from, egui::vec2(-30.0, 15.0));
    assert!(!h.app.drawing.item_offsets_mm.is_empty());
}
