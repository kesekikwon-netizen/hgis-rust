//! WU-12b (W-50) — 「나눈 장을 PDF로 저장…」 button state and end-to-end multi-page vector PDF
//! write/cancel flow (`target/cpp-ref/src/app/KaPrintDialog.cpp:193-215, 592-620`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Pos2, RawInput, Rect};
use strata_layout::sheet_composer::{SheetOrientation, SheetPaperSize};
use strata_layout::sheet_pdf_vector::extracted_text;

use crate::app_state::StrataAppState;
use crate::gui_tab_drawing::gui_tab_drawing_print::CANCELLED;

type Paint = fn(&mut StrataAppState, &mut egui::Ui);

fn frame(app: &mut StrataAppState, ctx: &egui::Context, paint: Paint, events: Vec<Event>) -> Vec<(String, bool, Option<Rect>)> {
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 1400.0))), events, ..RawInput::default() };
    let mut out = ctx.run_pass(raw, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| paint(app, ui)));
    }); out.textures_delta.clear();
    out.platform_output.accesskit_update.map_or_else(Vec::new, |update| {
        update
            .nodes
            .iter()
            .filter_map(|(_, n)| {
                let bounds = n.bounds().map(|b| Rect::from_min_max(Pos2::new(b.x0 as f32, b.y0 as f32), Pos2::new(b.x1 as f32, b.y1 as f32)));
                n.label().map(|l| (l.to_owned(), n.is_disabled(), bounds))
            })
            .collect()
    })
}

fn until_made(app: &mut StrataAppState) {
    let screen = egui::Context::default();
    let end = Instant::now() + Duration::from_secs(120);
    while app.drawing.pdf.0.is_some() && Instant::now() < end {
        app.advance_sheet_pdf(&screen);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.drawing.pdf.0.is_none(), "tiled PDF was not finished within two minutes");
}

/// 「PDF 내보내기」 can be pressed (its press asks where to save; the PDF itself: gui_tab_drawing_print_tests.rs).
#[test]
fn drawing_pdf_export_is_on() {
    let mut app = StrataAppState::new_startup();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut nodes = Vec::new();
    for _ in 0..3 {
        nodes = frame(&mut app, &ctx, |app, ui| app.paint_drawing_right_panel(ui), vec![]);
    }
    let (_, disabled, _) = nodes.iter().find(|(l, _, _)| l == "PDF 내보내기").cloned().unwrap_or_else(|| panic!("missing: {nodes:?}"));
    assert!(!disabled, "PDF 내보내기 can be pressed");
}

#[test]
fn print_save_tiles_pdf_is_enabled_in_tiled_mode_without_printer_and_disabled_on_bad_plan() {
    let mut app = StrataAppState::new_startup();
    app.printing.single_sheet = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut nodes = Vec::new();
    for _ in 0..3 {
        nodes = frame(&mut app, &ctx, super::render_print_actions, vec![]);
    }
    let (_, disabled, _) = nodes
        .iter()
        .find(|(l, _, _)| l == "나눈 장을 PDF로 저장…")
        .cloned()
        .unwrap_or_else(|| panic!("missing tiled PDF button: {nodes:?}"));
    assert!(!disabled, "나눈 장을 PDF로 저장… must be enabled in tiled mode even without an installed printer");

    app.printing.overlap_mm = 500.0;
    for _ in 0..2 {
        nodes = frame(&mut app, &ctx, super::render_print_actions, vec![]);
    }
    let (_, disabled_bad, _) = nodes.iter().find(|(l, _, _)| l == "나눈 장을 PDF로 저장…").cloned().unwrap();
    assert!(disabled_bad, "나눈 장을 PDF로 저장… must disable when the tile plan is invalid");
}

