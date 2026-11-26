//! Enlarged scale and A0-A3 fit targets for tiled printing
//! (`target/cpp-ref/src/app/KaPrintDialog.cpp:40-49,255-309,381-397,493-519`,
//! `target/cpp-ref/src/core/TilePrint.cpp:258-263,337-372`, `StandardScales.cpp:33-52`).

use strata_layout::sheet_composer::SheetPaperSize;
use strata_layout::sheet_pdf_tiled::format_scale_label;

use super::print_plan::PrintPlan;

/// `StandardScales::denominators(StandardScales::PrintEnlarge)` (`StandardScales.cpp:33-52`).
const PRINT_ENLARGE_DENOMS: [f64; 13] = [
    100.0, 200.0, 250.0, 500.0, 600.0, 1_000.0, 1_200.0, 2_000.0, 2_500.0, 5_000.0, 10_000.0,
    25_000.0, 50_000.0,
];

/// Output target selected in 「붙였을 때 크기」 (`KaPrintDialog.cpp:40-49,255-285`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) enum PrintOutputTarget {
    #[default]
    Drawing,
    Scale(f64),
    Paper(SheetPaperSize),
}

/// Scale factor fitting `drawing_mm` onto `target` paper while matching drawing orientation (`TilePrint.cpp:258-263`).
#[must_use]
pub(crate) fn fit_scale(drawing_mm: [f64; 2], target: SheetPaperSize) -> f64 {
    if drawing_mm.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return 1.0;
    }
    let (pw, ph) = target.portrait_dimensions_mm();
    let (tw, th) = if drawing_mm[0] > drawing_mm[1] { (ph, pw) } else { (pw, ph) };
    (tw / drawing_mm[0]).min(th / drawing_mm[1])
}

/// Standard enlarged denominators smaller than `drawing_denominator` up to `max_factor` (`TilePrint.cpp:337-350`).
#[must_use]
pub(crate) fn enlarged_scales(drawing_denominator: f64, max_factor: f64, limit: usize) -> Vec<f64> {
    let mut out = Vec::new();
    if !drawing_denominator.is_finite()
        || drawing_denominator <= 0.0
        || !max_factor.is_finite()
        || max_factor <= 1.0
        || limit == 0
    {
        return out;
    }
    for &d in PRINT_ENLARGE_DENOMS.iter().rev() {
        if d >= drawing_denominator * (1.0 - 1e-6) {
            continue;
        }
        if drawing_denominator / d > max_factor * (1.0 + 1e-9) {
            break;
        }
        out.push(d);
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Computes the scale multiplier (`output_mm = drawing_mm * factor`) for `target`.
#[must_use]
pub(crate) fn output_factor(target: PrintOutputTarget, drawing_mm: [f64; 2], drawing_scale: f64) -> f64 {
    match target {
        PrintOutputTarget::Drawing => 1.0,
        PrintOutputTarget::Scale(denom) => {
            if drawing_scale.is_finite() && drawing_scale > 0.0 && denom.is_finite() && denom > 0.0 {
                drawing_scale / denom
            } else {
                1.0
            }
        }
        PrintOutputTarget::Paper(paper) => fit_scale(drawing_mm, paper),
    }
}

/// ISO paper name within 3% tolerance regardless of orientation (`TilePrint.cpp:360-372`).
#[must_use]
pub(crate) fn iso_name(mm: [f64; 2]) -> Option<&'static str> {
    if mm.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return None;
    }
    let short = mm[0].min(mm[1]);
    let long = mm[0].max(mm[1]);
    for paper in [
        SheetPaperSize::A0,
        SheetPaperSize::A1,
        SheetPaperSize::A2,
        SheetPaperSize::A3,
        SheetPaperSize::A4,
    ] {
        let (pw, ph) = paper.portrait_dimensions_mm();
        if (short - pw).abs() <= pw * 0.03 && (long - ph).abs() <= ph * 0.03 {
            return Some(paper.label_ko());
        }
    }
    None
}

#[must_use]
pub(crate) fn decimal_1(value: f64) -> String {
    let raw = format!("{value:.1}");
    raw.strip_suffix(".0").unwrap_or(&raw).to_owned()
}

#[must_use]
pub(crate) fn percent_int(ratio: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    {
        (ratio * 100.0).round() as i64
    }
}

/// ISO name when standard, else `{w}×{h} cm` (`KaPrintDialog.cpp:62-66`).
#[must_use]
pub(crate) fn size_text(mm: [f64; 2]) -> String {
    if let Some(iso) = iso_name(mm) {
        return iso.to_owned();
    }
    format!("{}×{} cm", decimal_1(mm[0] / 10.0), decimal_1(mm[1] / 10.0))
}

