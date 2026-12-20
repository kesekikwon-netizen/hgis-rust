//! TDD tests for select context menu CM3 (`KaFeatureSelectTool.cpp:276-420`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use super::*;
use crate::app_state::StrataAppState;
use crate::left_layer_panel::LayerTreeEntry;
use strata_canvas2d::map_tools::MapToolKind;
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::schema::LegendGroup;

fn make_app_with_polygon(geom_type: &str, wkt: &str) -> (StrataAppState, i64) {
    let mut app = StrataAppState::new_startup();
    app.active_tool = MapToolKind::Select;
    app.home_map.viewport.meters_per_pixel = 0.25;
    let mut layer = LayerEditBuffer::default();
    layer.visible = true;
    let fid = layer.add_unsaved_feature(wkt.to_owned(), BTreeMap::new());
    app.survey_tables.push(SurveyFileTable {
        table: "feature_poly".to_owned(),
        srs_id: 5187,
        geometry_type: geom_type.to_owned(),
        columns: Vec::new(),
        baseline: layer.features.to_vec(),
        layer,
    });
    app.left_layers.entries.push(LayerTreeEntry {
        layer_key: "feature_poly".to_owned(),
        label_ko: "유구면".to_owned(),
        group: LegendGroup::SurveyData,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: false,
        snap_enabled: true,
        feature_count: 1,
    });
    app.home_map.selected_shape = Some(("feature_poly".to_owned(), fid));
    (app, fid)
}

#[test]
fn select_menu_offers_delete_vertex_with_polygon_min_guard() {
    // Triangle (4 ring coords) -> 점삭제 shown but disabled with exact C++ reason.
    let (app, _) = make_app_with_polygon(
        "POLYGON",
        "POLYGON ((0 0, 20 0, 10 20, 0 0))",
    );
    let items = app.build_select_context_menu([0.5, 0.5]);
    let del = items
        .iter()
        .find(|i| i.label == "점삭제")
        .expect("점삭제 must be offered near vertex");
    assert!(!del.enabled);
    assert_eq!(del.tooltip, "면은 꼭짓점 3개보다 줄일 수 없습니다.");
}

#[test]
fn select_menu_offers_insert_vertex_on_edge() {
    let (app, _) = make_app_with_polygon(
        "POLYGON",
        "POLYGON ((0 0, 20 0, 20 20, 0 20, 0 0))",
    );
    let items = app.build_select_context_menu([10.0, 0.5]);
    let add = items
        .iter()
        .find(|i| i.label == "점추가")
        .expect("점추가 must be offered near edge");
    assert!(add.enabled);
}

#[test]
fn select_menu_offers_inner_piece_actions_and_removes_hole() {
    let (mut app, _) = make_app_with_polygon(
        "MULTIPOLYGON",
        "MULTIPOLYGON (((0 0, 100 0, 100 100, 0 100, 0 0), (20 20, 40 20, 40 40, 20 40, 20 20)), ((60 60, 80 60, 80 80, 60 80, 60 60)))",
    );
    // Right-click inside the hole (30, 30) -> 안쪽 도형 지우기 only.
    let hole_items = app.build_select_context_menu([30.0, 30.0]);
    let rm = hole_items
        .iter()
        .find(|i| i.label == "안쪽 도형 지우기")
        .expect("hole removal item");
    assert!(rm.enabled);
    assert!(!hole_items.iter().any(|i| i.label == "안쪽 도형만큼 구멍 내기"));

    // Right-click inside the nested part (70, 70) -> both actions.
    let nested_items = app.build_select_context_menu([70.0, 70.0]);
    assert!(nested_items.iter().any(|i| i.label == "안쪽 도형 지우기"));
    assert!(nested_items.iter().any(|i| i.label == "안쪽 도형만큼 구멍 내기"));

    // Execute hole removal.
    let SelectMenuAction::RemoveInnerPiece { piece, cut_hole } = rm.action.clone() else {
        panic!("expected RemoveInnerPiece");
    };
    assert!(app.remove_inner_piece(piece, cut_hole));
    let wkt = &app.survey_tables[0].layer.features[0].wkt_geom;
    let parts = strata_storage::gpkg_wkt::wkt_to_parts(wkt).expect("valid wkt");
    let strata_storage::wkb_codec::WkbGeometry::Polygon(rings) = &parts[0] else {
        panic!("expected polygon");
    };
    assert_eq!(rings.len(), 1, "hole ring should be removed");
}

