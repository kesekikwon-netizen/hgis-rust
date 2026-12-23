//! Exact C++ page counts/coordinates, target/cpp-ref/tests/test_tile_print.cpp:65-115.
use super::*;

fn a3() -> DevicePaper {
    DevicePaper { name: "A3".to_owned(), width_mm: 297.0, height_mm: 420.0, portrait: [5.0, 5.0, 287.0, 410.0], landscape: [5.0, 5.0, 410.0, 287.0] }
}

#[test]
fn a0_drawing_needs_nine_a3_sheets_with_real_overlap() {
    let plan = build_plan([841.0, 1189.0], &a3(), PrintMode::Tiled { overlap_mm: 10.0, marks: true, overview: true }).expect("valid recorded paper");
    assert!(!plan.landscape);
    assert_eq!((plan.rows, plan.cols, plan.pages.len()), (3, 3, 9));
    assert_eq!(plan.pages[0].source_mm, [0.0, 0.0, 287.0, 404.0]);
    assert_eq!(plan.pages[1].source_mm[0], 277.0);
    assert_eq!(plan.pages[3].source_mm[1], 394.0);
    let last = &plan.pages[8];
    assert!(last.source_mm[0] + last.source_mm[2] >= 841.0);
    assert!(last.source_mm[1] + last.source_mm[3] >= 1189.0);
}

#[test]
fn small_drawing_is_one_real_page_and_ties_choose_portrait() {
    let plan = build_plan([210.0, 297.0], &a3(), PrintMode::Tiled { overlap_mm: 10.0, marks: true, overview: false }).expect("valid recorded paper");
    assert_eq!(plan.pages.len(), 1);
    assert!(!plan.landscape);
}

#[test]
fn single_sheet_keeps_actual_size_when_paper_fits_and_reports_shrink_otherwise() {
    let same = build_plan([297.0, 420.0], &a3(), PrintMode::Single).expect("same paper");
    assert_eq!(same.ratio, 1.0);
    assert_eq!(same.pages[0].target_mm, [0.0, 0.0, 297.0, 420.0]);
    let fit = build_plan([594.0, 840.0], &a3(), PrintMode::Single).expect("fits with reduction");
    // Exact rational ratios of recorded physical mm, tolerance only for f64 arithmetic.
    assert!((fit.ratio - (287.0_f64 / 594.0).min(410.0 / 840.0)).abs() < 1e-12);
    assert_eq!(fit.pages.len(), 1);
    assert!(!fit.overview && !fit.marks);
}

#[test]
fn overlap_wider_than_content_and_invalid_dimensions_are_rejected() {
    assert!(build_plan([841.0, 1189.0], &a3(), PrintMode::Tiled { overlap_mm: 500.0, marks: true, overview: true }).is_err());
    assert!(build_plan([f64::NAN, 100.0], &a3(), PrintMode::Single).is_err());
}

#[test]
fn unknown_printer_uses_five_mm_default_margins_while_device_request_still_requires_printer() {
    // target/cpp-ref/src/app/KaPrintDialog.cpp:36,363-378,449-460
    use super::super::print_state::PrintTabState;
    use strata_layout::sheet_composer::SheetPaperSize;
    let state = PrintTabState {
        single_sheet: false,
        paper: SheetPaperSize::A3,
        ..PrintTabState::default()
    };
    let plan = state.plan([841.0, 1189.0]).expect("plan must work without an installed printer using 5mm default margins");
    assert_eq!(plan.printable_mm, [5.0, 5.0, 287.0, 410.0]);
    assert_eq!((plan.rows, plan.cols, plan.pages.len()), (3, 3, 9));
    // Physical device print request must still fail when no printer is installed.
    assert!(state.request("도면", [841.0, 1189.0]).is_err());
}

