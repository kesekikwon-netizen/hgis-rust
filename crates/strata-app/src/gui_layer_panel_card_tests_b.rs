//! Edge-case regression tests for `표시 설정` card widget ID isolation, interrupted drafts, and Escape abort (S3-10-FIX2).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;

use super::set_display_settings_open;
use crate::app_state::StrataAppState;
use crate::ref_vector::data::{LabelLook, LoadSpec, Look, PolygonFill};

const DRAFT_ID_KEY: &str = "ka_layer_label_size_draft";

fn make_survey_app() -> StrataAppState {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    for (key, table, col) in [
        (DomainLayerKey::FeaturePoly, "feature_poly", "feature_no"),
        (DomainLayerKey::SurveyArea, "survey_area", "survey_name"),
    ] {
        let mut layer = LayerEditBuffer::new(key);
        layer.add_unsaved_feature(
            "POLYGON ((200000 500000, 200020 500000, 200020 500020, 200000 500020, 200000 500000))".to_owned(),
            BTreeMap::new(),
        );
        let baseline = layer.features.to_vec();
        app.survey_tables.push(SurveyFileTable {
            table: table.to_owned(),
            srs_id: 5186,
            geometry_type: "POLYGON".to_owned(),
            columns: vec![(col.to_owned(), "TEXT".to_owned())],
            layer,
            baseline,
        });
    }
    for name in ["유구_면", "조사구역"] {
        app.home_map.real_survey.layer_visible.insert(name.to_owned(), true);
        app.home_map.real_survey.label_visible.insert(name.to_owned(), true);
    }
    app.is_dirty = false;
    app
}

fn add_ref_geology(app: &mut StrataAppState) {
    let label = Some(LabelLook {
        column: "기호",
        size_pt: 8.0,
        ink: [40, 40, 40],
        halo_mm: 0.6,
        halo: [255, 255, 255, 220],
        bold: false,
        closest_scale: None,
        inside_only: false,
    });
    let spec = LoadSpec {
        file: PathBuf::from("nonexistent_geology.gpkg"),
        table: "geology".to_owned(),
        work_epsg: 5187,
        look: Look::Polygons { stroke: [80, 80, 80, 130], width_mm: 0.12, fill: PolygonFill::None },
        label,
    };
    app.show_reference_vector_layer("ref_geology", "지질도(KIGAM 1:5만)", spec);
    app.is_dirty = false;
}

fn run_card(ctx: &egui::Context, app: &mut StrataAppState, events: Vec<Event>) -> egui::FullOutput {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 320.0));
    { let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), events, ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_layer_display_settings(ui)));
    }); out.textures_delta.clear(); out }
}

fn pt_values(out: &egui::FullOutput) -> Vec<(String, Pos2)> {
    // egui 0.37.0 `DragValue::atoms` (`drag_value.rs:398-403`) paints value and `" pt"` as adjacent shapes.
    out.shapes.windows(2).filter_map(|w| match (&w[0].shape, &w[1].shape) {
        (Shape::Text(val), Shape::Text(suf)) if suf.galley.text() == " pt" => {
            Some((format!("{}{}", val.galley.text(), suf.galley.text()), val.pos + val.galley.size() * 0.5))
        }
        _ => None,
    }).collect()
}

fn find_pt_pos(out: &egui::FullOutput, want: &str) -> Pos2 {
    pt_values(out).into_iter().find_map(|(t, pos)| (t == want).then_some(pos)).expect("DragValue pt text")
}

#[test]
fn drag_value_push_id_isolates_uncommitted_text_edit_across_layer_switch() {
    let mut app = make_survey_app();
    app.right_inspector.selected_layer_key = Some("유구_면".to_owned());
    let ctx = egui::Context::default();
    set_display_settings_open(&ctx, true);

    let out0 = run_card(&ctx, &mut app, vec![]);
    let pos = find_pt_pos(&out0, "8.0 pt");
    // Click DragValue to enter text edit mode and type "22" without pressing Enter.
    let _ = run_card(&ctx, &mut app, vec![
        Event::PointerMoved(pos),
        Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
    ]);
    let _ = run_card(&ctx, &mut app, vec![Event::Text("22".to_owned())]);

    // Switch to survey_area before Enter: survey_area must have its own DragValue ID and stay at 8.0 pt.
    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    let switched = run_card(&ctx, &mut app, vec![
        Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
    ]);
    let pt_texts: Vec<String> = pt_values(&switched).into_iter().map(|(t, _)| t).collect();
    assert_eq!(pt_texts, vec!["8.0 pt"], "uncommitted edit from feature_poly must not leak to survey_area");
    assert!(!app.home_map.real_survey.label_views.contains_key("survey_area"));
}

