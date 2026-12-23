//! Wave 1 Track 2 regression tests: PERF-05 (blocking modal isolation) & PERF-12 (Korean IME guard).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};
use strata_canvas2d::map_tools::MapToolKind;
use strata_net::address_search::LocationHit;

use crate::app_state::{MainTab, StrataAppState};
use crate::app_state_layer_menu::RenameLayer;
use crate::dialogs_modal::ActiveModalDialog;

fn run_step(
    app: &mut StrataAppState,
    ctx: &egui::Context,
    time: &mut f64,
    events: Vec<Event>,
    modifiers: Modifiers,
) -> egui::FullOutput {
    *time += 0.05;
    let mut evs = vec![Event::ModifiersChanged(modifiers)];
    evs.extend(events);
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
        time: Some(*time),
        events: evs,
        ..Default::default()
    };
    { let mut out = ctx.run_ui(raw, |ui| {
        let _ = app.render_workspace_egui(ui);
    }); out.textures_delta.clear(); out }
}

/// PERF-05: blocking `ActiveModalDialog` must block ALL mouse-button drags (primary, middle,
/// secondary) on the background map canvas.
#[test]
fn blocking_modal_blocks_all_mouse_button_drags_on_background_map() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.home_map.viewport.meters_per_pixel = 10.0;
    app.modals.active = Some(ActiveModalDialog::NewSurvey);
    let ctx = egui::Context::default();
    let mut time = 0.0;
    for _ in 0..3 {
        let _ = run_step(&mut app, &ctx, &mut time, vec![], Modifiers::NONE);
    }
    let start = Pos2::new(840.0, 850.0);
    let end = Pos2::new(920.0, 810.0);
    let center0 = app.home_map.viewport.center_xy;

    for button in [PointerButton::Primary, PointerButton::Middle, PointerButton::Secondary] {
        let _ = run_step(&mut app, &ctx, &mut time, vec![Event::PointerMoved(start)], Modifiers::NONE);
        let _ = run_step(
            &mut app,
            &ctx,
            &mut time,
            vec![Event::PointerButton { pos: start, button, pressed: true, modifiers: Modifiers::NONE }],
            Modifiers::NONE,
        );
        let _ = run_step(&mut app, &ctx, &mut time, vec![Event::PointerMoved(end)], Modifiers::NONE);
        let _ = run_step(
            &mut app,
            &ctx,
            &mut time,
            vec![Event::PointerButton { pos: end, button, pressed: false, modifiers: Modifiers::NONE }],
            Modifiers::NONE,
        );
        assert_eq!(
            app.home_map.viewport.center_xy, center0,
            "{button:?} drag leaked through blocking modal NewSurvey"
        );
    }
}

/// PERF-05: search confirmation/error modals must block global shortcuts and close topmost-first
/// on Escape without resetting the active background map tool.
#[test]
fn search_modals_block_shortcuts_and_close_on_escape_preserving_tool() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.active_tool = MapToolKind::Measure;
    app.ribbon.app_bar.search_results_modal = vec![LocationHit {
        title: "경주시".to_owned(),
        detail: "경상북도".to_owned(),
        lon: 129.2247,
        lat: 35.8562,
        bbox: None,
        pnu: String::new(),
        ring_wgs84: Vec::new(),
    }];
    app.ribbon.app_bar.search_error_modal = Some("검색 실패".to_owned());
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let _ = run_step(&mut app, &ctx, &mut time, vec![], Modifiers::NONE);

    let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        vec![Event::Key { key: Key::D, physical_key: None, pressed: true, repeat: false, modifiers: ctrl }],
        ctrl,
    );
    assert!(!app.ribbon.sub_toolbar_visible, "Ctrl+D leaked through search modals");

    // First Escape closes topmost search_error_modal only.
    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }],
        Modifiers::NONE,
    );
    assert!(app.ribbon.app_bar.search_error_modal.is_none(), "Escape must close search_error_modal");
    assert!(!app.ribbon.app_bar.search_results_modal.is_empty(), "Escape must only close topmost modal");
    assert_eq!(app.active_tool, MapToolKind::Measure, "Escape must not reset background tool");

    // Second Escape closes search_results_modal while still preserving Measure tool.
    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }],
        Modifiers::NONE,
    );
    assert!(app.ribbon.app_bar.search_results_modal.is_empty(), "Escape must close search_results_modal");
    assert_eq!(app.active_tool, MapToolKind::Measure, "Escape must not reset background tool");
}

/// PERF-05: Escape on a blocking `ActiveModalDialog` closes the modal without resetting tool.
#[test]
fn blocking_active_modal_escape_closes_modal_without_resetting_tool() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.active_tool = MapToolKind::Measure;
    app.modals.active = Some(ActiveModalDialog::ExportSubmitPackage);
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let _ = run_step(&mut app, &ctx, &mut time, vec![], Modifiers::NONE);

    let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        vec![Event::Key { key: Key::N, physical_key: None, pressed: true, repeat: false, modifiers: ctrl }],
        ctrl,
    );
    assert_eq!(app.modals.active, Some(ActiveModalDialog::ExportSubmitPackage));

    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }],
        Modifiers::NONE,
    );
    assert_eq!(app.modals.active, None);
    assert_eq!(app.active_tool, MapToolKind::Measure);
}

/// PERF-12: pressing Enter while Korean IME is composing/committing the last syllable must commit
/// the syllable into `TextEdit` without prematurely closing/submitting the dialog.
#[test]
fn korean_ime_enter_during_composition_preserves_last_syllable_in_rename_dialog() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.left_layers.ensure_domain_layer(strata_types::schema::DomainLayerKey::FeaturePoly);
    app.home_map.rename_layer = Some(RenameLayer {
        key: "feature_poly".to_owned(),
        text: "주거".to_owned(),
        keys_armed: false,
    });
    let ctx = egui::Context::default();
    let mut time = 0.0;
    // Frame 1 focuses TextEdit and arms keys; frame 2 settles focus.
    let _ = run_step(&mut app, &ctx, &mut time, vec![], Modifiers::NONE);
    let _ = run_step(&mut app, &ctx, &mut time, vec![], Modifiers::NONE);

    // Frame 3: IME starts composing last syllable "지".
    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        vec![
            Event::Ime(ImeEvent::Preedit { text: "지".to_owned(), active_range_chars: None }),
        ],
        Modifiers::NONE,
    );

    // Frame 4: user presses Enter while IME commits "지".
    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        vec![
            Event::Ime(ImeEvent::Commit("지".to_owned())),
            Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
        ],
        Modifiers::NONE,
    );
    let open = app
        .home_map
        .rename_layer
        .as_ref()
        .expect("dialog must stay open on IME-commit Enter so last syllable is not lost");
    assert!(
        open.text.contains("주거지"),
        "last Korean syllable must be committed in buffer, got {:?}",
        open.text
    );

    // Frame 5: plain Enter after IME composition ends confirms and renames the layer.
    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }],
        Modifiers::NONE,
    );
    assert!(app.home_map.rename_layer.is_none(), "plain Enter after IME commit must confirm");
    let renamed = app
        .left_layers
        .entries
        .iter()
        .find(|e| e.layer_key == "feature_poly")
        .expect("feature_poly entry");
    assert!(
        renamed.label_ko.contains("주거지"),
        "final layer name must keep last Korean syllable, got {:?}",
        renamed.label_ko
    );
}
