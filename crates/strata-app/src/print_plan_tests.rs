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