#[test]
fn recorded_printer_margins_keep_five_mm_floor_and_preserve_larger_hardware_minimums() {
    // target/cpp-ref/src/app/KaPrintDialog.cpp:364,374-376: max(5.0, minimumMargin) per side.
    let zero_margin_a4 = DevicePaper {
        name: "A4-PDF".to_owned(),
        width_mm: 210.0,
        height_mm: 297.0,
        portrait: [0.0, 0.0, 210.0, 297.0],
        landscape: [0.0, 0.0, 297.0, 210.0],
    };
    // 190×270 fits on 1 portrait sheet -> bestPlan picks portrait with 5 mm floor on all 4 sides.
    let clamped_portrait = build_plan([190.0, 270.0], &zero_margin_a4, PrintMode::Tiled { overlap_mm: 10.0, marks: true, overview: false }).expect("clamped 5mm portrait");
    assert!(!clamped_portrait.landscape);
    assert_eq!(clamped_portrait.printable_mm, [5.0, 5.0, 200.0, 287.0]);
    // 210×297 needs 2 landscape sheets vs 4 portrait sheets -> bestPlan picks landscape with 5 mm floor.
    let clamped_landscape = build_plan([210.0, 297.0], &zero_margin_a4, PrintMode::Tiled { overlap_mm: 10.0, marks: true, overview: false }).expect("clamped 5mm landscape");
    assert!(clamped_landscape.landscape);
    assert_eq!(clamped_landscape.printable_mm, [5.0, 5.0, 287.0, 200.0]);

    let wide_margin_a4 = DevicePaper {
        name: "A4-WIDE".to_owned(),
        width_mm: 210.0,
        height_mm: 297.0,
        portrait: [8.0, 12.0, 192.0, 271.0],
        landscape: [12.0, 8.0, 271.0, 192.0],
    };
    let wide = build_plan([180.0, 260.0], &wide_margin_a4, PrintMode::Tiled { overlap_mm: 10.0, marks: false, overview: false }).expect("hardware minimum preserved");
    assert!(!wide.landscape);
    assert_eq!(wide.printable_mm, [8.0, 12.0, 192.0, 271.0]);
    assert_eq!(wide.pages[0].target_mm, [8.0, 12.0, 192.0, 271.0]);
}

#[test]
fn single_sheet_reduced_centers_inside_asymmetric_printable_area() {
    // target/cpp-ref/src/core/TilePrint.cpp:474-476
    let asym_a4 = DevicePaper {
        name: "A4-ASYM".to_owned(),
        width_mm: 210.0,
        height_mm: 297.0,
        portrait: [10.0, 20.0, 190.0, 260.0],
        landscape: [20.0, 10.0, 260.0, 190.0],
    };
    let plan = build_plan([297.0, 420.0], &asym_a4, PrintMode::Single).expect("reduced fit");
    let t = plan.pages[0].target_mm;
    let p = plan.printable_mm;
    assert!(t[0] >= p[0] - 1e-9 && t[1] >= p[1] - 1e-9, "target {t:?} outside printable top-left {p:?}");
    assert!(t[0] + t[2] <= p[0] + p[2] + 1e-9 && t[1] + t[3] <= p[1] + p[3] + 1e-9, "target {t:?} outside printable bottom-right {p:?}");
}

