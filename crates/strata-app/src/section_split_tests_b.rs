//! Regression tests for section_split point intersection, LayerAdded undo selection,
//! Escape ownership, and FieldError warnings (W2-A-FIX1).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, RawInput, Rect};
use strata_canvas2d::map_tools::MapToolKind;
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::schema::LegendGroup;

use super::add_poly_layer;
use crate::app_state::{MainTab, StrataAppState};
use crate::left_layer_panel::LayerTreeEntry;

#[test]
fn section_split_point_uses_intersects_to_keep_boundary_point() {
    let mut app = StrataAppState::new_startup();
    let mut pts = LayerEditBuffer::default();
    pts.visible = true;
    pts.add_unsaved_feature("POINT (5 5)".to_owned(), BTreeMap::new());
    pts.add_unsaved_feature("POINT (0 5)".to_owned(), BTreeMap::new());
    pts.add_unsaved_feature("POINT (20 5)".to_owned(), BTreeMap::new());
    app.survey_tables.push(SurveyFileTable {
        table: "artifact_point".to_owned(),
        srs_id: 5187,
        geometry_type: "POINT".to_owned(),
        columns: Vec::new(),
        baseline: pts.features.to_vec(),
        layer: pts,
    });
    app.left_layers.entries.push(LayerTreeEntry::new_pt("artifact_point", "유물", 3));
    add_poly_layer(
        &mut app,
        "survey_area",
        "조사구역",
        5187,
        &["POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))"],
    );
    let new_key = app
        .clip_layer_by_boundary("artifact_point", "survey_area")
        .expect("point clip should succeed");
    let clipped = app.survey_tables.iter().find(|t| t.table == new_key).unwrap();
    let wkts: Vec<&str> = clipped.layer.features.iter().map(|f| f.wkt_geom.as_str()).collect();
    assert_eq!(wkts.len(), 2, "inside and boundary points kept, outside dropped: {wkts:?}");
    assert!(wkts.iter().any(|w| w.contains("0 5")), "boundary point must be kept via Intersects");
}

trait EntryExt {
    fn new_pt(key: &str, label: &str, count: usize) -> Self;
}
impl EntryExt for crate::left_layer_panel::LayerTreeEntry {
    fn new_pt(key: &str, label: &str, count: usize) -> Self {
        Self {
            layer_key: key.to_owned(),
            label_ko: label.to_owned(),
            group: LegendGroup::SurveyData,
            visible: true,
            opacity: 1.0,
            brightness: 0.0,
            read_only: false,
            snap_enabled: true,
            feature_count: count,
        }
    }
}

#[test]
fn layer_added_undo_retains_other_also_selected_and_falls_back() {
    let mut app = StrataAppState::new_startup();
    add_poly_layer(
        &mut app,
        "feature_poly",
        "유구면",
        5187,
        &["POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))"],
    );
    add_poly_layer(
        &mut app,
        "survey_area",
        "조사구역",
        5187,
        &["POLYGON ((5 0, 15 0, 15 10, 5 10, 5 0))"],
    );
    let new_key = app.clip_layer_by_boundary("feature_poly", "survey_area").unwrap();
    app.home_map.also_selected = vec![
        ("feature_poly".to_owned(), -1),
        (new_key.clone(), -1),
    ];
    app.home_map.selected_shape = Some((new_key.clone(), -1));
    app.undo_map_action();
    assert_eq!(app.home_map.selected_shape, Some(("feature_poly".to_owned(), -1)));
    assert!(app.home_map.also_selected.is_empty());
}

#[test]
fn section_split_dialog_consumes_escape_and_warns_field_on_same_layer() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.active_tool = MapToolKind::Select;
    add_poly_layer(
        &mut app,
        "feature_poly",
        "유구면",
        5187,
        &["POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))"],
    );
    add_poly_layer(
        &mut app,
        "survey_area",
        "조사구역",
        5187,
        &["POLYGON ((5 0, 15 0, 15 10, 5 10, 5 0))"],
    );
    app.home_map.selected_shape = Some(("feature_poly".to_owned(), -1));
    app.home_map.active_vertex = Some(0);
    let ctx = egui::Context::default();
    app.open_section_split_dialog(&ctx);
    assert!(app.home_map.section_split_open);
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        events: vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        }],
        ..Default::default()
    };
    ctx.run_pass(raw, |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }).textures_delta.clear();
    assert!(!app.home_map.section_split_open, "Escape closes section split dialog");
    assert_eq!(app.home_map.active_vertex, Some(0), "Escape must not leak to active_vertex");
    assert_eq!(app.active_tool, MapToolKind::Select, "Escape must not leave Select tool");

    // Trigger same-layer error through dialog button and verify FieldError::warn.
    app.open_section_split_dialog(&ctx);
    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    app.open_section_split_dialog(&ctx);
    let run_btn = {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let mut out = ctx.run_pass(raw, |ctx| {
            let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
        }); out.textures_delta.clear();
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "분리 실행" => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()).center())
                }
                _ => None,
            })
            .expect("분리 실행 button")
    };
    for pressed in [true, false] {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            events: vec![Event::PointerButton {
                pos: run_btn,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            }],
            ..Default::default()
        };
        ctx.run_pass(raw, |ctx| {
            let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
        }).textures_delta.clear();
    }
    let err = app.field_error.as_ref().expect("FieldError::warn must open on clip failure");
    assert_eq!(err.title, "구간 분리");
    assert_eq!(err.what, "같은 레이어로는 구간을 나눌 수 없습니다.");
}
