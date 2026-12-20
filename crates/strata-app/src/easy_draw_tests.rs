//! TDD tests for easy_draw (`MainWindowEditing.cpp:1035-1085`, `KaCaptureMapTool.cpp:278-285,323-362`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use super::*;
use crate::app_state::StrataAppState;
use strata_canvas2d::map_tools::MapToolKind;

fn open_demo() -> (StrataAppState, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("demo.gpkg");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"),
        &path,
    )
    .expect("copy demo");
    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&path));
    app.active_tab = crate::app_state::MainTab::Map;
    (app, dir)
}

#[test]
fn easy_draw_without_survey_prompts_and_does_not_start_capture() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = crate::app_state::MainTab::Map;
    app.start_easy_draw();
    assert_eq!(app.status_left_message(), EASY_DRAW_NO_SURVEY_MSG);
    assert!(app.edit_layer_key.is_none());
    assert!(!app.draw_sketch.easy_draw);
    assert_ne!(app.active_tool, MapToolKind::DrawPolygon);
}

#[test]
fn easy_draw_creates_and_reuses_user_poly_layer_with_cpp_status() {
    let (mut app, _dir) = open_demo();
    app.start_easy_draw();
    assert_eq!(app.status_left_message(), EASY_DRAW_STATUS_MSG);
    assert!(app.home_map.cad.snap_enabled);
    assert!(app.draw_sketch.easy_draw);
    assert_eq!(app.active_tool, MapToolKind::DrawPolygon);
    let key1 = app.edit_layer_key.clone().expect("edit layer key");
    assert!(key1.starts_with("user_poly"), "expected user_poly* key, got {key1}");
    assert_eq!(
        app.left_layers
            .entries
            .iter()
            .filter(|e| e.label_ko == EASY_DRAW_NAME && e.layer_key.starts_with("user_poly"))
            .count(),
        1
    );
    assert!(app.survey_tables.iter().any(|t| t.table == key1));

    // Calling again reuses the existing layer instead of adding a duplicate.
    app.start_easy_draw();
    assert_eq!(app.edit_layer_key.as_deref(), Some(key1.as_str()));
    assert_eq!(
        app.left_layers
            .entries
            .iter()
            .filter(|e| e.label_ko == EASY_DRAW_NAME && e.layer_key.starts_with("user_poly"))
            .count(),
        1
    );
}

#[test]
fn easy_draw_auto_adds_vertex_on_vertex_snap_and_dwells_on_edge_snap() {
    let mut s = crate::draw_sketch::DrawSketch {
        points: vec![[0.0, 0.0]],
        easy_draw: true,
        ..Default::default()
    };
    let (added, repaint) = s.easy_hover(Some([10.0, 0.0]), true, 1.0, 0.1);
    assert!(added, "snapping to a vertex must immediately add it");
    assert!(repaint.is_none());
    assert_eq!(s.points, vec![[0.0, 0.0], [10.0, 0.0]]);

    // Hovering on an edge starts a 700 ms dwell (KaEditTolerance::kEasyDrawDwellMs).
    let (added, repaint) = s.easy_hover(Some([10.0, 5.0]), false, 2.0, 0.1);
    assert!(!added);
    assert!(repaint.is_some());
    let (added, _) = s.easy_hover(Some([10.0, 5.0]), false, 2.5, 0.1);
    assert!(!added, "500 ms is before the 700 ms dwell");
    let (added, _) = s.easy_hover(Some([10.0, 5.0]), false, 2.75, 0.1);
    assert!(added, "750 ms must commit the dwell point");
    assert_eq!(s.points, vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]]);
}

#[test]
fn easy_draw_click_on_existing_sketch_vertex_truncates_and_undo_removes_last() {
    let mut s = crate::draw_sketch::DrawSketch {
        points: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
        easy_draw: true,
        ..Default::default()
    };
    assert!(s.easy_press_left([10.0, 0.0], 0.1));
    assert_eq!(s.points, vec![[0.0, 0.0], [10.0, 0.0]]);
    assert!(s.undo_last());
    assert_eq!(s.points, vec![[0.0, 0.0]]);
}
