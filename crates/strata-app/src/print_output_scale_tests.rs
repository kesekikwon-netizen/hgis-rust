//! TDD tests for `D4-01` (`print_output_scale` and scaled `print_plan`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use strata_layout::sheet_composer::SheetPaperSize;

use super::super::print_plan::{build_plan_scaled, DevicePaper, PrintMode};
use super::*;

#[test]
fn print_output_scale_fit_scale_a4_to_a1_and_enlarged_scales() {
    // A4 (210x297) -> A1 (594x841): factor = min(594/210, 841/297) ~= 2.8285714 (tolerance 1e-4).
    let factor_a1 = fit_scale([210.0, 297.0], SheetPaperSize::A1);
    assert!((factor_a1 - (594.0_f64 / 210.0).min(841.0 / 297.0)).abs() < 1e-4);

    // 1:500 on A4 -> max_factor = A0/A4 = 4.0 -> enlarged denominators: [250, 200] (limit 3; 100 is 5x > 4x).
    let max_a0 = fit_scale([210.0, 297.0], SheetPaperSize::A0);
    let scales = enlarged_scales(500.0, max_a0, 3);
    assert_eq!(scales, vec![250.0, 200.0]);

    // 1:500 -> 1:250 gives factor 2.0.
    let f = output_factor(PrintOutputTarget::Scale(250.0), [210.0, 297.0], 500.0);
    assert!((f - 2.0).abs() < 1e-9);
}

#[test]
fn print_output_scale_plan_tiles_enlarged_a4_at_2x_and_warns_distortion() {
    let a4 = DevicePaper::default_with_margins(SheetPaperSize::A4);
    let factor = output_factor(PrintOutputTarget::Scale(250.0), [210.0, 297.0], 500.0);
    let plan = build_plan_scaled(
        [210.0, 297.0],
        &a4,
        PrintMode::Tiled { overlap_mm: 10.0, marks: true, overview: true },
        factor,
    )
    .expect("scaled tiled plan");
    assert!((plan.ratio - 2.0).abs() < 1e-9);
    assert!(plan.pages.len() >= 4, "2x enlarged A4 needs >=4 A4 sheets, got {}", plan.pages.len());

    let warn = print_warning(false, PrintOutputTarget::Scale(250.0), 500.0, &plan)
        .expect("enlarged tiled plan must warn scale distortion");
    assert!(warn.contains("1:500") && warn.contains("1:250"), "{warn}");

    let choices = output_choices([210.0, 297.0], 500.0);
    assert!(choices.iter().any(|(t, label)| *t == PrintOutputTarget::Drawing && label.contains("도면 크기 그대로")));
    assert!(choices.iter().any(|(t, label)| *t == PrintOutputTarget::Scale(250.0) && label.contains("1:250으로 키우기")));
    assert!(choices.iter().any(|(t, label)| *t == PrintOutputTarget::Paper(SheetPaperSize::A1) && label.contains("A1에 맞춤")));
}
