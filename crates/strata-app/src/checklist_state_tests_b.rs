//! S3-15a TDD tests for `checklist_state.rs`: real `ref_heritage:*` pledge check and composed
//! working sheet evaluation (`ProjectStateBuilder.cpp:89-139`, `ChecklistStateSheets.cpp:52-108`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use strata_check_export::checklist_engine::ChecklistEngine;
use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_refmap::heritage::{CODE_COLUMN, DATASETS, NAME_COLUMN, TABLE};
use strata_refmap::heritage_load::Loaded;

use super::sample;
use crate::app_state::{MainTab, StrataAppState};
use crate::tab_drawing::SheetItem;

fn opened_demo(dir: &Path) -> StrataAppState {
    let path = dir.join("demo.gpkg");
    std::fs::copy(sample("samples/demo_survey/demo.gpkg"), &path).expect("copy demo");
    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&path));
    app
}

fn make_heritage(dir: &Path, center: [f64; 2]) -> Loaded {
    let file = dir.join("국가지정유산.gpkg");
    let layout = TableLayout {
        table: TABLE,
        epsg: 5187,
        kind: ShapeKind::Polygons,
        columns: &[(NAME_COLUMN, ColumnKind::Text), (CODE_COLUMN, ColumnKind::Text)],
    };
    let (x, y, h) = (center[0], center[1], 30.0);
    let ring = vec![
        [x - h, y - h],
        [x + h, y - h],
        [x + h, y + h],
        [x - h, y + h],
        [x - h, y - h],
    ];
    let row = Row {
        shapes: Shapes::Polygons(vec![vec![ring]]),
        cells: vec![Cell::Text("유적 A".to_owned()), Cell::Null],
    };
    write_new_table(&file, &layout, &mut std::iter::once(row)).expect("gpkg");
    Loaded {
        title: "국가지정유산".to_owned(),
        file,
        sites: 1,
        kind: ShapeKind::Polygons,
        named: true,
    }
}

/// P0-3a: `HERITAGE_PLEDGE_SCOPE` must turn `false` when a real `ref_heritage:*` layer is loaded
/// in `left_layers` (even when legacy `real_survey.heritage_polys` is empty), and return `true`
/// once heritage layers are removed (`HeritagePledge.cpp:89-109`).
#[test]
fn heritage_pledge_scope_tracks_real_ref_heritage_layers() {
    let dir = tempfile::tempdir().expect("temp");
    let mut app = opened_demo(dir.path());
    assert!(app.home_map.real_survey.heritage_polys.is_empty());
    assert_eq!(app.checklist_state()["HERITAGE_PLEDGE_SCOPE"], serde_json::json!(true));

    let center = app.sheet_map_center();
    app.show_heritage_layers(&DATASETS[0], &[make_heritage(dir.path(), center)]);
    assert!(app.home_map.real_survey.heritage_polys.is_empty(), "legacy fixture remains empty");

    let state = app.checklist_state();
    assert_eq!(
        state["HERITAGE_PLEDGE_SCOPE"],
        serde_json::json!(false),
        "real ref_heritage:* layer must trigger HERITAGE_PLEDGE_SCOPE warning"
    );
    let results = ChecklistEngine::with_default_rules().evaluate(&state);
    let pledge = results.iter().find(|r| r.id == "HERITAGE_PLEDGE_SCOPE").expect("rule");
    assert!(!pledge.passed);
    assert_eq!(pledge.severity, "warn");

    app.remove_heritage_rows();
    assert_eq!(app.checklist_state()["HERITAGE_PLEDGE_SCOPE"], serde_json::json!(true));
}

/// P0-3b: `layout_exists:*`, `sheet_covers_targets`, and `sheet_has_elements` reflect the real
/// composed working sheet state even after closing the Drawing tab (`ProjectStateBuilder.cpp:89-139`).
#[test]
fn composed_sheet_updates_layout_exists_coverage_and_elements() {
    let dir = tempfile::tempdir().expect("temp");
    let mut app = opened_demo(dir.path());

    // Uncomposed default sheet leaves all four layout_exists:* false.
    let before = app.checklist_state();
    assert_eq!(before["layout_exists:site_location"], serde_json::json!(false));
    assert_eq!(before["layout_exists:feature_plan"], serde_json::json!(false));
    assert_eq!(before["layout_exists:survey_area_map"], serde_json::json!(false));
    assert_eq!(before["layout_exists:feature_detail"], serde_json::json!(false));

    // Compose at 1:5,000 centered on survey area, then close Drawing tab.
    app.open_studio_tab(MainTab::Drawing);
    app.pick_sheet_scale(5_000);
    app.close_studio_tab(MainTab::Drawing);

    let composed = app.checklist_state();
    assert_eq!(composed["layout_exists:site_location"], serde_json::json!(true));
    assert_eq!(composed["layout_exists:feature_plan"], serde_json::json!(true));
    assert_eq!(composed["layout_exists:survey_area_map"], serde_json::json!(true));
    assert_eq!(
        composed["layout_exists:feature_detail"],
        serde_json::json!(false),
        "1:5,000 is coarser than 1:200 max scale for 개별유구실측도"
    );
    assert_eq!(composed["sheet_covers_targets"], serde_json::json!(true));
    assert_eq!(composed["sheet_has_elements"], serde_json::json!(true));

    let results = ChecklistEngine::with_default_rules().evaluate(&composed);
    assert!(results.iter().find(|r| r.id == "REQ_DRAWING_SITE_LOCATION").unwrap().passed);
    assert!(results.iter().find(|r| r.id == "REQ_DRAWING_FEATURE_PLAN").unwrap().passed);
    assert!(!results.iter().find(|r| r.id == "REQ_DRAWING_FEATURE_DETAIL").unwrap().passed);

    // At 1:200 centered on the feature, 개별유구실측도 passes (kFeatureDetailMaxScale = 200.0).
    let feature_ext = app
        .survey_tables
        .iter()
        .find(|t| t.table == "feature_poly")
        .and_then(|t| crate::survey_paint_layers::table_extent_in(t, app.work_crs))
        .expect("feature_poly extent");
    app.drawing.sheet_center = Some([
        0.5 * (feature_ext[0] + feature_ext[2]),
        0.5 * (feature_ext[1] + feature_ext[3]),
    ]);
    app.pick_sheet_scale(200);
    assert_eq!(app.checklist_state()["layout_exists:feature_detail"], serde_json::json!(true));

    // Panning 50 km away makes the sheet miss targets and sets `sheet_covers_targets == false`.
    app.pick_sheet_scale(5_000);
    app.drawing.sheet_center = Some([feature_ext[0] + 50_000.0, feature_ext[1] + 50_000.0]);
    let panned = app.checklist_state();
    assert_eq!(panned["layout_exists:site_location"], serde_json::json!(false));
    assert_eq!(panned["layout_exists:feature_plan"], serde_json::json!(false));
    assert_eq!(panned["sheet_covers_targets"], serde_json::json!(false));
    let cut_note = panned["notes"]["sheet_covers_targets"].as_str().unwrap_or("");
    assert!(cut_note.contains("조사구역") && cut_note.contains("유구"), "{cut_note}");

    // Removing the north arrow flips `sheet_has_elements` to `false` with note mentioning 방위.
    app.remove_sheet_item(SheetItem::NorthArrow);
    let missing = app.checklist_state();
    assert_eq!(missing["sheet_has_elements"], serde_json::json!(false));
    let miss_note = missing["notes"]["sheet_has_elements"].as_str().unwrap_or("");
    assert!(miss_note.contains("방위"), "{miss_note}");
}
