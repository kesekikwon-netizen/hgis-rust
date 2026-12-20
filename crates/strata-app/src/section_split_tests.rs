//! TDD tests for section_split (`MainWindowEditing.cpp:1282-1390`, `LayerOps.cpp:676-795`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use super::*;
use crate::app_state::StrataAppState;
use crate::left_layer_panel::LayerTreeEntry;
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::schema::LegendGroup;

fn add_poly_layer(
    app: &mut StrataAppState,
    key: &str,
    label: &str,
    srs_id: i32,
    wkts: &[&str],
) {
    let mut layer = LayerEditBuffer::default();
    layer.visible = true;
    for (i, wkt) in wkts.iter().enumerate() {
        let mut attrs = BTreeMap::new();
        attrs.insert("name".to_owned(), format!("{label}-{i}"));
        layer.add_unsaved_feature((*wkt).to_owned(), attrs);
    }
    app.survey_tables.push(SurveyFileTable {
        table: key.to_owned(),
        srs_id,
        geometry_type: "POLYGON".to_owned(),
        columns: vec![("name".to_owned(), "TEXT".to_owned())],
        baseline: layer.features.to_vec(),
        layer,
    });
    app.left_layers.entries.push(LayerTreeEntry {
        layer_key: key.to_owned(),
        label_ko: label.to_owned(),
        group: LegendGroup::SurveyData,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: false,
        snap_enabled: true,
        feature_count: wkts.len(),
    });
}

fn app_with_overlapping_layers() -> StrataAppState {
    let mut app = StrataAppState::new_startup();
    // Target: [0,0]..[10,10] (100 m^2 in EPSG:5187)
    add_poly_layer(
        &mut app,
        "feature_poly",
        "유구면",
        5187,
        &["POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))"],
    );
    // Boundary: [5,0]..[15,10] (overlaps [5,0]..[10,10] = 50 m^2 in EPSG:5187)
    add_poly_layer(
        &mut app,
        "survey_area",
        "조사구역",
        5187,
        &["POLYGON ((5 0, 15 0, 15 10, 5 10, 5 0))"],
    );
    app
}

#[test]
fn section_split_refuses_same_layer_with_cpp_error() {
    let mut app = app_with_overlapping_layers();
    let err = app
        .clip_layer_by_boundary("feature_poly", "feature_poly")
        .expect_err("same layer must be rejected");
    assert_eq!(err, SECTION_SPLIT_SAME_LAYER);
    assert_eq!(app.survey_tables.len(), 2);
}

#[test]
fn section_split_clips_into_new_layer_preserves_originals_and_undoes() {
    let mut app = app_with_overlapping_layers();
    let orig_target = app
        .survey_tables
        .iter()
        .find(|t| t.table == "feature_poly")
        .unwrap()
        .layer
        .features
        .clone();
    let orig_boundary = app
        .survey_tables
        .iter()
        .find(|t| t.table == "survey_area")
        .unwrap()
        .layer
        .features
        .clone();

    let new_key = app
        .clip_layer_by_boundary("feature_poly", "survey_area")
        .expect("clip should succeed");
    assert!(new_key.starts_with("clip_feature_poly"));
    assert_eq!(app.survey_tables.len(), 3);

    // Originals remain unchanged.
    assert_eq!(
        app.survey_tables
            .iter()
            .find(|t| t.table == "feature_poly")
            .unwrap()
            .layer
            .features,
        orig_target
    );
    assert_eq!(
        app.survey_tables
            .iter()
            .find(|t| t.table == "survey_area")
            .unwrap()
            .layer
            .features,
        orig_boundary
    );

    let clipped = app
        .survey_tables
        .iter()
        .find(|t| t.table == new_key)
        .expect("new clipped layer");
    assert_eq!(clipped.layer.features.len(), 1);
    let area = strata_engine::wkt_area(&clipped.layer.features[0].wkt_geom)
        .expect("valid clipped wkt")
        .abs();
    // Exact axis-aligned rectangle intersection in EPSG:5187: 5 * 10 = 50 m^2; allow 1e-6 m^2 float noise.
    assert!((area - 50.0).abs() < 1e-6, "expected 50 m^2, got {area}");
    assert_eq!(
        clipped.layer.features[0].attributes.get("name").map(String::as_str),
        Some("유구면-0")
    );
    let entry = app
        .left_layers
        .entries
        .iter()
        .find(|e| e.layer_key == new_key)
        .expect("legend entry");
    assert_eq!(entry.label_ko, "[클립] 유구면");
    assert!(app.status_left_message().contains("[클립] 유구면"));

    // Ctrl+Z (LayerAdded) removes the newly added layer cleanly.
    app.undo_map_action();
    assert!(!app.survey_tables.iter().any(|t| t.table == new_key));
    assert!(!app.left_layers.entries.iter().any(|e| e.layer_key == new_key));
}

