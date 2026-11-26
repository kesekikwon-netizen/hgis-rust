//! TDD tests for `WU-D4-07a` (`PL-15`) `<survey>.strata-sheets.json` v1 sidecar persistence.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use strata_layout::sheet_composer::{SheetOrientation, SheetPaperSize};

use super::sheet_sidecar_path;
use crate::app_state::StrataAppState;
use crate::tab_drawing::{CoordCallout, SheetItem};

fn copy_demo(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("demo.gpkg");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"),
        &path,
    )
    .expect("copy demo");
    path
}

#[test]
fn sheet_sidecar_roundtrips_active_and_stored_sheets_on_save_and_reopen() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = copy_demo(dir.path());
    let sidecar = sheet_sidecar_path(&gpkg);

    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg));

    // Configure active sheet and store one sheet, then modify active sheet further.
    app.drawing
        .set_paper_and_orientation(SheetPaperSize::A3, SheetOrientation::Landscape);
    app.drawing.sheet.scale_denominator = 1_000;
    app.drawing.title_ko = "보관용 조사구역도".to_owned();
    app.drawing.sheet_center = Some([215_000.0, 445_000.0]);
    app.drawing
        .item_offsets_mm
        .insert(SheetItem::Legend, [-12.5, 8.0]);
    app.drawing.legend_size_mm = Some([55.0, 42.0]);
    app.drawing.removed_items.insert(SheetItem::CrsLabel);
    app.drawing
        .coord_callouts
        .push(CoordCallout { ground: [215_010.0, 445_020.0] });
    app.store_sheet("1호 도면");

    app.drawing.title_ko = "현재 작업 도면".to_owned();
    app.drawing.sheet.scale_denominator = 2_500;
    app.drawing.sheet_center = Some([216_000.0, 446_000.0]);
    app.drawing
        .item_offsets_mm
        .insert(SheetItem::NorthArrow, [4.0, -3.5]);
    app.drawing
        .coord_callouts
        .push(CoordCallout { ground: [216_050.0, 446_060.0] });

    assert!(app.write_survey_to(&gpkg));
    assert!(sidecar.exists(), "sidecar must be written on save");

    let mut reopened = StrataAppState::new_startup();
    assert!(reopened.open_survey_gpkg(&gpkg));
    let d = &reopened.drawing;
    assert_eq!(d.title_ko, "현재 작업 도면");
    assert_eq!(d.sheet.paper_size, SheetPaperSize::A3);
    assert_eq!(d.sheet.orientation, SheetOrientation::Landscape);
    assert_eq!(d.sheet.scale_denominator, 2_500);
    assert_eq!(d.sheet_center, Some([216_000.0, 446_000.0]));
    assert_eq!(d.item_offsets_mm.get(&SheetItem::Legend), Some(&[-12.5, 8.0]));
    assert_eq!(
        d.item_offsets_mm.get(&SheetItem::NorthArrow),
        Some(&[4.0, -3.5])
    );
    assert_eq!(d.legend_size_mm, Some([55.0, 42.0]));
    assert!(d.removed_items.contains(&SheetItem::CrsLabel));
    assert_eq!(d.coord_callouts.len(), 2);
    assert_eq!(d.coord_callouts[1].ground, [216_050.0, 446_060.0]);

    assert_eq!(d.stored_sheets.len(), 1);
    let kept = &d.stored_sheets[0];
    assert_eq!(kept.title, "1호 도면");
    assert_eq!(kept.drawing_title, "보관용 조사구역도");
    assert_eq!(kept.sheet.scale_denominator, 1_000);
    assert_eq!(kept.legend_size_mm, Some([55.0, 42.0]));
    assert_eq!(kept.coord_callouts.len(), 1);
}

#[test]
fn sheet_sidecar_is_removed_when_survey_has_default_empty_drawing_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = copy_demo(dir.path());
    let sidecar = sheet_sidecar_path(&gpkg);
    std::fs::write(&sidecar, b"{\"version\":1}").expect("seed stale sidecar");

    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg));
    assert!(app.write_survey_to(&gpkg));
    assert!(
        !sidecar.exists(),
        "stale sidecar must be removed when drawing state is default/empty"
    );
}

#[test]
fn sheet_sidecar_handles_unknown_version_and_corrupt_json_without_panic() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = copy_demo(dir.path());
    let sidecar = sheet_sidecar_path(&gpkg);

    std::fs::write(&sidecar, b"{not valid json!!!").expect("write corrupt");
    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg));
    assert_eq!(app.drawing.title_ko, "조사도면");
    assert!(app.status_left_message().contains("손상"), "status={}", app.status_left_message());

    std::fs::write(&sidecar, b"{\"version\":99,\"active\":null,\"stored_sheets\":[]}")
        .expect("write future version");
    let mut app2 = StrataAppState::new_startup();
    assert!(app2.open_survey_gpkg(&gpkg));
    assert_eq!(app2.drawing.title_ko, "조사도면");
    assert!(
        app2.status_left_message().contains("버전"),
        "status={}",
        app2.status_left_message()
    );
}
