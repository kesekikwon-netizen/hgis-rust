//! Tests for CSV control point preview, X/Y swap suggestion, and undoable import
//! (`MainWindow.cpp:2538-2578`, `KaControlCsvBox.h`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use strata_types::crs::WorkCrs;

#[test]
fn preview_detects_swapped_korea_tm_coordinates_and_keeps_normal_order() {
    // EPSG:5187 normal Gyeongju area: E ~219_000, N ~360_000.
    let normal_csv = "ID,X,Y,Z\nCP1,219000,360000,45.2\nCP2,219100,360050,46.0\n";
    let p1 = preview_control_csv(normal_csv.as_bytes(), WorkCrs::Epsg5187);
    assert!(p1.ok, "err: {:?}", p1.error);
    assert_eq!(p1.points.len(), 2);
    assert!(!p1.swap_suggested);

    // Swapped TM: N (550_000) in X column (east of 132°E in EPSG:5187), E (200_000) in Y column.
    let swapped_csv = "ID,X,Y,Z\nCP1,550000,200000,45.2\nCP2,550100,200050,46.0\n";
    let p2 = preview_control_csv(swapped_csv.as_bytes(), WorkCrs::Epsg5187);
    assert!(p2.ok, "err: {:?}", p2.error);
    assert_eq!(p2.points.len(), 2);
    assert!(p2.swap_suggested, "expected swap suggestion for N,E order: {}", p2.summary);

    // Swapped WGS84 (lat, lon) in Gyeongju.
    let swapped_ll = "ID,X,Y,Z\nG1,35.8347,129.2190,42.0\n";
    let p3 = preview_control_csv(swapped_ll.as_bytes(), WorkCrs::Epsg5187);
    assert!(p3.ok);
    assert!(p3.swap_suggested, "expected swap suggestion for lat,lon order: {}", p3.summary);
}

#[test]
fn import_writes_control_points_with_single_undo_step() {
    let mut app = StrataAppState::new_startup();
    let csv = "ID,X,Y,Z\nCP1,219000,360000,45.2\nCP2,219100,360050,46.0\n";
    let preview = preview_control_csv(csv.as_bytes(), WorkCrs::Epsg5187);
    assert!(preview.ok);
    let (added, total) = import_control_points(&mut app, &preview.points, false);
    assert_eq!((added, total), (2, 2));
    assert!(app.is_dirty);
    assert!(app.left_layers.entries.iter().any(|e| e.layer_key == "control_points"));
    let table = app.survey_tables.iter().find(|t| t.table == "control_points").expect("table");
    assert_eq!(table.layer.features.len(), 2);
    assert_eq!(table.layer.features[0].wkt_geom, "POINT (219000 360000)");
    assert_eq!(table.layer.features[0].attributes.get("origin").map(String::as_str), Some("CSV"));

    app.undo_map_action();
    let table = app.survey_tables.iter().find(|t| t.table == "control_points").expect("table");
    assert_eq!(table.layer.features.len(), 0, "single undo step must revert imported CSV points");
}
