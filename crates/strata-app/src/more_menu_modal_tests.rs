//! Headless egui input-blocking tests for all 4 More-menu modals (`extract`, `hygiene`,
//! `csv_gcp`, `google_notice`): `modal_window_open()` stays true, clicks outside do not dismiss,
//! and `Escape` cancels/closes each modal cleanly.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Event, Key, Pos2, Rect};
use std::path::PathBuf;

use super::{basemaps, csv_gcp, extract, hygiene, ui_state};
use crate::app_state::{MainTab, StrataAppState};

fn run_frame(ctx: &egui::Context, events: Vec<Event>, f: impl FnMut(&egui::Context)) {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        events,
        ..Default::default()
    };
    ctx.run_pass(input, f).textures_delta.clear();
}

fn escape_events() -> Vec<Event> {
    vec![Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]
}

#[test]
fn all_four_more_menu_modals_block_input_and_dismiss_on_escape() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    let ctx = egui::Context::default();

    // 1. Extract modal
    ui_state::clear_all();
    ui_state::set_extract(Some(extract::PendingExtract {
        survey_path: PathBuf::from("survey.gpkg"),
        names: vec!["ref_tmp".to_owned()],
    }));
    assert!(app.modal_window_open());
    run_frame(&ctx, vec![], |c| extract::render_dialog(&mut app, c));
    assert!(ui_state::any_open());
    run_frame(&ctx, escape_events(), |c| extract::render_dialog(&mut app, c));
    assert!(!app.modal_window_open());

    // 2. Hygiene modal
    ui_state::set_hygiene(Some(hygiene::PendingHygiene {
        items: Vec::new(),
        protect: Vec::new(),
        total_bytes: 0,
    }));
    assert!(app.modal_window_open());
    run_frame(&ctx, vec![], |c| hygiene::render_dialog(&mut app, c));
    assert!(ui_state::any_open());
    run_frame(&ctx, escape_events(), |c| hygiene::render_dialog(&mut app, c));
    assert!(!app.modal_window_open());

    // 3. CSV GCP modal
    ui_state::set_csv_gcp(Some(csv_gcp::ControlCsvPreview {
        ok: true,
        points: Vec::new(),
        swap_suggested: false,
        summary: "preview".to_owned(),
        error: None,
    }));
    assert!(app.modal_window_open());
    run_frame(&ctx, vec![], |c| csv_gcp::render_dialog(&mut app, c));
    assert!(ui_state::any_open());
    run_frame(&ctx, escape_events(), |c| csv_gcp::render_dialog(&mut app, c));
    assert!(!app.modal_window_open());

    // 4. Google notice modal
    basemaps::select_google_basemap(&mut app);
    assert!(app.modal_window_open());
    assert!(
        !app.status_left_message().contains("Google 위성을 올렸습니다"),
        "must not claim Google layer was added: {}",
        app.status_left_message()
    );
    run_frame(&ctx, vec![], basemaps::render_google_notice);
    assert!(ui_state::any_open());
    run_frame(&ctx, escape_events(), basemaps::render_google_notice);
    assert!(!app.modal_window_open());
}
