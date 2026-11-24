use super::*;

#[test]
fn review_removed_interleaved_coordinate_does_not_block_later_move_undo() {
    let mut h = start();
    let before = map_history(&h);
    click_text(&mut h, "좌표점");
    let at = map(&h).center();
    h.press(at, PointerButton::Primary);
    click_text(&mut h, "≡  범례");
    click_text(&mut h, "좌표점");
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert!(h.app.drawing.coord_callouts.is_empty());
    click_text(&mut h, "항목 이동");
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(!h.app.drawing.sheet.legend_visible);
    let at = item(&h, SheetItem::NorthArrow).center();
    drag(&mut h, at, egui::vec2(-25.0, -15.0));
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(
        h.app.drawing.item_offsets_mm.is_empty(),
        "stale coordinate blocked a move"
    );
    assert_eq!(map_history(&h), before);
}

#[test]
fn review_exited_coordinate_tool_undo_removes_c_b_a_before_move() {
    let mut h = start();
    let before = map_history(&h);
    move_legend(&mut h);
    let moved = h.app.drawing.item_offsets_mm.clone();
    click_text(&mut h, "좌표점");
    let at = map(&h).center();
    for offset in [0.0, 25.0, 50.0] {
        h.press(at + egui::vec2(offset, offset), PointerButton::Primary);
    }
    assert_eq!(h.app.drawing.coord_callouts.len(), 3);
    click_text(&mut h, "항목 이동");
    for remaining in [2, 1, 0] {
        key(&mut h, Key::Z, Modifiers::CTRL);
        assert_eq!(
            h.app.drawing.coord_callouts.len(),
            remaining,
            "consecutive point Undo"
        );
        assert_eq!(h.app.drawing.item_offsets_mm, moved);
    }
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(h.app.drawing.item_offsets_mm.is_empty());
    assert_eq!(map_history(&h), before);
}

#[test]
fn review_reinserted_decoration_does_not_receive_previous_instance_moves() {
    for moves in [1, 2] {
        let mut h = start();
        let before = map_history(&h);
        for _ in 0..moves {
            move_legend(&mut h);
        }
        key(&mut h, Key::Delete, Modifiers::NONE);
        assert!(!h.app.drawing.sheet.legend_visible);
        click_text(&mut h, "≡  범례");
        key(&mut h, Key::Z, Modifiers::CTRL);
        assert!(
            !h.app.drawing.sheet.legend_visible,
            "old move from deleted instance won"
        );
        assert_eq!(
            h.app.status_left_message(),
            "방금 넣은 항목을 되돌렸습니다."
        );
        assert_eq!(map_history(&h), before);
    }
}

#[test]
fn review_reinserted_legend_does_not_receive_previous_resize() {
    let mut h = start();
    click_text(&mut h, "≡  범례");
    let from = item(&h, SheetItem::Legend).left_top() - egui::vec2(3.0, 3.0);
    drag(&mut h, from, egui::vec2(-20.0, -16.0));
    assert!(h.app.drawing.legend_size_mm.is_some());
    key(&mut h, Key::Delete, Modifiers::NONE);
    click_text(&mut h, "≡  범례");
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(
        !h.app.drawing.sheet.legend_visible,
        "old resize from deleted instance won"
    );
}

#[test]
fn review_map_adjust_entry_releases_decoration_selection_before_delete() {
    let mut h = start();
    let before = map_history(&h);
    let at = item(&h, SheetItem::Legend).center();
    h.press(at, PointerButton::Primary);
    assert_eq!(h.app.drawing.selected_item, Some(SheetItem::Legend));
    let at = map(&h).center();
    h.press(at, PointerButton::Secondary);
    click_menu(&mut h, "지도 조정");
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert!(
        h.app.drawing.sheet.legend_visible,
        "hidden decoration selection was deleted"
    );
    assert_eq!(h.app.drawing.selected_item, None);
    assert!(h.app.drawing.map_adjust_active);
    assert_eq!(map_history(&h), before);
}

#[test]
fn review_undo_status_is_synced_before_immediate_map_transition() {
    for moved in [false, true] {
        let mut h = start();
        if moved {
            move_legend(&mut h);
        }
        let at = map(&h).center();
        h.press(at, PointerButton::Primary);
        down(&mut h, Key::Z, Modifiers::CTRL);
        let wanted = if moved {
            "한 단계 되돌렸습니다."
        } else {
            "되돌릴 것이 없습니다."
        };
        assert_eq!(
            h.app.status_left_message(),
            wanted,
            "one-frame sheet Undo status"
        );
        h.frame_with_modifiers(
            vec![
                key_event(Key::Z, Modifiers::CTRL, false),
                key_event(Key::Num1, Modifiers::CTRL, true),
            ],
            Modifiers::CTRL,
        );
        assert_eq!(h.app.active_tab, MainTab::Map);
        assert_ne!(
            h.app.status_left_message(),
            wanted,
            "sheet status leaked onto Map"
        );
    }
}

#[test]
fn review_menu_action_status_is_synced_before_immediate_map_transition() {
    let mut h = start();
    let at = map(&h).center();
    h.press(at, PointerButton::Secondary);
    let at = menu_point(&mut h, "지도 조정");
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]);
    h.frame(vec![Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]);
    let wanted = "지도 조정: 드래그로 이동, 휠로 확대. 끝나면 「지도조정끝」.";
    assert_eq!(h.app.status_left_message(), wanted, "one-frame menu status");
    down(&mut h, Key::Num1, Modifiers::CTRL);
    assert_eq!(h.app.active_tab, MainTab::Map);
    assert_ne!(
        h.app.status_left_message(),
        wanted,
        "menu status leaked onto Map"
    );
}
