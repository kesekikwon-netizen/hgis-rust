//! TDD regression tests for P2 #8 (clicking `—` label column on basemap/raster row must not toggle or dirty).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Event, Pos2, RawInput, Rect, Vec2};
use strata_types::schema::DomainLayerKey;

use crate::app_state::StrataAppState;

fn run_panel_frame(app: &mut StrataAppState, ctx: &egui::Context, time: f64, events: Vec<Event>) -> egui::FullOutput {
    { let mut out = ctx.run_pass(
        RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 480.0))),
            events,
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
                app.paint_layer_rows(ui, 300.0);
            }));
        },
    ); out.textures_delta.clear(); out }
}

fn find_text_pos(out: &egui::FullOutput, label: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + Vec2::splat(4.0)),
        _ => None,
    })
}

fn click_at(app: &mut StrataAppState, ctx: &egui::Context, time: &mut f64, pos: Pos2) {
    let press = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    *time += 0.05;
    run_panel_frame(app, ctx, *time, vec![Event::PointerMoved(pos), press(true)]);
    *time += 0.05;
    run_panel_frame(app, ctx, *time, vec![press(false)]);
    *time += 0.05;
    run_panel_frame(app, ctx, *time, vec![]);
}

#[test]
fn clicking_dash_label_column_on_basemap_does_not_toggle_or_dirty() {
    let mut app = StrataAppState::new_startup();
    app.left_layers.add_satellite_basemap_layer();
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    app.is_dirty = false;

    let ctx = egui::Context::default();
    crate::gui_theme_fonts::configure_korean_fonts_and_theme(&ctx, &app.theme);
    let mut time = 0.0;
    let mut out = egui::FullOutput::default();
    for _ in 0..3 {
        time += 0.05;
        out = run_panel_frame(&mut app, &ctx, time, vec![]);
    }

    let dash_pos = find_text_pos(&out, "—").expect("basemap row must show — in label column");
    click_at(&mut app, &ctx, &mut time, dash_pos);

    assert!(!app.is_dirty, "clicking — on basemap row must not set is_dirty");
    assert!(
        !app.home_map.real_survey.label_visible.contains_key("위성지도 (VWorld)"),
        "clicking — on basemap row must not toggle label_visible"
    );

    // Sanity check: clicking the actual label column (면적) on survey_area still toggles and sets dirty.
    let area_lbl_pos = find_text_pos(&out, "면적").expect("survey_area row must show 면적");
    click_at(&mut app, &ctx, &mut time, area_lbl_pos);
    assert!(app.is_dirty, "clicking 면적 label column on survey_area must set is_dirty");
    assert_eq!(app.home_map.real_survey.label_visible.get("조사구역"), Some(&false));
}
