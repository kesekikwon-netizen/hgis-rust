//! TDD tests for `D4-02` (preview sheet skip & restore) and `D4-05` (file output errors, 3-part error box, button text).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use strata_layout::sheet_composer::SheetPaperSize;

use super::print_device::Printer;
use super::print_plan::DevicePaper;
use super::print_state::PrintTabState;
use crate::app_state::StrataAppState;

fn fake_file_printer() -> Printer {
    Printer {
        name: "PDF File Printer".to_owned(),
        is_default: true,
        file_output: true,
        papers: vec![DevicePaper::default_with_margins(SheetPaperSize::A4)],
    }
}

#[test]
fn print_skip_toggles_sheets_disables_overview_protects_last_and_keeps_sheet_numbers() {
    let mut state = PrintTabState::default();
    state.install_catalog(vec![fake_file_printer()]);
    state.single_sheet = false;
    state.paper = SheetPaperSize::A4;
    state.marks = true;
    state.overview = true;
    state.output_path = "dummy.pdf".to_owned();

    // 400x300 on A4 -> 2x2 = 4 sheets.
    let full = state.plan_with_scale([400.0, 300.0], 1_000.0).expect("full plan");
    assert_eq!(full.pages.len(), 4);
    state.sync_grid_shape(full.rows, full.cols);
    assert_eq!(state.print_button_text([400.0, 300.0], 1_000.0), "인쇄 · 4장 + 안내 1장");

    // Skip index 1 (sheet 2 of 4) -> 3 pages remain, overview turns off automatically, original sheet numbers preserved.
    state.toggle_sheet(1, 4);
    let filtered = state.filtered_tiled_plan([400.0, 300.0], 1_000.0).expect("filtered");
    assert_eq!(filtered.pages.len(), 3);
    assert!(!filtered.overview, "overview must be off when any sheet is skipped");
    assert_eq!(
        filtered.pages.iter().map(|p| (p.sheet_number, p.total_sheets)).collect::<Vec<_>>(),
        vec![(1, 4), (3, 4), (4, 4)]
    );
    assert_eq!(state.print_button_text([400.0, 300.0], 1_000.0), "인쇄 · 3장");

    // Try skipping remaining 3 sheets: last 1 sheet must be protected.
    state.toggle_sheet(0, 4);
    state.toggle_sheet(2, 4);
    state.toggle_sheet(3, 4); // would leave 0 -> ignored!
    assert_eq!(state.skipped.len(), 3, "must protect at least 1 sheet");
    assert!(!state.skipped.contains(&3));

    // Grid resize clears skipped set.
    state.sync_grid_shape(2, 2);
    assert_eq!(state.skipped.len(), 3);
    state.sync_grid_shape(3, 3);
    assert!(state.skipped.is_empty(), "grid shape change must clear skipped");
}

