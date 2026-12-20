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

/// P0-3 + P1-2: `cached_checklist_snapshot` must invalidate when `ref_heritage:*`, `sheet_center`,
/// `legend_visible`, `removed_items`, or survey layer visibility change; scale element passes while
/// either `ScaleBar` or `ScaleText` remains on (`ChecklistStateSheets.cpp:99`); 1D axis-aligned
/// lines entering the map frame with an outside midpoint still intersect.
#[test]
fn cached_checklist_invalidates_on_heritage_pan_items_and_1d_line_intersects() {
    let dir = tempfile::tempdir().expect("temp");
    let mut app = opened_demo(dir.path());
    app.pick_sheet_scale(5_000);
    app.is_dirty = false;

    let s1 = crate::modal_export::cached_checklist_snapshot(&mut app);
    assert_eq!(app.modals.checklist_eval_count(), 1);
    assert!(s1.results.iter().find(|r| r.id == "HERITAGE_PLEDGE_SCOPE").unwrap().passed);

    // Adding a ref_heritage:* row without flipping is_dirty must invalidate cache.
    app.left_layers.entries.push(crate::left_layer_panel::LayerTreeEntry {
        layer_key: format!("{}designated_heritage:국가지정유산", crate::heritage_run::KEY_PREFIX),
        label_ko: "국가지정유산".to_owned(),
        group: strata_types::schema::LegendGroup::ReferenceMap,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: true,
        snap_enabled: false,
        feature_count: 1,
    });
    let s2 = crate::modal_export::cached_checklist_snapshot(&mut app);
    assert_eq!(app.modals.checklist_eval_count(), 2, "ref_heritage:* must invalidate cache");
    assert!(!s2.results.iter().find(|r| r.id == "HERITAGE_PLEDGE_SCOPE").unwrap().passed);

    // Removing ScaleBar alone still satisfies scale element while ScaleText stays on.
    app.remove_sheet_item(SheetItem::ScaleBar);
    let s3 = crate::modal_export::cached_checklist_snapshot(&mut app);
    assert_eq!(app.modals.checklist_eval_count(), 3, "removed_items must invalidate cache");
    assert!(s3.results.iter().find(|r| r.id == "SHEET_ELEMENTS").unwrap().passed);

    // Removing ScaleText as well now fails SHEET_ELEMENTS.
    app.remove_sheet_item(SheetItem::ScaleText);
    let s4 = crate::modal_export::cached_checklist_snapshot(&mut app);
    assert_eq!(app.modals.checklist_eval_count(), 4);
    assert!(!s4.results.iter().find(|r| r.id == "SHEET_ELEMENTS").unwrap().passed);

    // Panning sheet_center must invalidate cache and flip REQ_DRAWING_SITE_LOCATION.
    let center = app.sheet_map_center();
    app.drawing.sheet_center = Some([center[0] + 50_000.0, center[1] + 50_000.0]);
    let s5 = crate::modal_export::cached_checklist_snapshot(&mut app);
    assert_eq!(app.modals.checklist_eval_count(), 5, "sheet_center pan must invalidate cache");
    assert!(!s5.results.iter().find(|r| r.id == "REQ_DRAWING_SITE_LOCATION").unwrap().passed);

    // Toggling legend_visible must invalidate cache.
    app.drawing.sheet.legend_visible = false;
    let _s6 = crate::modal_export::cached_checklist_snapshot(&mut app);
    assert_eq!(app.modals.checklist_eval_count(), 6, "legend_visible must invalidate cache");

    // 1D vertical feature_line in work CRS (EPSG:5187) whose midpoint (+2,600 m) is outside the
    // 1:5,000 frame (±622.5 m) while its south end (+100 m) enters the frame.
    app.left_layers.ensure_domain_layer(strata_types::schema::DomainLayerKey::FeatureLine);
    let line_x = center[0] + 50_000.0;
    let line_y = center[1] + 50_000.0;
    if let Some(tbl) = app.survey_tables.iter_mut().find(|t| t.table == "feature_line") {
        tbl.srs_id = 5187;
        tbl.layer.features.clear();
        tbl.layer.add_unsaved_feature(
            format!("LINESTRING ({line_x} {}, {line_x} {})", line_y + 100.0, line_y + 5_100.0),
            std::collections::BTreeMap::new(),
        );
    }
    // Remove feature_poly so only the 1D vertical feature_line determines features_ext.
    app.left_layers.remove_by_key("feature_poly");
    let line_state = app.checklist_state();
    assert_eq!(
        line_state["layout_exists:feature_plan"],
        serde_json::json!(true),
        "1D axis-aligned line entering frame must intersect even when its midpoint is outside"
    );
    assert_eq!(
        line_state["sheet_covers_targets"],
        serde_json::json!(false),
        "1D line extending 5 km beyond frame must not count as covered"
    );

    // P1-2 (`S3-15a-FIX2`): adding a non-domain `LegendGroup::SurveyData` entry and toggling its
    // visibility must invalidate `cached_checklist_snapshot`.
    let _s7 = crate::modal_export::cached_checklist_snapshot(&mut app);
    let before = app.modals.checklist_eval_count();
    app.left_layers.entries.push(crate::left_layer_panel::LayerTreeEntry {
        layer_key: "user_vector:custom_survey".to_owned(),
        label_ko: "사용자 조사도형".to_owned(),
        group: strata_types::schema::LegendGroup::SurveyData,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: true,
        snap_enabled: false,
        feature_count: 1,
    });
    let _s8 = crate::modal_export::cached_checklist_snapshot(&mut app);
    assert_eq!(
        app.modals.checklist_eval_count(),
        before + 1,
        "adding a non-domain SurveyData legend entry must invalidate checklist cache"
    );
    app.home_map.real_survey.layer_visible.insert("사용자 조사도형".to_owned(), false);
    let _s9 = crate::modal_export::cached_checklist_snapshot(&mut app);
    assert_eq!(
        app.modals.checklist_eval_count(),
        before + 2,
        "toggling non-domain SurveyData visibility must invalidate checklist cache"
    );
}