#[test]
fn select_menu_offers_erase_overlap_when_two_polygons_selected_without_vertex_or_piece() {
    let (mut app, _fid1) = make_app_with_polygon(
        "POLYGON",
        "POLYGON ((0 0, 20 0, 20 20, 0 20, 0 0))",
    );
    let fid2 = app.survey_tables[0].layer.add_unsaved_feature(
        "POLYGON ((10 0, 30 0, 30 20, 10 20, 10 0))".to_owned(),
        BTreeMap::new(),
    );
    app.home_map.also_selected = vec![("feature_poly".to_owned(), fid2)];
    let items = app.build_select_context_menu([15.0, 10.0]);
    let erase = items
        .iter()
        .find(|i| i.label == "겹친 곳 지우기")
        .expect("겹친 곳 지우기 must appear for multi-selected polygons");
    assert!(erase.enabled);
}

#[test]
fn select_menu_guards_line_minimum_vertices() {
    let (app, _) = make_app_with_polygon("LINESTRING", "LINESTRING (0 0, 20 0)");
    let items = app.build_select_context_menu([0.5, 0.2]);
    let del = items
        .iter()
        .find(|i| i.label == "점삭제")
        .expect("점삭제 must be offered near line vertex");
    assert!(!del.enabled);
    assert_eq!(del.tooltip, "선은 꼭짓점 2개보다 줄일 수 없습니다.");
}

#[test]
fn select_menu_empty_when_no_selection() {
    let mut app = StrataAppState::new_startup();
    app.active_tool = MapToolKind::Select;
    assert!(app.build_select_context_menu([500.0, 500.0]).is_empty());
}

#[test]
fn select_menu_insert_vertex_works_at_13px_between_10px_and_16px() {
    let (mut app, _) = make_app_with_polygon(
        "POLYGON",
        "POLYGON ((0 0, 20 0, 20 20, 0 20, 0 0))",
    );
    // mupp = 0.25 m/px -> 13 px = 3.25 m (> 10 px = 2.5 m, <= 16 px = 4.0 m)
    let items = app.build_select_context_menu([10.0, 3.25]);
    let add = items
        .iter()
        .find(|i| i.label == "점추가")
        .expect("점추가 must be offered at 13 px");
    let SelectMenuAction::InsertVertex { place } = add.action else {
        panic!("expected InsertVertex");
    };
    assert!(
        app.insert_vertex_at_tol(place, super::SEGMENT_MENU_PX),
        "insert_vertex_at_tol must succeed with the same 16 px tolerance"
    );
    let parts = strata_storage::gpkg_wkt::wkt_to_parts(&app.survey_tables[0].layer.features[0].wkt_geom).unwrap();
    let strata_storage::wkb_codec::WkbGeometry::Polygon(rings) = &parts[0] else {
        panic!("expected polygon");
    };
    assert_eq!(rings[0].len(), 6, "vertex inserted into polygon ring");
}

#[test]
fn select_menu_consumes_escape_without_clearing_active_vertex_or_tool() {
    use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, RawInput, Rect};
    let (mut app, _) = make_app_with_polygon(
        "POLYGON",
        "POLYGON ((0 0, 20 0, 20 20, 0 20, 0 0))",
    );
    app.active_tab = crate::app_state::MainTab::Map;
    app.home_map.active_vertex = Some(0);
    let ctx = egui::Context::default();
    let items = app.build_select_context_menu([0.2, 0.2]);
    assert!(!items.is_empty());
    app.store_select_context_menu(&ctx, [400.0, 300.0], items);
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
    assert!(!app.home_map.select_menu_open, "Escape closes select menu");
    assert_eq!(app.home_map.active_vertex, Some(0), "Escape must not leak to active_vertex");
    assert_eq!(app.active_tool, MapToolKind::Select, "Escape must not leave Select tool");
}
