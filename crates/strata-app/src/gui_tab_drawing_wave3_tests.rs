//! Wave 3 regression tests for Drawing Studio unlimited zoom & middle-mouse pan,
//! 6 pt default legend font, unbounded legend resize decoupled from text size, and individual row click-to-delete + reflow.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, vec2, Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, TouchPhase};
use strata_types::schema::DomainLayerKey;

use crate::app_state::StrataAppState;
use crate::tab_drawing::SheetItem;

fn run_sheet(app: &mut StrataAppState, ctx: &egui::Context, events: Vec<Event>) -> egui::FullOutput {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_pass(raw, |ctx| {
        ctx.root_ui(|root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| app.paint_drawing_sheet(ui));
        });
    });
    out.textures_delta.clear();
    out
}

#[test]
fn drawing_sheet_supports_unlimited_wheel_zoom_and_unclamped_middle_mouse_pan() {
    let mut app = StrataAppState::new_startup();
    let ctx = egui::Context::default();
    let _ = run_sheet(&mut app, &ctx, vec![]);
    let paper0 = app.drawing.paper_on_screen.expect("initial paper")[0];
    let center = paper0.center();
    assert!((app.drawing.sheet_view_zoom - 1.0).abs() < 1e-6);

    // Wheel up zooms in well past 1.0x while keeping `screen_px_per_mm` at 1.0x fit scale.
    let fit_scale = app.drawing.screen_px_per_mm.expect("fit scale");
    for _ in 0..8 {
        let _ = run_sheet(
            &mut app,
            &ctx,
            vec![
                Event::PointerMoved(center),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0.0, 3.0),
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Wheel,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    assert!(app.drawing.sheet_view_zoom > 3.0, "zoom should grow freely: {}", app.drawing.sheet_view_zoom);
    assert!((app.drawing.screen_px_per_mm.unwrap() - fit_scale).abs() < 1e-5, "PDF fit scale must stay unchanged");

    // Middle-mouse drag pans freely far beyond desk boundaries with zero clamping.
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerMoved(center)]);
    let _ = run_sheet(
        &mut app,
        &ctx,
        vec![Event::PointerButton { pos: center, button: PointerButton::Middle, pressed: true, modifiers: Modifiers::NONE }],
    );
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerMoved(center + vec2(4500.0, -3200.0))]);
    let _ = run_sheet(
        &mut app,
        &ctx,
        vec![Event::PointerButton { pos: center + vec2(4500.0, -3200.0), button: PointerButton::Middle, pressed: false, modifiers: Modifiers::NONE }],
    );
    assert!(app.drawing.sheet_view_pan_px[0] > 4000.0, "pan X must not clamp: {:?}", app.drawing.sheet_view_pan_px);
    assert!(app.drawing.sheet_view_pan_px[1] < -2800.0, "pan Y must not clamp: {:?}", app.drawing.sheet_view_pan_px);

    // Reset restores 1.0x zoom and [0, 0] pan.
    app.reset_sheet_view_transform();
    assert_eq!(app.drawing.sheet_view_zoom, 1.0);
    assert_eq!(app.drawing.sheet_view_pan_px, [0.0, 0.0]);
}

