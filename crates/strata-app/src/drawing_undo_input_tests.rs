//! Sheet focus and native move history, target/cpp-ref/src/app/KaDrawingStudio.cpp:3362-3407,3476-3531.
use super::*;

#[path = "drawing_review_input_tests.rs"]
mod review;

#[test]
fn drawing_undo_restores_each_completed_move_before_placement_and_map_edits() {
    let mut h = start();
    let before = map_history(&h);
    click_text(&mut h, "≡  범례");
    let original = item(&h, SheetItem::Legend);
    drag(&mut h, original.center(), egui::vec2(-30.0, 20.0));
    let first = h.app.drawing.item_offsets_mm.clone();
    let next = item(&h, SheetItem::Legend).center();
    drag(&mut h, next, egui::vec2(-20.0, 10.0));
    assert_ne!(h.app.drawing.item_offsets_mm, first);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(
        h.app.drawing.item_offsets_mm, first,
        "one Undo per gesture, not per frame"
    );
    assert_eq!(h.app.status_left_message(), "한 단계 되돌렸습니다.");
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(h.app.drawing.item_offsets_mm.is_empty());
    assert_eq!(
        item(&h, SheetItem::Legend),
        original,
        "Undo restores the painted bounds exactly at the same paper scale"
    );
    assert!(h.app.drawing.sheet.legend_visible);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(!h.app.drawing.sheet.legend_visible);
    assert_eq!(
        h.app.status_left_message(),
        "방금 넣은 항목을 되돌렸습니다."
    );
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(h.app.status_left_message(), "되돌릴 것이 없습니다.");
    assert!(
        map_history(&h) == before,
        "sheet Undo cannot undo the map edit"
    );
    h.save("wu14-decoration-undone");
}

#[test]
fn drawing_undo_empty_history_consumes_ctrl_z_with_map_history_still_present() {
    let mut h = start();
    let before = map_history(&h);
    let at = map(&h).center();
    h.press(at, PointerButton::Primary);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(
        map_history(&h) == before,
        "empty sheet history must leave map edits intact"
    );
    assert_eq!(h.app.status_left_message(), "되돌릴 것이 없습니다.");
    h.app.active_tab = MainTab::Map;
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_ne!(
        map_history(&h),
        before,
        "normal Map-tab Undo must still work"
    );
}

#[test]
fn drawing_undo_layer_tree_focus_keeps_original_map_history_route() {
    let mut h = start();
    let before = map_history(&h);
    click_text(&mut h, "≡  범례");
    let name = h
        .app
        .left_layers
        .entries
        .iter()
        .find(|e| e.layer_key == "feature_poly")
        .expect("edited layer")
        .label_ko
        .clone();
    let at = h.point_at(&name);
    h.press(at, PointerButton::Primary);
    assert!(h.app.home_map.legend_focus);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_ne!(map_history(&h), before);
    assert!(
        h.app.drawing.sheet.legend_visible,
        "tree Undo must not remove decoration"
    );
}

#[test]
fn drawing_undo_coordinate_priority_survives_leaving_coordinate_tool() {
    let mut h = start();
    let before = map_history(&h);
    let original = item(&h, SheetItem::Legend);
    drag(&mut h, original.center(), egui::vec2(-20.0, 10.0));
    let moved = h.app.drawing.item_offsets_mm.clone();
    click_text(&mut h, "좌표점");
    let at = map(&h).center();
    h.press(at, PointerButton::Primary);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(h.app.drawing.coord_callouts.is_empty());
    assert_eq!(h.app.drawing.item_offsets_mm, moved);
    h.press(at, PointerButton::Primary);
    click_text(&mut h, "항목 이동");
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(
        h.app.drawing.coord_callouts.is_empty(),
        "last placed coordinate takes priority after tool exit"
    );
    assert_eq!(h.app.drawing.item_offsets_mm, moved);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(h.app.drawing.item_offsets_mm.is_empty());
    assert_eq!(map_history(&h), before);
}

