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

fn configure_all_active_drawing_fields(app: &mut StrataAppState) {
    app.drawing
        .set_paper_and_orientation(SheetPaperSize::A3, SheetOrientation::Landscape);
    app.drawing.sheet.scale_denominator = 1_000;
    app.drawing.title_ko = "조사A 전용 도면".to_owned();
    app.drawing.sheet_center = Some([215_000.0, 445_000.0]);
    app.drawing
        .item_offsets_mm
        .insert(SheetItem::Legend, [-10.0, 6.0]);
    app.drawing.legend_size_mm = Some([52.0, 40.0]);
    app.drawing.removed_items.insert(SheetItem::CrsLabel);
    app.drawing
        .coord_callouts
        .push(CoordCallout { ground: [215_010.0, 445_020.0] });
    app.drawing.selected_item = Some(SheetItem::Legend);
    app.drawing.scale_entry = Some((2_500, 1_000));
    app.drawing.map_adjust_active = true;
    app.drawing.coord_callout_mode = true;
    app.drawing.mark_user_composed();
}

fn assert_drawing_is_clean_default(app: &StrataAppState) {
    let d = &app.drawing;
    let def = crate::tab_drawing::DrawingTabState::default();
    assert_eq!(d.sheet, def.sheet);
    assert_eq!(d.title_ko, def.title_ko);
    assert_eq!(d.sheet_center, None);
    assert!(d.item_offsets_mm.is_empty());
    assert_eq!(d.legend_size_mm, None);
    assert!(d.removed_items.is_empty());
    assert!(d.coord_callouts.is_empty());
    assert_eq!(d.selected_item, None);
    assert_eq!(d.scale_entry, None);
    assert!(!d.map_adjust_active);
    assert!(!d.coord_callout_mode);
    assert!(!d.user_composed);
    assert!(d.stored_sheets.is_empty());
}

#[test]
fn sheet_sidecar_single_app_switch_new_and_corrupt_never_leak_previous_active_fields() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg_a = dir.path().join("survey_a.gpkg");
    let gpkg_b = dir.path().join("survey_b.gpkg");
    let gpkg_c = dir.path().join("survey_c.gpkg");
    let gpkg_new = dir.path().join("survey_new.gpkg");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg");
    for dst in [&gpkg_a, &gpkg_b, &gpkg_c] {
        std::fs::copy(&src, dst).expect("copy demo");
    }
    strata_storage::gpkg::GpkgRepository::create_new_survey(
        &gpkg_new,
        strata_types::crs::WorkCrs::Epsg5187,
    )
    .expect("create new survey");
    std::fs::write(sheet_sidecar_path(&gpkg_c), b"{corrupt json!!!").expect("seed corrupt C");

    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg_a));
    configure_all_active_drawing_fields(&mut app);
    assert!(app.write_survey_to(&gpkg_a));
    assert!(sheet_sidecar_path(&gpkg_a).exists());

    // 1) Switch to Survey B (no sidecar): must reset all active fields and not write A's sidecar on save.
    assert!(app.open_survey_gpkg(&gpkg_b));
    assert_drawing_is_clean_default(&app);
    assert!(app.write_survey_to(&gpkg_b));
    assert!(
        !sheet_sidecar_path(&gpkg_b).exists(),
        "Survey A drawing state leaked into Survey B sidecar"
    );

    // 2) Reopen A, then create a new survey: must reset all active fields and not leak on save.
    assert!(app.open_survey_gpkg(&gpkg_a));
    assert_eq!(app.drawing.title_ko, "조사A 전용 도면");
    app.start_new_survey_project_with_path(
        "survey_new",
        &gpkg_new,
        strata_types::crs::WorkCrs::Epsg5187,
    );
    assert_drawing_is_clean_default(&app);
    assert!(app.write_survey_to(&gpkg_new));
    assert!(
        !sheet_sidecar_path(&gpkg_new).exists(),
        "Survey A drawing state leaked into newly created survey"
    );

    // 3) Reopen A, then open Survey C (corrupt sidecar): must fall back to clean default with no leak.
    assert!(app.open_survey_gpkg(&gpkg_a));
    assert_eq!(app.drawing.title_ko, "조사A 전용 도면");
    assert!(app.open_survey_gpkg(&gpkg_c));
    assert_drawing_is_clean_default(&app);
}

#[test]
fn sheet_sidecar_preserves_corrupt_and_future_version_files_until_explicit_edit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg_corrupt = dir.path().join("corrupt.gpkg");
    let gpkg_future = dir.path().join("future.gpkg");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg");
    std::fs::copy(&src, &gpkg_corrupt).expect("copy corrupt");
    std::fs::copy(&src, &gpkg_future).expect("copy future");

    let corrupt_sidecar = sheet_sidecar_path(&gpkg_corrupt);
    let corrupt_bytes = b"{corrupt json!!!";
    std::fs::write(&corrupt_sidecar, corrupt_bytes).expect("seed corrupt");

    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg_corrupt));
    assert!(app.write_survey_to(&gpkg_corrupt));
    assert_eq!(
        std::fs::read(&corrupt_sidecar).expect("corrupt sidecar must survive save"),
        corrupt_bytes
    );

    // Explicit drawing edit then save replaces with fresh v1 sidecar.
    app.drawing.title_ko = "새로 편집한 도면".to_owned();
    assert!(app.write_survey_to(&gpkg_corrupt));
    let rewritten = std::fs::read_to_string(&corrupt_sidecar).expect("rewritten v1");
    assert!(rewritten.contains("\"version\": 1") && rewritten.contains("새로 편집한 도면"));

    let future_sidecar = sheet_sidecar_path(&gpkg_future);
    let future_bytes = b"{\"version\":2,\"active\":{\"future_field\":true},\"stored_sheets\":[]}";
    std::fs::write(&future_sidecar, future_bytes).expect("seed v2");

    assert!(app.open_survey_gpkg(&gpkg_future));
    assert!(app.write_survey_to(&gpkg_future));
    assert_eq!(
        std::fs::read(&future_sidecar).expect("future v2 sidecar must survive save"),
        future_bytes
    );
}