/// Builds 「붙였을 때 크기」 combo choices (`KaPrintDialog.cpp:255-285`).
#[must_use]
pub(crate) fn output_choices(drawing_mm: [f64; 2], drawing_scale: f64) -> Vec<(PrintOutputTarget, String)> {
    let mut out = Vec::new();
    let mut drawing_label = String::from("도면 크기 그대로");
    if drawing_scale.is_finite() && drawing_scale > 0.0 {
        drawing_label.push_str(" · ");
        drawing_label.push_str(&format_scale_label(drawing_scale));
    }
    drawing_label.push_str(" · ");
    drawing_label.push_str(&size_text(drawing_mm));
    out.push((PrintOutputTarget::Drawing, drawing_label));

    let a0_max = fit_scale(drawing_mm, SheetPaperSize::A0);
    for denom in enlarged_scales(drawing_scale, a0_max, 3) {
        let factor = drawing_scale / denom;
        let scaled = [drawing_mm[0] * factor, drawing_mm[1] * factor];
        let label = format!(
            "{}으로 키우기 · {}배 · 약 {}",
            format_scale_label(denom),
            decimal_1(factor),
            size_text(scaled)
        );
        out.push((PrintOutputTarget::Scale(denom), label));
    }

    for paper in [
        SheetPaperSize::A0,
        SheetPaperSize::A1,
        SheetPaperSize::A2,
        SheetPaperSize::A3,
    ] {
        let factor = fit_scale(drawing_mm, paper);
        if (factor - 1.0).abs() < 0.01 {
            continue;
        }
        let tail = if drawing_scale.is_finite() && drawing_scale > 0.0 {
            format!("종이 위 약 {}", format_scale_label(drawing_scale / factor))
        } else {
            format!("도면의 {}%", percent_int(factor))
        };
        out.push((PrintOutputTarget::Paper(paper), format!("{}에 맞춤 · {tail}", paper.label_ko())));
    }
    out
}

/// Paper scale text matching `KaPrintDialog::paperScaleText` (`KaPrintDialog.cpp:385-397`).
#[must_use]
pub(crate) fn paper_scale_text(
    single_sheet: bool,
    target: PrintOutputTarget,
    drawing_scale: f64,
    plan: &PrintPlan,
) -> String {
    if !drawing_scale.is_finite() || drawing_scale <= 0.0 || !plan.ratio.is_finite() || plan.ratio <= 0.0 {
        return String::new();
    }
    let denom = drawing_scale / plan.ratio;
    let exact = if single_sheet {
        (plan.ratio - 1.0).abs() < 1e-6
    } else {
        !matches!(target, PrintOutputTarget::Paper(_))
    };
    let label = format_scale_label(denom);
    if exact { label } else { format!("약 {label}") }
}

/// Builds C++ scale distortion or edge-clip warning banner (`KaPrintDialog.cpp:493-519`).
#[must_use]
pub(crate) fn print_warning(
    single_sheet: bool,
    target: PrintOutputTarget,
    drawing_scale: f64,
    plan: &PrintPlan,
) -> Option<String> {
    let drawn = if drawing_scale.is_finite() && drawing_scale > 0.0 {
        format_scale_label(drawing_scale)
    } else {
        String::new()
    };
    let paper_scale = paper_scale_text(single_sheet, target, drawing_scale, plan);
    if single_sheet {
        if (plan.ratio - 1.0).abs() < 1e-6 {
            return plan.edge_clip_warning();
        }
        let tail = " 실제 크기로 찍으려면 「여러 장으로 나눠 크게 인쇄」를 고르세요.";
        if !drawn.is_empty() {
            return Some(format!(
                "용지에 맞추느라 {}%로 줄입니다. 도면에 적힌 {drawn} 대신 종이 위 축척은 {paper_scale}입니다.{tail}",
                percent_int(plan.ratio)
            ));
        }
        return Some(format!(
            "용지에 맞추느라 {}%로 줄입니다. 숫자로 적은 축척은 실제와 달라집니다.{tail}",
            percent_int(plan.ratio)
        ));
    }
    if (plan.ratio - 1.0).abs() < 0.005 {
        return None;
    }
    if !drawn.is_empty() {
        return Some(format!(
            "도면에 적힌 축척 글씨({drawn})는 그대로 찍히지만 종이 위 실제 축척은 {paper_scale}입니다. 각 장의 번호 띠에 실제 축척을 함께 찍습니다. 막대 축척은 그대로 맞습니다."
        ));
    }
    let verb = if plan.ratio > 1.0 { "키워" } else { "줄여" };
    Some(format!(
        "도면을 {}%로 {verb} 찍습니다. 숫자로 적은 축척(예: 1:5,000)은 실제와 달라지고, 막대 축척은 그대로 맞습니다.",
        percent_int(plan.ratio)
    ))
}

#[cfg(test)]
#[path = "print_output_scale_tests.rs"]
mod tests;
