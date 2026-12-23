//! Window Escape ownership, target/cpp-ref/src/app/KaSubmitDialog.cpp:23,99; KaPaperDialog.cpp:184-194.
use super::*;
use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog as Modal;
use crate::submit_package_run::SubmitPhase;
use strata_canvas2d::map_tools::MapToolKind;

fn dispatch(
    h: &mut Harness,
    ctx: &egui::Context,
    key: Key,
    modifiers: Modifiers,
    render: impl FnOnce(&mut StrataAppState, &egui::Context),
) {
    let mut render = Some(render);
    ctx.run_pass(
        egui::RawInput {
            events: vec![Event::ModifiersChanged(modifiers), key_event(key, modifiers, true)],
            ..Default::default()
        },
        |ctx| {
            let pending = h.app.handle_cpp_keyboard_shortcuts(ctx);
            render.take().expect("single dispatch")(&mut h.app, ctx);
            pending.apply(&mut h.app, ctx);
        },
    ).textures_delta.clear();
}

fn background(h: &Harness) -> (String, (String, Vec<u8>)) {
    (
        format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{}",
            h.app.active_tool,
            h.app.draw_sketch,
            h.app.home_map.active_vertex,
            h.app.home_map.cad,
            h.app.home_map.scene.active_rubberband,
            h.app.align.pending_source,
            h.app.ribbon.sub_toolbar_visible,
        ),
        map_history(h),
    )
}

fn mode(h: &mut Harness, index: usize) {
    h.app.active_tool = match index {
        0 => MapToolKind::DrawPolygon,
        1 => MapToolKind::GeorefAlign,
        _ => MapToolKind::Select,
    };
    h.app.home_map.active_vertex = (index == 2).then_some(0);
    // Source image pixels; rubberband points retain the fixture's work CRS EPSG:5187.
    h.app.align.pending_source = Some([10.0, 20.0]);
    h.app.home_map.scene.active_rubberband = h.app.draw_sketch.points.clone();
    h.app.ribbon.sub_toolbar_visible = true;
}

#[test]
fn second_review_window_escape_closes_all_fallback_dialogs_without_canvas_actions() {
    let mut h = Harness::drawing();
    let ctx = egui::Context::default();
    for index in 0..4 {
        mode(&mut h, index);
        let before = background(&h);
        for modal in [
            Modal::NewSurvey,
            Modal::SurveyContour,
            Modal::AccountSettings,
            Modal::TrenchGenerator,
            Modal::ExportSubmitPackage,
            Modal::DemDownload,
            Modal::HeritageRegionSelect,
            Modal::CadastralDownload,
            Modal::CadastralStyle,
            Modal::ControlPoint,
            Modal::SurveyArea,
            Modal::LineColor,
            Modal::DemClass,
            Modal::ReferenceStatus,
            Modal::HeritageBrowser,
            Modal::TopographicImport,
            Modal::CadImportNotice,
        ] {
            h.app.modals.active = Some(modal);
            dispatch(&mut h, &ctx, Key::Escape, Modifiers::NONE, |_, _| {});
            assert_eq!(
                h.app.modals.active, None,
                "{modal:?}, background mode {index}"
            );
            assert!(background(&h) == before, "modal Escape reached background");
        }
    }
}

#[test]
fn second_review_export_escape_clears_phase_and_keeps_real_sheet_history() {
    let mut h = start();
    move_legend(&mut h);
    let moved = h.app.drawing.item_offsets_mm.clone();
    let before = map_history(&h);
    // Ctrl+E now runs direct merged-survey EPSG:5179 export without opening the complex review modal;
    // open the dormant ExportSubmitPackage modal directly to verify its Escape/phase-clearing path.
    h.app.modals.active = Some(Modal::ExportSubmitPackage);
    h.frame(vec![]);
    h.app.submit_phase = Some(SubmitPhase::Errors {
        errors: 1,
        summary: String::new(),
    });
    h.save("wu14-review2-export-open");
    h.escape();
    assert_eq!(h.app.modals.active, None, "real Export window Escape");
    assert_eq!(
        h.app.submit_phase, None,
        "cancelled submit question survived"
    );
    assert_eq!(h.app.drawing.item_offsets_mm, moved);
    h.save("wu14-review2-export-closed");
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(
        h.app.drawing.item_offsets_mm.is_empty(),
        "normal sheet Undo after Escape"
    );
    assert_eq!(map_history(&h), before);
}