#[test]
fn section_split_fails_closed_on_unknown_crs() {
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
        0,
        &["POLYGON ((5 0, 15 0, 15 10, 5 10, 5 0))"],
    );
    let err = app
        .clip_layer_by_boundary("feature_poly", "survey_area")
        .expect_err("unknown CRS must fail closed");
    assert_eq!(err, SECTION_SPLIT_CRS_ERR);
    assert_eq!(app.survey_tables.len(), 2);
}

#[test]
fn section_split_clips_line_layer_with_boundary_and_handles_cross_crs() {
    let mut app = StrataAppState::new_startup();
    // Target line in EPSG:5187 from (200_000, 450_000) to (200_020, 450_000) (20 m)
    let mut line_layer = LayerEditBuffer::default();
    line_layer.visible = true;
    let mut attrs = BTreeMap::new();
    attrs.insert("note".to_owned(), "단면".to_owned());
    line_layer.add_unsaved_feature(
        "LINESTRING (200000 450000, 200020 450000)".to_owned(),
        attrs,
    );
    app.survey_tables.push(SurveyFileTable {
        table: "feature_line".to_owned(),
        srs_id: 5187,
        geometry_type: "LINESTRING".to_owned(),
        columns: vec![("note".to_owned(), "TEXT".to_owned())],
        baseline: line_layer.features.to_vec(),
        layer: line_layer,
    });
    app.left_layers.entries.push(LayerTreeEntry {
        layer_key: "feature_line".to_owned(),
        label_ko: "유구선".to_owned(),
        group: LegendGroup::SurveyData,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: false,
        snap_enabled: true,
        feature_count: 1,
    });
    // Boundary box in EPSG:5186 covering x in [200_005, 200_015], y in [449_995, 450_005] of EPSG:5187
    let tr = strata_engine::Transformer::new(5187, 5186).expect("5187->5186");
    let corners = [
        [200_005.0, 449_995.0],
        [200_015.0, 449_995.0],
        [200_015.0, 450_005.0],
        [200_005.0, 450_005.0],
        [200_005.0, 449_995.0],
    ];
    let moved: Vec<String> = corners
        .iter()
        .map(|p| {
            let q = tr.transform(*p).expect("transform");
            format!("{} {}", q[0], q[1])
        })
        .collect();
    let b_wkt = format!("POLYGON (({}))", moved.join(", "));
    add_poly_layer(&mut app, "survey_area", "조사구역", 5186, &[&b_wkt]);

    let new_key = app
        .clip_layer_by_boundary("feature_line", "survey_area")
        .expect("cross-CRS line clip should succeed");
    let clipped = app.survey_tables.iter().find(|t| t.table == new_key).unwrap();
    assert_eq!(clipped.layer.features.len(), 1);
    let parts = strata_storage::gpkg_wkt::wkt_to_parts(&clipped.layer.features[0].wkt_geom).unwrap();
    let WkbGeometry::LineString(coords) = &parts[0] else { panic!("expected clipped line") };
    let len: f64 = coords.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    // 10 m segment clipped by PROJ round-trip boundary; allow 1 mm tolerance.
    assert!((len - 10.0).abs() < 1e-3, "expected ~10 m clipped line, got {len}");
    assert_eq!(clipped.layer.features[0].attributes.get("note").map(String::as_str), Some("단면"));
}

#[path = "section_split_tests_b.rs"]
mod extra_tests;
