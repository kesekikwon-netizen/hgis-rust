//! Tests for one-click merged survey-area EPSG:5179 SHP export (`검수·제출`, `→ 제출 5179`, `Ctrl+E`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use eframe::egui;
use strata_engine::{read_shapefile, shapefile_facts, Cell};
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::WorkCrs;
use strata_types::schema::{DomainLayerKey, LegendGroup};

use super::super::export5179::{is_export5179_running, poll_export5179};
use super::super::ui_state::reset_ui_state_for_test;
use crate::app_state::StrataAppState;
use crate::left_layer_panel::LayerTreeEntry;

fn make_area_table(table: &str, srs_id: i32, wkts: &[&str], survey_name: &str) -> SurveyFileTable {
    let mut layer = LayerEditBuffer::new(DomainLayerKey::SurveyArea);
    for wkt in wkts {
        let mut attrs = BTreeMap::new();
        if !survey_name.is_empty() {
            attrs.insert("survey_name".to_owned(), survey_name.to_owned());
        }
        layer.add_unsaved_feature((*wkt).to_owned(), attrs);
    }
    let baseline = layer.features.to_vec();
    SurveyFileTable {
        table: table.to_owned(),
        srs_id,
        geometry_type: "POLYGON".to_owned(),
        columns: vec![("survey_name".to_owned(), "TEXT".to_owned())],
        layer,
        baseline,
    }
}

fn area_entry(key: &str, label: &str) -> LayerTreeEntry {
    LayerTreeEntry {
        layer_key: key.to_owned(),
        label_ko: label.to_owned(),
        group: LegendGroup::SurveyData,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: false,
        snap_enabled: true,
        feature_count: 1,
    }
}

#[test]
fn ribbon_submit_click_opens_no_modal_and_reports_empty_when_no_survey_area() {
    reset_ui_state_for_test();
    let mut app = StrataAppState::new_startup();
    app.handle_ribbon_click("검수·제출");
    assert!(app.modals.active.is_none(), "must NOT open ExportSubmitPackage modal");
    assert!(app.status_left_message().contains("조사구역이 없습니다"), "got: {}", app.status_left_message());
}

#[test]
fn ribbon_submit_dissolves_overlapping_and_disjoint_visible_survey_areas_into_one_5179_feature() {
    reset_ui_state_for_test();
    let dir = tempfile::tempdir().unwrap();
    let out_shp = dir.path().join("merged_survey_5179.shp");
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.convert_5179_target_override = Some(out_shp.clone());

    // Two overlapping 100x100 squares in survey_area (union = 15,000 m²) + 1 disjoint 50x50 square in survey_area_2 (2,500 m²)
    // + 1 hidden survey_area_3 that must be excluded.
    let s1 = "POLYGON ((200000 350000, 200100 350000, 200100 350100, 200000 350100, 200000 350000))";
    let s2 = "POLYGON ((200050 350000, 200150 350000, 200150 350100, 200050 350100, 200050 350000))";
    let s3 = "POLYGON ((200400 350000, 200450 350000, 200450 350050, 200400 350050, 200400 350000))";
    let hidden = "POLYGON ((201000 350000, 201200 350000, 201200 350200, 201000 350200, 201000 350000))";

    app.survey_tables.push(make_area_table("survey_area", 5187, &[s1, s2], "동촌동 표본조사"));
    app.survey_tables.push(make_area_table("survey_area_2", 5187, &[s3], ""));
    app.survey_tables.push(make_area_table("survey_area_3", 5187, &[hidden], ""));
    app.left_layers.entries.push(area_entry("survey_area", "조사구역"));
    app.left_layers.entries.push(area_entry("survey_area_2", "조사구역 2"));
    app.left_layers.entries.push(area_entry("survey_area_3", "숨긴 조사구역"));
    app.home_map.real_survey.layer_visible.insert("조사구역".to_owned(), true);
    app.home_map.real_survey.layer_visible.insert("조사구역 2".to_owned(), true);
    app.home_map.real_survey.layer_visible.insert("숨긴 조사구역".to_owned(), false);

    app.handle_ribbon_click("검수·제출");
    assert!(app.modals.active.is_none(), "must never open the old modal dialog");
    assert!(is_export5179_running(&app), "background worker must start");

    let ctx = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(10);
    while is_export5179_running(&app) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(15));
        poll_export5179(&mut app, &ctx);
    }
    assert!(!is_export5179_running(&app), "worker timed out");
    assert!(out_shp.is_file(), "merged 5179 shapefile missing; status={}", app.status_left_message());
    assert!(app.status_left_message().contains("3개를 1개로 자동 병합"), "got: {}", app.status_left_message());

    let facts = shapefile_facts(&out_shp, "UTF-8").expect("read shapefile facts");
    assert_eq!(facts.epsg, Some(5179), "output CRS must be EPSG:5179");
    assert_eq!(facts.rows, 1, "merged survey area must be exactly 1 unified feature");

    let mut areas = Vec::new();
    let mut part_cnts = Vec::new();
    let _ = read_shapefile(&out_shp, "UTF-8", &["area_m2", "part_cnt"], &mut |row| {
        if let Some(Cell::Real(a)) = row.cells.first() { areas.push(*a); }
        if let Some(Cell::Integer(n)) = row.cells.get(1) { part_cnts.push(*n); }
        true
    }).expect("read merged attrs");
    assert_eq!(part_cnts, vec![3]);
    assert_eq!(areas.len(), 1);
    assert!((areas[0] - 17_500.0).abs() < 1e-2, "expected 17500 m², got {}", areas[0]);
    reset_ui_state_for_test();
}