#[test]
fn print_skip_file_output_errors_and_field_error_on_print_failure() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = StrataAppState::new_startup();
    app.printing.install_catalog(vec![fake_file_printer()]);
    app.printing.paper = SheetPaperSize::A4;
    app.printing.output_path.clear();

    // Empty path -> Korean error message (not "도면 PDF 저장").
    let err = app
        .printing
        .request_with_scale("도면", [210.0, 297.0], 1_000.0)
        .expect_err("empty path must fail");
    assert_eq!(err, "저장할 PDF 파일 경로를 지정하세요.");

    // Existing file -> Korean error message.
    let existing = dir.path().join("exists.pdf");
    std::fs::write(&existing, b"old").expect("seed");
    app.printing.output_path = existing.to_string_lossy().into_owned();
    let mut scene = crate::gui_tab_drawing::sheet_scene::SheetScene::new([210.0, 297.0], 1.65, 72.0);
    scene.pass(&mut app);
    let res = super::print_device::dispatch(
        app.printing
            .request_with_scale("도면", [210.0, 297.0], 1_000.0)
            .expect("request"),
        scene.raster(),
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    assert_eq!(
        res.expect_err("existing output must fail"),
        "같은 이름의 파일이 이미 있습니다. 다른 이름을 고르세요."
    );

    // 600 DPI label must match C++ wording.
    let rendered = crate::test_mods::ui_snapshot_support::render([360, 760], |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            super::dlg_drawing_print_options::render_print_options(&mut app, ui);
        });
    });
    assert!(
        rendered.texts().iter().any(|t| t.contains("600 DPI (가는 선이 많은 실측도)")),
        "600 DPI label mismatch: {:?}",
        rendered.texts()
    );

    // Async print dispatch failure must show 3-part FieldError box (KaPrintDialog.cpp:659).
    let mut app_fail = StrataAppState::new_startup();
    let printer = Printer {
        name: "FAIL-PRINTER".to_owned(),
        is_default: true,
        file_output: false,
        papers: vec![DevicePaper::default_with_margins(SheetPaperSize::A4)],
    };
    app_fail.printing.install_catalog(vec![printer]);
    app_fail.printing.paper = SheetPaperSize::A4;
    app_fail
        .start_device_print_using(Box::new(|_, _, _| Err("프린터 연결 끊김".to_owned())))
        .expect("start failing job");
    let ctx = eframe::egui::Context::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app_fail.printing.job.0.is_some() && std::time::Instant::now() < deadline {
        app_fail.advance_device_print(&ctx);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let err = app_fail.field_error.as_ref().expect("FieldError must be shown on print failure");
    assert_eq!(err.title, "인쇄");
    assert_eq!(err.what, "인쇄하지 못했습니다");
    assert!(err.why.contains("프린터 연결 끊김"));
}

#[test]
fn print_skip_goldfish_resolve_degenerate_paper_idempotent_skip_and_ini_paper_preserved() {
    use std::collections::BTreeSet;
    use super::print_plan::{apply_skipped, build_plan, PrintMode};
    use super::print_settings_ini::PrintIniSettings;

    // Degenerate paper (<= 2*5mm margins -> 0 printable) must be rejected in Single mode.
    let tiny = DevicePaper {
        name: "TINY".to_owned(),
        width_mm: 8.0,
        height_mm: 8.0,
        portrait: [0.0, 0.0, 8.0, 8.0],
        landscape: [0.0, 0.0, 8.0, 8.0],
    };
    assert!(build_plan([210.0, 297.0], &tiny, PrintMode::Single).is_err());

    // apply_skipped must be idempotent and return Err if every tile is skipped.
    let a4 = DevicePaper::default_with_margins(SheetPaperSize::A4);
    let mut plan = build_plan([400.0, 300.0], &a4, PrintMode::Tiled { overlap_mm: 10.0, marks: true, overview: true }).expect("plan");
    let mut skip1 = BTreeSet::from([1usize]);
    apply_skipped(&mut plan, &skip1).expect("first skip");
    apply_skipped(&mut plan, &skip1).expect("idempotent second skip");
    assert_eq!(plan.pages.iter().map(|p| p.sheet_number).collect::<Vec<_>>(), vec![1, 3, 4]);
    skip1.extend([0, 2, 3]);
    assert!(apply_skipped(&mut plan, &skip1).is_err(), "all skipped must error");

    // INI-restored A4 sheet must not be overridden to A3 by install_catalog.
    let mut state = PrintTabState::default();
    state.apply_ini_settings(&PrintIniSettings { sheet: 0, ..PrintIniSettings::default() });
    state.install_catalog(vec![Printer {
        name: "A3-PRINTER".to_owned(),
        is_default: true,
        file_output: false,
        papers: vec![
            DevicePaper::default_with_margins(SheetPaperSize::A4),
            DevicePaper::default_with_margins(SheetPaperSize::A3),
        ],
    }]);
    assert_eq!(state.paper, SheetPaperSize::A4);
}