#[test]
fn interrupted_ref_vector_drag_and_hidden_layer_clear_stale_draft_without_committing() {
    let mut app = make_survey_app();
    add_ref_geology(&mut app);
    app.right_inspector.selected_layer_key = Some("지질도(KIGAM 1:5만)".to_owned());
    let ctx = egui::Context::default();
    set_display_settings_open(&ctx, true);
    let draft_id = egui::Id::unique(DRAFT_ID_KEY);

    // Case 1: stale draft left after panel collapse / tab switch clears on first non-drag frame without commit.
    ctx.data_mut(|d| d.insert_temp(draft_id, ("ref_geology".to_owned(), 19.0_f64)));
    let _ = run_card(&ctx, &mut app, vec![]);
    assert!(ctx.data(|d| d.get_temp::<(String, f64)>(draft_id)).is_none(), "stale draft must be cleared when not dragging");
    assert!((app.ref_vectors.spec_of("ref_geology").unwrap().label.unwrap().size_pt - 8.0).abs() < 1e-5);
    assert!(!app.is_dirty);

    // Case 2: hidden layer immediately ignores and clears any stale draft on the very first frame.
    ctx.data_mut(|d| d.insert_temp(draft_id, ("ref_geology".to_owned(), 21.0_f64)));
    app.home_map.real_survey.layer_visible.insert("지질도(KIGAM 1:5만)".to_owned(), false);
    let hidden_out = run_card(&ctx, &mut app, vec![]);
    assert!(ctx.data(|d| d.get_temp::<(String, f64)>(draft_id)).is_none(), "hidden layer must clear stale draft immediately");
    assert!(pt_values(&hidden_out).iter().any(|(t, _)| t == "8.0 pt"));
    assert!((app.ref_vectors.spec_of("ref_geology").unwrap().label.unwrap().size_pt - 8.0).abs() < 1e-5);
}

#[test]
fn escape_during_ref_vector_drag_aborts_without_committing() {
    let mut app = make_survey_app();
    add_ref_geology(&mut app);
    app.right_inspector.selected_layer_key = Some("지질도(KIGAM 1:5만)".to_owned());
    let ctx = egui::Context::default();
    set_display_settings_open(&ctx, true);
    let draft_id = egui::Id::unique(DRAFT_ID_KEY);

    let out0 = run_card(&ctx, &mut app, vec![]);
    let drag_pos = find_pt_pos(&out0, "8.0 pt");
    let _ = run_card(&ctx, &mut app, vec![
        Event::PointerMoved(drag_pos),
        Event::PointerButton { pos: drag_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    let drag_end = drag_pos + Vec2::new(30.0, 0.0);
    let _ = run_card(&ctx, &mut app, vec![Event::PointerMoved(drag_end)]);
    assert!(ctx.data(|d| d.get_temp::<(String, f64)>(draft_id)).is_some(), "drag must populate live draft");

    // Pressing Escape during drag aborts: clears draft and does not commit on Escape or subsequent release.
    let _ = run_card(&ctx, &mut app, vec![
        Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
    ]);
    assert!(ctx.data(|d| d.get_temp::<(String, f64)>(draft_id)).is_none(), "Escape must clear draft");
    let _ = run_card(&ctx, &mut app, vec![
        Event::PointerButton { pos: drag_end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
    ]);
    assert!((app.ref_vectors.spec_of("ref_geology").unwrap().label.unwrap().size_pt - 8.0).abs() < 1e-5, "Escape must abort without committing");
    assert!(!app.is_dirty);
}