#[test]
fn drawing_undo_resize_restores_size_and_offset_and_ignores_a_plain_click() {
    let mut h = start();
    click_text(&mut h, "≡  범례");
    let original = item(&h, SheetItem::Legend);
    h.press(original.center(), PointerButton::Primary);
    drag(
        &mut h,
        original.left_top() - egui::vec2(3.0, 3.0),
        egui::vec2(-20.0, -16.0),
    );
    assert!(h.app.drawing.legend_size_mm.is_some());
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(h.app.drawing.legend_size_mm, None);
    assert!(h.app.drawing.item_offsets_mm.is_empty());
    assert_eq!(
        item(&h, SheetItem::Legend),
        original,
        "resize Undo restores the original painted bounds"
    );
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(
        !h.app.drawing.sheet.legend_visible,
        "click must not add a move history entry"
    );
}

#[test]
fn drawing_undo_text_focus_and_interrupted_tool_changes_preserve_history() {
    let mut h = start();
    let before = map_history(&h);
    let original = item(&h, SheetItem::Legend);
    drag(&mut h, original.center(), egui::vec2(-20.0, 10.0));
    let moved = h.app.drawing.item_offsets_mm.clone();
    let at = h.point_at("범례 제목") + egui::vec2(20.0, 28.0);
    h.press(at, PointerButton::Primary);
    assert!(h.ctx.egui_wants_keyboard_input(), "real legend title text field");
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(h.app.drawing.item_offsets_mm, moved);
    assert_eq!(map_history(&h), before);
    let at = map(&h).center();
    h.press(at, PointerButton::Primary);
    h.press(at, PointerButton::Secondary);
    h.escape();
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(h.app.drawing.item_offsets_mm.is_empty());
    assert_eq!(map_history(&h), before);
}

#[test]
fn drawing_undo_interrupted_drag_is_one_step_after_returning_to_sheet() {
    let mut h = start();
    let original = item(&h, SheetItem::Legend).center();
    h.frame(vec![Event::PointerMoved(original)]);
    h.frame(vec![Event::PointerButton {
        pos: original,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    }]);
    let moved = original + egui::vec2(-30.0, 15.0);
    h.frame(vec![Event::PointerMoved(moved)]);
    assert!(!h.app.drawing.item_offsets_mm.is_empty());
    key(&mut h, Key::Num1, Modifiers::CTRL);
    assert_eq!(h.app.active_tab, MainTab::Map);
    h.frame(vec![Event::PointerButton {
        pos: moved,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]);
    h.app.active_tab = MainTab::Drawing;
    h.frame(vec![]);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(h.app.drawing.item_offsets_mm.is_empty());
    assert_eq!(h.app.status_left_message(), "한 단계 되돌렸습니다.");
}

#[test]
fn drawing_undo_does_not_apply_old_move_history_to_reopened_sheet() {
    let mut h = start();
    let at = item(&h, SheetItem::Legend).center();
    drag(&mut h, at, egui::vec2(-30.0, 15.0));
    h.app.store_sheet("kept");
    let kept = h.app.drawing.item_offsets_mm.clone();
    let at = item(&h, SheetItem::Legend).center();
    drag(&mut h, at, egui::vec2(-20.0, 10.0));
    h.app.open_stored_sheet("kept");
    let before = map_history(&h);
    h.frame(vec![]);
    let at = map(&h).center();
    h.press(at, PointerButton::Primary);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(h.app.drawing.item_offsets_mm, kept);
    assert_eq!(h.app.status_left_message(), "되돌릴 것이 없습니다.");
    assert_eq!(map_history(&h), before);
}

// Selection survives command Undo, target/cpp-ref/src/app/KaDrawingStudio.cpp:3062-3067,3487-3488.
#[test]
fn drawing_undo_move_preserves_selection_for_follow_up_delete() {
    let mut h = start();
    let at = item(&h, SheetItem::Legend).center();
    drag(&mut h, at, egui::vec2(-30.0, 15.0));
    key(&mut h, Key::Z, Modifiers::CTRL);
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert!(
        !h.app.drawing.sheet.legend_visible,
        "move Undo lost the selected decoration"
    );
}

// Removing a different item leaves the selection, target/cpp-ref/src/app/KaDrawingStudio.cpp:3062-3067,3494-3503.
#[test]
fn drawing_undo_placement_preserves_selection_of_another_item() {
    let mut h = start();
    click_text(&mut h, "≡  범례");
    let at = item(&h, SheetItem::NorthArrow).center();
    h.press(at, PointerButton::Primary);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(!h.app.drawing.sheet.legend_visible);
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert!(
        h.app.drawing.removed_items.contains(&SheetItem::NorthArrow),
        "placement Undo lost another item's selection"
    );
}