#[test]
fn start_tiled_sheet_pdf_writes_multi_page_vector_pdf_and_shows_cpp_guidance() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("유구배치도-나눠찍기.pdf");
    let mut app = StrataAppState::new_startup();
    app.drawing.title_ko = "유구배치도".to_owned();
    app.drawing.set_paper_and_orientation(SheetPaperSize::A0, SheetOrientation::Portrait);
    app.drawing.sheet.scale_denominator = 5_000;
    app.printing.single_sheet = false;
    app.printing.paper = SheetPaperSize::A3;
    app.printing.overlap_mm = 10.0;
    app.printing.marks = true;
    app.printing.overview = true;

    app.start_tiled_sheet_pdf(target.clone()).expect("tiled PDF starts without an installed printer");
    until_made(&mut app);

    let pdf = std::fs::read(&target).expect("tiled PDF written");
    assert!(pdf.starts_with(b"%PDF-1.4"));
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("/Count 10"), "A0 on A3 with overview = 1 + 9 = 10 pages");
    let text = extracted_text(&pdf);
    assert!(text.contains("유구배치도 — 붙이는 순서"), "{text}");
    assert!(text.contains("1번 장 (1행 1열) / 전체 9장"), "{text}");
    assert!(text.contains("5 cm 확인선"), "{text}");
    let notice = app.printing.saved_tiles_notice.as_deref().expect("C++ completion notice");
    assert!(notice.contains("10쪽을 저장했습니다."), "{notice}");
    assert!(notice.contains("실제 크기(100%)"), "{notice}");
    assert!(notice.contains("5 cm 확인선"), "{notice}");
    assert!(!dir.path().join("유구배치도-나눠찍기.pdf.part").exists());
}

#[test]
fn cancel_tiled_sheet_pdf_leaves_no_file_and_preserves_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = dir.path().join("취소-나눠찍기.pdf");
    let existing = dir.path().join("기존-나눠찍기.pdf");
    std::fs::write(&existing, b"original").unwrap();

    let mut app = StrataAppState::new_startup();
    app.drawing.set_paper_and_orientation(SheetPaperSize::A0, SheetOrientation::Portrait);
    app.printing.single_sheet = false;
    app.printing.paper = SheetPaperSize::A3;

    app.start_tiled_sheet_pdf(fresh.clone()).unwrap();
    app.drawing.pdf.0.as_ref().unwrap().cancel.store(true, Ordering::Release);
    until_made(&mut app);
    assert!(!fresh.exists(), "cancelled tiled PDF must leave no file");
    assert!(!dir.path().join("취소-나눠찍기.pdf.part").exists());
    assert_eq!(app.status_left_message(), CANCELLED);
    assert!(app.field_error.is_none(), "cancel must not open an error box (KaPrintDialog.cpp:610)");

    app.start_tiled_sheet_pdf(existing.clone()).unwrap();
    app.drawing.pdf.0.as_ref().unwrap().cancel.store(true, Ordering::Release);
    until_made(&mut app);
    assert_eq!(std::fs::read(&existing).unwrap(), b"original", "existing file must stay untouched");
}

#[test]
fn print_options_displays_edge_clip_warning_for_same_size_single_sheet() {
    // target/cpp-ref/src/app/KaPrintDialog.cpp:498-503
    let mut app = StrataAppState::new_startup();
    app.drawing.set_paper_and_orientation(SheetPaperSize::A4, SheetOrientation::Portrait);
    app.printing.single_sheet = true;
    app.printing.paper = SheetPaperSize::A4;
    let ctx = egui::Context::default();
    let rendered = crate::test_mods::ui_snapshot_support::render([360, 720], |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| super::super::dlg_drawing_print_options::render_print_options(&mut app, ui)));
    });
    let texts = rendered.texts();
    assert!(
        texts.iter().any(|t| t.contains("종이 가장자리 5 mm 안쪽은 프린터가 찍지 못해 비어 나올 수 있습니다.")),
        "expected C++ edge-clip warning on A4-on-A4 actual size: {texts:?}"
    );
    let _ = ctx;
    app.printing.paper = SheetPaperSize::A3;
    let rendered_a3 = crate::test_mods::ui_snapshot_support::render([360, 720], |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| super::super::dlg_drawing_print_options::render_print_options(&mut app, ui)));
    });
    assert!(
        !rendered_a3.texts().iter().any(|t| t.contains("종이 가장자리")),
        "A4 centered on A3 must not show edge-clip warning"
    );
}