#[test]
fn second_review_modal_escape_respects_consumption_popups_and_replaced_owners() {
    let mut h = Harness::drawing();
    let ctx = egui::Context::default();
    mode(&mut h, 1);
    let before = background(&h);
    for transition in 0..5 {
        h.app.modals.active = (transition != 0).then_some(Modal::ExportSubmitPackage);
        if transition == 4 {
            egui::Popup::open_id(&ctx, egui::Id::unique("review2_window_combo"));
        }
        dispatch(
            &mut h,
            &ctx,
            Key::Escape,
            Modifiers::NONE,
            |app, ctx| match transition {
                0 => app.modals.active = Some(Modal::ExportSubmitPackage),
                1 => app.modals.active = None,
                2 => app.modals.active = Some(Modal::NewSurvey),
                3 => {
                    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
                }
                _ => {
                    egui::Popup::close_all(ctx);
                }
            },
        );
        let expected = match transition {
            1 => None,
            2 => Some(Modal::NewSurvey),
            _ => Some(Modal::ExportSubmitPackage),
        };
        assert_eq!(h.app.modals.active, expected, "transition {transition}");
        assert!(
            background(&h) == before,
            "Escape closing frame reached canvas"
        );
    }
    for modal in [Modal::PaperSetup, Modal::About, Modal::PdfPreparing] {
        h.app.modals.active = Some(modal);
        dispatch(&mut h, &ctx, Key::Escape, Modifiers::NONE, |_, _| {});
        assert_eq!(
            h.app.modals.active,
            Some(modal),
            "specific window must handle Escape"
        );
        assert!(background(&h) == before);
    }
}

#[test]
fn second_review_modal_open_and_close_frames_keep_other_canvas_keys_blocked() {
    let mut h = Harness::drawing();
    let ctx = egui::Context::default();
    for index in 0..4 {
        mode(&mut h, index);
        let before = background(&h);
        for (key, modifiers) in [
            (Key::Delete, Modifiers::NONE),
            (Key::Backspace, Modifiers::NONE),
            (Key::Enter, Modifiers::NONE),
            (Key::Z, Modifiers::CTRL),
            (Key::Y, Modifiers::CTRL),
        ] {
            for (initial, final_state) in [(false, true), (true, false), (true, true)] {
                h.app.modals.active = initial.then_some(Modal::ExportSubmitPackage);
                dispatch(&mut h, &ctx, key, modifiers, |app, _| {
                    app.modals.active = final_state.then_some(Modal::ExportSubmitPackage);
                });
                assert!(
                    background(&h) == before,
                    "{key:?}: modal {initial}->{final_state}"
                );
            }
        }
    }
}

#[test]
fn second_review_normal_escape_keeps_capture_vertex_align_and_tool_priority() {
    for index in 0..4 {
        let mut h = Harness::drawing();
        let ctx = egui::Context::default();
        mode(&mut h, index);
        dispatch(&mut h, &ctx, Key::Escape, Modifiers::NONE, |_, _| {});
        match index {
            0 => assert!(h.app.draw_sketch.points.is_empty()),
            1 => {
                assert_eq!(h.app.align.pending_source, None);
                assert_eq!(h.app.active_tool, MapToolKind::GeorefAlign);
            }
            2 => {
                assert_eq!(h.app.home_map.active_vertex, None);
                assert_eq!(h.app.active_tool, MapToolKind::Select);
            }
            _ => {
                assert_eq!(h.app.active_tool, MapToolKind::Pan);
                assert!(h.app.home_map.scene.active_rubberband.is_empty());
                assert!(!h.app.ribbon.sub_toolbar_visible);
            }
        }
    }
}