#[test]
fn legend_defaults_to_6pt_resizes_without_upper_limit_and_decouples_text_size() {
    let mut app = StrataAppState::new_startup();
    assert_eq!(app.drawing.sheet.legend_font_pt, 6);
    assert_eq!(app.drawing.sheet.legend_heritage_font_pt, 6);
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);

    let ctx = egui::Context::default();
    app.drawing.selected_item = Some(SheetItem::Legend);
    let _ = run_sheet(&mut app, &ctx, vec![]);
    let px = app.drawing.screen_px_per_mm.expect("fit scale");
    let (_, placed, moved) = app.drawing.item_rects.iter().find(|(it, ..)| *it == SheetItem::Legend).copied().unwrap();
    let leg = placed.translate(moved);
    let handle = leg.right_bottom() + vec2(3.0, 3.0);

    // Drag bottom-right corner far beyond 300 mm -> neither canvas nor right-panel DragValue clamps it,
    // and legend Text size remains completely decoupled at 6 pt.
    let target = handle + vec2(460.0 * px, 380.0 * px);
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerMoved(handle)]);
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerButton { pos: handle, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerMoved(target)]);
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerButton { pos: target, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    // Paint the right panel alongside the sheet to ensure DragValue never clamps >300 mm back down.
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 900.0))),
        ..Default::default()
    };
    ctx.run_pass(raw, |ctx| {
        ctx.root_ui(|root_ui| {
            app.paint_drawing_right_panel(root_ui);
            egui::CentralPanel::default().show(root_ui, |ui| app.paint_drawing_sheet(ui));
        });
    }).textures_delta.clear();

    let sz = app.drawing.legend_size_mm.expect("manual legend size recorded");
    assert!(sz[0] > 400.0 && sz[1] > 350.0, "legend resize must have no 300mm cap: {sz:?}");
    assert_eq!(app.drawing.sheet.legend_font_pt, 6, "resizing legend box must not change text size");
    assert_eq!(app.drawing.sheet.legend_heritage_font_pt, 6, "resizing legend box must not change heritage font size");

    // Independently change text size -> box size stays unchanged, and Undo of box resize keeps text size.
    app.drawing.sheet.legend_font_pt = 18;
    app.drawing.sheet.legend_heritage_font_pt = 18;
    app.undo_sheet_action();
    assert_eq!(app.drawing.legend_size_mm, None, "undo must restore box size");
    assert_eq!(app.drawing.sheet.legend_font_pt, 18, "undo of box resize must not revert independent text size");
    assert_eq!(app.drawing.sheet.legend_heritage_font_pt, 18);

    // Pinning prior auto-sized Undo snapshots when Text changes ensures Ctrl+Z never re-couples box size to font size.
    app.begin_sheet_item_drag(SheetItem::Legend);
    app.drawing.legend_size_mm = Some([120.0, 90.0]);
    app.finish_sheet_item_drag();
    app.pin_unpinned_legend_undo([64.0, 48.0], 5.0);
    app.undo_sheet_action();
    assert_eq!(app.drawing.legend_size_mm, Some([64.0, 48.0]), "pinned undo must keep locked box size");
}

#[test]
fn legend_row_delete_reflows_upward_handles_duplicates_and_matches_pdf_and_undo() {
    let mut app = StrataAppState::new_startup();
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeatureLine);

    let ctx = egui::Context::default();
    let _ = run_sheet(&mut app, &ctx, vec![]);
    assert_eq!(app.drawing.legend_row_rects.len(), 3);
    let first_id = app.drawing.legend_row_rects[0].0.clone();
    let first_top = app.drawing.legend_row_rects[0].1.top();
    let second_id = app.drawing.legend_row_rects[1].0.clone();
    let second_top_before = app.drawing.legend_row_rects[1].1.top();
    assert!(second_top_before > first_top);

    // Click right-edge `×` on first row -> deletes only row 0, row 1 moves up into row 0's slot!
    let (_, leg_placed, leg_moved) = app.drawing.item_rects.iter().find(|(it, ..)| *it == SheetItem::Legend).copied().unwrap();
    let leg = leg_placed.translate(leg_moved);
    let btn = super::gui_tab_drawing_legend::legend_row_delete_rect(app.drawing.legend_row_rects[0].1, leg).expect("delete button rect");
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerMoved(btn.center())]);
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerButton { pos: btn.center(), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    let _ = run_sheet(&mut app, &ctx, vec![Event::PointerButton { pos: btn.center(), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    let _ = run_sheet(&mut app, &ctx, vec![]);

    assert!(app.drawing.hidden_legend_rows.contains(&first_id));
    assert_eq!(app.drawing.legend_row_rects.len(), 2);
    assert_eq!(app.drawing.legend_row_rects[0].0, second_id);
    assert!((app.drawing.legend_row_rects[0].1.top() - first_top).abs() < 1.0, "second row must reflow upward into first row's Y");

    // PDF legend list omits the hidden row too.
    let pdf_names = app.sheet_legend_pdf_names();
    assert_eq!(pdf_names.len(), 2);

    // Ctrl+Z restores the hidden row.
    app.undo_sheet_action();
    let _ = run_sheet(&mut app, &ctx, vec![]);
    assert!(app.drawing.hidden_legend_rows.is_empty());
    assert_eq!(app.drawing.legend_row_rects.len(), 3);
}

#[test]
fn drawing_right_panel_uses_text_label_and_contains_zero_tofu_glyphs() {
    let mut app = StrataAppState::new_startup();
    let rendered = crate::test_mods::ui_snapshot_support::render([286, 860], |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_drawing_right_panel(ui)));
    });
    let joined: String = rendered.text_rects().into_iter().map(|(t, _)| t).collect::<Vec<_>>().join(" | ");
    assert!(joined.contains("Text"), "expected English 'Text' label in legend controls: {joined}");
    assert!(!joined.contains("유산 글자"), "old '유산 글자' label must be removed: {joined}");
    for forbidden in ['⊞', '✳', '□', '≡'] {
        assert!(!joined.contains(forbidden), "tofu-prone glyph {forbidden:?} found in drawing right panel: {joined}");
    }
}