#[test]
fn single_sheet_actual_size_reports_edge_clip_when_drawing_enters_printer_margins() {
    // target/cpp-ref/tests/test_tile_print.cpp:217-234 and KaPrintDialog.cpp:498-503
    use strata_layout::sheet_composer::SheetPaperSize;
    let a4 = DevicePaper::default_with_margins(SheetPaperSize::A4);
    let same = build_plan([210.0, 297.0], &a4, PrintMode::Single).expect("A4 on A4");
    assert_eq!(same.ratio, 1.0);
    assert!(same.edge_may_clip, "A4 drawing on A4 paper crosses 5 mm unprintable margins");
    assert_eq!(
        same.edge_clip_warning().as_deref(),
        Some("종이 가장자리 5 mm 안쪽은 프린터가 찍지 못해 비어 나올 수 있습니다. 도면 테두리가 그보다 안쪽이면 괜찮습니다.")
    );

    // A4 drawing printed onto A3 single-sheet auto-fits the A3 printable area rather than floating at 100%.
    let enlarged = build_plan([210.0, 297.0], &a3(), PrintMode::Single).expect("A4 auto-fit on A3");
    let expected_ratio = (287.0_f64 / 210.0).min(410.0 / 297.0);
    assert!((enlarged.ratio - expected_ratio).abs() < 1e-12, "got {}", enlarged.ratio);
    assert!(enlarged.ratio > 1.3, "A4 on A3 should scale up to fill A3 printable area");
    assert!(!enlarged.edge_may_clip, "auto-fit stays strictly inside printable area");
    assert_eq!(enlarged.edge_clip_warning(), None);

    let reduced = build_plan([297.0, 420.0], &a4, PrintMode::Single).expect("A3 on A4");
    assert!(reduced.ratio < 1.0);
    assert!(!reduced.edge_may_clip, "reduced fit stays inside printable area");
    assert_eq!(reduced.edge_clip_warning(), None);

    let wide_a4 = DevicePaper {
        name: "A4-WIDE".to_owned(),
        width_mm: 210.0,
        height_mm: 297.0,
        portrait: [8.5, 5.0, 196.5, 287.0],
        landscape: [5.0, 8.5, 287.0, 196.5],
    };
    let clipped_wide = build_plan([210.0, 297.0], &wide_a4, PrintMode::Single).expect("wide margin A4");
    assert!(clipped_wide.edge_may_clip);
    assert_eq!(
        clipped_wide.edge_clip_warning().as_deref(),
        Some("종이 가장자리 8.5 mm 안쪽은 프린터가 찍지 못해 비어 나올 수 있습니다. 도면 테두리가 그보다 안쪽이면 괜찮습니다.")
    );
}

#[test]
fn clicking_a3_in_single_sheet_print_auto_refits_drawing_sheet_and_clears_offsets() {
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};
    use strata_layout::sheet_composer::SheetPaperSize;
    use crate::app_state::StrataAppState;
    use crate::tab_drawing::SheetItem;

    let mut app = StrataAppState::new_startup();
    assert_eq!((app.drawing.sheet.width_mm, app.drawing.sheet.height_mm), (210.0, 297.0));
    app.drawing.item_offsets_mm.insert(SheetItem::Legend, [12.0, -8.0]);
    app.printing.single_sheet = true;
    app.printing.paper = SheetPaperSize::A4;

    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(340.0, 700.0));
    let step = |app: &mut StrataAppState, events: Vec<Event>| {
        let mut plan_out = None;
        let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), events, ..Default::default() }, |ctx| {
            ctx.root_ui(|root_ui| {
                egui::CentralPanel::default().show(root_ui, |ui| {
                    plan_out = super::super::dlg_drawing_print_options::render_print_options_with_plan(app, ui, None);
                });
            });
        });
        out.textures_delta.clear();
        (out, plan_out)
    };

    let (out0, _) = step(&mut app, vec![]);
    let a3_pos = out0.shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == "A3" => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    }).expect("A3 paper button");

    let _ = step(&mut app, vec![
        Event::PointerMoved(a3_pos),
        Event::PointerButton { pos: a3_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    let (_, plan_after) = step(&mut app, vec![
        Event::PointerButton { pos: a3_pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
    ]);

    assert_eq!(app.printing.paper, SheetPaperSize::A3);
    assert_eq!((app.drawing.sheet.width_mm, app.drawing.sheet.height_mm), (297.0, 420.0));
    assert!(app.drawing.item_offsets_mm.is_empty(), "paper change must clear manual legend offset");
    assert!(app.drawing.sheet.all_decorations_inside_sheet());
    let p = plan_after.expect("recomputed print plan on same frame");
    assert!((p.ratio - 1.0).abs() < 1e-6, "refitted A3 sheet on A3 paper must print at 100%, got {}", p.ratio);
}
