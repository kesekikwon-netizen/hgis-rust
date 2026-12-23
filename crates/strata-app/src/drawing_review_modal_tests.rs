use super::*;
use crate::dialogs_modal::ActiveModalDialog as Modal;
use crate::gui_tab_drawing::gui_tab_drawing_sheets::SheetAsk;

#[test]
fn review_every_app_modal_owns_history_in_open_and_closing_frames() {
    let mut h = start();
    move_legend(&mut h);
    let moved = h.app.drawing.item_offsets_mm.clone();
    let before = map_history(&h);
    let dispatch_ctx = egui::Context::default();
    for modal in [
        Modal::NewSurvey,
        Modal::SurveyContour,
        Modal::AccountSettings,
        Modal::TrenchGenerator,
        Modal::ExportSubmitPackage,
        Modal::PaperSetup,
        Modal::DemDownload,
        Modal::HeritageRegionSelect,
        Modal::CadastralDownload,
        Modal::CadastralStyle,
        Modal::PdfPreparing,
        Modal::ControlPoint,
        Modal::SurveyArea,
        Modal::LineColor,
        Modal::DemClass,
        Modal::ReferenceStatus,
        Modal::HeritageBrowser,
        Modal::TopographicImport,
        Modal::CadImportNotice,
        Modal::About,
    ] {
        for (tab, before_open, after_open) in [
            (MainTab::Drawing, true, true),
            (MainTab::Drawing, false, true),
            (MainTab::Drawing, true, false),
            (MainTab::Map, true, true),
            (MainTab::Map, false, true),
            (MainTab::Map, true, false),
        ] {
            h.app.active_tab = tab;
            h.app.modals.active = before_open.then_some(modal);
            // Dispatch-only here: no account or download renderer is invoked (target/cpp-ref/src/app/MainWindow.cpp:1184-1208).
            let input = egui::RawInput {
                events: vec![Event::ModifiersChanged(Modifiers::CTRL), key_event(Key::Z, Modifiers::CTRL, true)],
                ..Default::default()
            };
            dispatch_ctx.run_pass(input, |ctx| {
                let pending = h.app.handle_cpp_keyboard_shortcuts(ctx);
                h.app.modals.active = after_open.then_some(modal);
                pending.apply(&mut h.app, ctx);
            }).textures_delta.clear();
            assert_eq!(
                h.app.drawing.item_offsets_mm, moved,
                "{modal:?}, {before_open}->{after_open}"
            );
            assert_eq!(
                map_history(&h),
                before,
                "{modal:?}, {before_open}->{after_open}"
            );
        }
    }
    h.app.active_tab = MainTab::Drawing;
    h.app.modals.active = None;
    up(&mut h, Key::Z, Modifiers::CTRL);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(
        h.app.drawing.item_offsets_mm.is_empty(),
        "normal sheet Undo after modal exit"
    );
    h.app.active_tab = MainTab::Map;
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_ne!(map_history(&h), before, "normal Map Undo after modal exit");
}

#[test]
fn review_export_modal_blocks_real_sheet_undo_and_map_context() {
    let mut h = start();
    move_legend(&mut h);
    let moved = h.app.drawing.item_offsets_mm.clone();
    let before = map_history(&h);
    // Ctrl+E now runs direct merged-survey EPSG:5179 export without opening the complex review modal;
    // open the dormant ExportSubmitPackage modal directly to verify it blocks sheet Undo and context menu.
    h.app.modals.active = Some(Modal::ExportSubmitPackage);
    h.frame_with_modifiers(
        vec![key_event(Key::Z, Modifiers::CTRL, true)],
        Modifiers::CTRL,
    );
    assert_eq!(h.app.modals.active, Some(Modal::ExportSubmitPackage));
    assert_eq!(
        h.app.drawing.item_offsets_mm, moved,
        "opening export leaked Undo"
    );
    up(&mut h, Key::Z, Modifiers::CTRL);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(h.app.drawing.item_offsets_mm, moved);
    let at = map(&h).left_top() + egui::vec2(10.0, 10.0);
    h.press(at, PointerButton::Secondary);
    assert!(!text(&mut h, "그린 것 가운데로"));
    assert_eq!(map_history(&h), before);
}

#[test]
fn review_sheet_questions_block_history_and_right_click_context() {
    for ask in [
        SheetAsk::Name("kept".into()),
        SheetAsk::Replace("kept".into()),
        SheetAsk::Open("kept".into()),
        SheetAsk::Remove("kept".into()),
    ] {
        let mut h = start();
        move_legend(&mut h);
        let moved = h.app.drawing.item_offsets_mm.clone();
        let before = map_history(&h);
        let at = map(&h).center();
        h.press(at, PointerButton::Secondary);
        h.app.drawing.sheet_ask = Some(ask.clone());
        h.frame(vec![]);
        assert!(
            h.app.drawing.context_menu_pos.is_none(),
            "old menu survived {ask:?}"
        );
        let at = map(&h).left_top() + egui::vec2(10.0, 10.0);
        h.press(at, PointerButton::Secondary);
        assert!(
            !text(&mut h, "그린 것 가운데로"),
            "right-click leaked through {ask:?}"
        );
        key(&mut h, Key::Z, Modifiers::CTRL);
        assert_eq!(h.app.drawing.item_offsets_mm, moved);
        click_with_undo(
            &mut h,
            if matches!(ask, SheetAsk::Name(_)) {
                "취소"
            } else {
                "아니요"
            },
        );
        assert!(h.app.drawing.sheet_ask.is_none());
        assert_eq!(
            h.app.drawing.item_offsets_mm, moved,
            "closing question leaked Undo"
        );
        key(&mut h, Key::Z, Modifiers::CTRL);
        assert!(h.app.drawing.item_offsets_mm.is_empty());
        assert_eq!(map_history(&h), before);
    }
}

#[test]
fn review_sheet_picker_owns_opening_and_closing_frame_history() {
    let mut h = start();
    move_legend(&mut h);
    let moved = h.app.drawing.item_offsets_mm.clone();
    let before = map_history(&h);
    click_with_undo(&mut h, "도면 목록");
    assert!(h.app.drawing.sheet_set_menu_open);
    assert_eq!(
        h.app.drawing.item_offsets_mm, moved,
        "opening picker leaked Undo"
    );
    key(&mut h, Key::Z, Modifiers::CTRL);
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert!(h.app.drawing.sheet.legend_visible);
    assert_eq!(h.app.drawing.item_offsets_mm, moved);
    let outside = map(&h).left_top() + egui::vec2(10.0, 10.0);
    click_at_with_undo(&mut h, outside);
    assert!(!h.app.drawing.sheet_set_menu_open);
    assert_eq!(
        h.app.drawing.item_offsets_mm, moved,
        "closing picker leaked Undo"
    );
    click_text(&mut h, "도면 목록");
    h.escape();
    assert!(
        !h.app.drawing.sheet_set_menu_open,
        "Escape must close only the picker"
    );
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(h.app.drawing.item_offsets_mm.is_empty());
    assert_eq!(map_history(&h), before);
}
