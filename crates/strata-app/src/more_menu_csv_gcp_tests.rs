//! Tests for CSV control point preview, X/Y swap suggestion, WGS84->TM PROJ transform,
//! absent Z omission, CRS fail-closed validation, and undoable import
//! (`MainWindow.cpp:2538-2578`, `ControlPointCsv.cpp:399-400,508-524`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use strata_engine::Transformer;
use strata_types::crs::WorkCrs;

#[test]
fn preview_detects_swapped_gyeongju_tm_with_survey_extent_and_wgs84_order() {
    // Gyeongju survey_area box in EPSG:5187: E ~219_000, N ~360_000.
    let gyeongju_ext = [218_500.0, 359_500.0, 219_500.0, 360_500.0];

    let normal_csv = "ID,X,Y,Z\nCP1,219000,360000,45.2\nCP2,219100,360050,46.0\n";
    let p1 = preview_control_csv_with_extent(normal_csv.as_bytes(), WorkCrs::Epsg5187, Some(gyeongju_ext));
    assert!(p1.ok, "err: {:?}", p1.error);
    assert_eq!(p1.points.len(), 2);
    assert!(!p1.swap_suggested);

    // Swapped Gyeongju TM (N=360000, E=219000) is detected using survey_area distance.
    let swapped_gj = "ID,X,Y\nCP1,360000,219000\nCP2,360050,219100\n";
    let p2 = preview_control_csv_with_extent(swapped_gj.as_bytes(), WorkCrs::Epsg5187, Some(gyeongju_ext));
    assert!(p2.ok);
    assert!(p2.swap_suggested, "expected swap suggestion against survey extent: {}", p2.summary);
    assert_eq!(p2.points[0].z, None, "absent Z must stay None, not fabricated 0");

    // Swapped WGS84 (lat, lon) without survey_area.
    let swapped_ll = "ID,X,Y,Z\nG1,35.8347,129.2190,42.0\n";
    let p3 = preview_control_csv_with_extent(swapped_ll.as_bytes(), WorkCrs::Epsg5187, None);
    assert!(p3.ok);
    assert!(p3.swap_suggested, "expected swap suggestion for lat,lon order: {}", p3.summary);
}

#[test]
fn import_transforms_wgs84_to_epsg5187_omits_absent_z_and_supports_undo() {
    let dir = tempfile::tempdir().expect("temp");
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.survey_path = Some(dir.path().join("survey.gpkg"));

    let csv = "ID,X,Y\nW1,129.2190,35.8347\n";
    let preview = preview_control_csv_with_extent(csv.as_bytes(), WorkCrs::Epsg5187, None);
    assert!(preview.ok);
    let (added, total) = import_control_points(&mut app, &preview.points, false).expect("import");
    assert_eq!((added, total), (1, 1));

    let expected = Transformer::new(4326, 5187)
        .expect("proj")
        .transform([129.2190, 35.8347])
        .expect("tx");
    let table = app.survey_tables.iter().find(|t| t.table == "control_points").expect("table");
    let feat = &table.layer.features[0];
    let x: f64 = feat.attributes.get("x").unwrap().parse().unwrap();
    let y: f64 = feat.attributes.get("y").unwrap().parse().unwrap();
    assert!((x - expected[0]).abs() < 1.0 && (y - expected[1]).abs() < 1.0, "got ({x},{y}) expected {expected:?}");
    assert!(!feat.attributes.contains_key("z"), "absent Z must be omitted (NULL)");

    app.undo_map_action();
    let table = app.survey_tables.iter().find(|t| t.table == "control_points").expect("table");
    assert_eq!(table.layer.features.len(), 0);
}

#[test]
fn import_fails_closed_without_survey_on_nan_and_on_unknown_crs() {
    let pt = vec![CsvControlPoint { point_id: "P1".to_owned(), x: 219000.0, y: 360000.0, z: None }];
    let mut no_survey = StrataAppState::new_startup();
    assert!(import_control_points(&mut no_survey, &pt, false).is_err());
    assert!(!no_survey.left_layers.entries.iter().any(|e| e.layer_key == "control_points"));

    let dir = tempfile::tempdir().expect("temp");
    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(dir.path().join("survey.gpkg"));
    let nan_pt = vec![CsvControlPoint { point_id: "P1".to_owned(), x: f64::NAN, y: 360000.0, z: None }];
    assert!(import_control_points(&mut app, &nan_pt, false).is_err());
    assert!(!app.left_layers.entries.iter().any(|e| e.layer_key == "control_points"));

    // Unknown target CRS fails closed via PROJ.
    app.survey_tables.push(SurveyFileTable {
        table: "control_points".to_owned(),
        srs_id: 999_999,
        geometry_type: "POINT".to_owned(),
        columns: Vec::new(),
        layer: LayerEditBuffer::new(DomainLayerKey::ControlPoints),
        baseline: Vec::new(),
    });
    assert!(import_control_points(&mut app, &pt, false).is_err());
    assert_eq!(app.survey_tables[0].layer.features.len(), 0);
}
