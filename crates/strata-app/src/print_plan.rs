//! Physical page planning, target/cpp-ref/src/core/TilePrint.cpp:261-338
//! and default 5 mm margins, target/cpp-ref/src/app/KaPrintDialog.cpp:36,363-378.
use std::collections::BTreeSet;
use serde::{Deserialize, Serialize};
use strata_layout::sheet_composer::SheetPaperSize;

/// Default margins when no printer is known or a printer reports narrower hardware margins
/// (`KaPrintDialog.cpp:36` `kDefaultMarginMm`).
pub(crate) const DEFAULT_MARGIN_MM: f64 = 5.0;
/// Bottom band for sheet number and 5 cm verification bar (`KaPrintDialog.cpp:37` `kLabelBandMm`).
pub(crate) const LABEL_BAND_MM: f64 = 6.0;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct DevicePaper {
    pub name: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub portrait: [f64; 4],
    pub landscape: [f64; 4],
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum PrintMode {
    Single,
    Tiled { overlap_mm: f64, marks: bool, overview: bool },
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Page {
    pub source_mm: [f64; 4],
    pub target_mm: [f64; 4],
    pub row: u32,
    pub col: u32,
    pub sheet_number: u32,
    pub total_sheets: u32,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PrintPlan {
    pub tiled: bool,
    pub landscape: bool,
    pub paper_mm: [f64; 2],
    pub printable_mm: [f64; 4],
    pub ratio: f64,
    pub edge_may_clip: bool,
    pub overlap_mm: f64,
    pub rows: u32,
    pub cols: u32,
    pub marks: bool,
    pub overview: bool,
    pub pages: Vec<Page>,
}

impl PrintPlan {
    /// C++ `KaPrintDialog::warning` for actual-size single sheet whose edges enter the unprintable
    /// margin (`KaPrintDialog.cpp:498-502`).
    pub(crate) fn edge_clip_warning(&self) -> Option<String> {
        if !self.edge_may_clip {
            return None;
        }
        let left = self.printable_mm[0];
        let top = self.printable_mm[1];
        let right = (self.paper_mm[0] - (self.printable_mm[0] + self.printable_mm[2])).max(0.0);
        let bottom = (self.paper_mm[1] - (self.printable_mm[1] + self.printable_mm[3])).max(0.0);
        let edge = left.max(top).max(right).max(bottom);
        let raw = format!("{edge:.1}");
        let edge_text = raw.strip_suffix(".0").unwrap_or(&raw);
        Some(format!(
            "종이 가장자리 {edge_text} mm 안쪽은 프린터가 찍지 못해 비어 나올 수 있습니다. 도면 테두리가 그보다 안쪽이면 괜찮습니다."
        ))
    }
}

pub(crate) fn build_plan(drawing: [f64; 2], paper: &DevicePaper, mode: PrintMode) -> Result<PrintPlan, String> {
    build_plan_scaled(drawing, paper, mode, 1.0)
}

pub(crate) fn build_plan_scaled(drawing: [f64; 2], paper: &DevicePaper, mode: PrintMode, scale: f64) -> Result<PrintPlan, String> {
    if drawing.iter().any(|v| !v.is_finite() || *v <= 0.0) || !scale.is_finite() || scale <= 0.0 {
        return Err("도면이나 용지 크기를 알 수 없습니다.".to_owned());
    }
    match mode {
        PrintMode::Single => {
            let landscape = drawing[0] > drawing[1];
            let (paper_mm, printable) = paper.clamped_printable(landscape);
            if paper_mm.iter().any(|v| !v.is_finite() || *v <= 0.0)
                || printable.iter().any(|v| !v.is_finite())
                || printable[2] <= 0.0
                || printable[3] <= 0.0
            {
                return Err("도면이나 용지 크기를 알 수 없습니다.".to_owned());
            }
            // Same paper size within 1 mm -> 100% actual size; otherwise auto-fit to printable area
            // so changing paper size (A4 <-> A3) fills the chosen paper cleanly without blank borders.
            let same_paper = (drawing[0] - paper_mm[0]).abs() <= 1.0 && (drawing[1] - paper_mm[1]).abs() <= 1.0;
            let ratio = if same_paper {
                1.0
            } else {
                (printable[2] / drawing[0]).min(printable[3] / drawing[1])
            };
            let size = drawing.map(|v| v * ratio);
            let margin_left = printable[0];
            let margin_top = printable[1];
            let margin_right = (paper_mm[0] - (printable[0] + printable[2])).max(0.0);
            let margin_bottom = (paper_mm[1] - (printable[1] + printable[3])).max(0.0);
            // TilePrint.cpp:318-323: actual size centered on paper may cross unprintable edges.
            let edge_may_clip = same_paper
                && ((paper_mm[0] - drawing[0]) * 0.5 + 0.01 < margin_left.max(margin_right)
                    || (paper_mm[1] - drawing[1]) * 0.5 + 0.01 < margin_top.max(margin_bottom));
            // TilePrint.cpp:474-476: same-size sheet centres on the physical paper; auto-fit centres in printable.
            let target_mm = if same_paper {
                [(paper_mm[0] - size[0]) * 0.5, (paper_mm[1] - size[1]) * 0.5, size[0], size[1]]
            } else {
                [printable[0] + (printable[2] - size[0]) * 0.5, printable[1] + (printable[3] - size[1]) * 0.5, size[0], size[1]]
            };
            Ok(PrintPlan {
                tiled: false,
                landscape,
                paper_mm,
                printable_mm: printable,
                ratio,
                edge_may_clip,
                overlap_mm: 0.0,
                rows: 1,
                cols: 1,
                marks: false,
                overview: false,
                pages: vec![Page { source_mm: [0.0, 0.0, drawing[0], drawing[1]], target_mm, row: 0, col: 0, sheet_number: 1, total_sheets: 1 }],
            })
        }
        PrintMode::Tiled { overlap_mm, marks, overview } => {
            if !overlap_mm.is_finite() || overlap_mm < 0.0 {
                return Err("겹침과 여백이 용지보다 큽니다. 겹침을 줄여 주세요.".to_owned());
            }
            let portrait = tiled(drawing, paper, false, overlap_mm, marks, overview, scale);
            let landscape = tiled(drawing, paper, true, overlap_mm, marks, overview, scale);
            match (portrait, landscape) {
                (Ok(a), Ok(b)) => Ok(if b.pages.len() < a.pages.len() { b } else { a }),
                (Ok(plan), Err(_)) | (Err(_), Ok(plan)) => Ok(plan),
                (Err(why), Err(_)) => Err(why),
            }
        }
    }
}

/// Filters skipped 0-based tile indices out of `plan` idempotently by original `sheet_number`,
/// automatically turning `overview` off when any sheet is skipped (`KaPrintDialog.cpp:403-406`).
/// Returns `Err` if all tiles would be skipped.
pub(crate) fn apply_skipped(plan: &mut PrintPlan, skipped: &BTreeSet<usize>) -> Result<(), String> {
    if skipped.is_empty() {
        return Ok(());
    }
    let filtered: Vec<Page> = plan
        .pages
        .iter()
        .filter(|page| {
            usize::try_from(page.sheet_number.saturating_sub(1))
                .map_or(true, |orig_idx| !skipped.contains(&orig_idx))
        })
        .cloned()
        .collect();
    if filtered.is_empty() {
        return Err("찍을 장을 하나 이상 고르세요.".to_owned());
    }
    if filtered.len() < plan.pages.len() {
        plan.pages = filtered;
        plan.overview = false;
    }
    Ok(())
}

impl DevicePaper {
    /// Paper with C++ 5 mm default margins when no printer is known (`KaPrintDialog.cpp:36,364-366`).
    pub(crate) fn default_with_margins(paper: SheetPaperSize) -> Self {
        let (width_mm, height_mm) = paper.portrait_dimensions_mm();
        let m = DEFAULT_MARGIN_MM;
        Self {
            name: paper.label_ko().to_owned(),
            width_mm,
            height_mm,
            portrait: [m, m, (width_mm - 2.0 * m).max(0.0), (height_mm - 2.0 * m).max(0.0)],
            landscape: [m, m, (height_mm - 2.0 * m).max(0.0), (width_mm - 2.0 * m).max(0.0)],
        }
    }

    pub(crate) fn oriented(&self, landscape: bool) -> ([f64; 2], [f64; 4]) {
        if landscape {
            ([self.height_mm, self.width_mm], self.landscape)
        } else {
            ([self.width_mm, self.height_mm], self.portrait)
        }
    }

    /// Applies `max(5 mm, printer minimum margin)` per edge (`KaPrintDialog.cpp:364,374-376`).
    pub(crate) fn clamped_printable(&self, landscape: bool) -> ([f64; 2], [f64; 4]) {
        let (size, raw) = self.oriented(landscape);
        let left = raw[0].max(0.0).max(DEFAULT_MARGIN_MM);
        let top = raw[1].max(0.0).max(DEFAULT_MARGIN_MM);
        let right = (size[0] - (raw[0] + raw[2])).max(0.0).max(DEFAULT_MARGIN_MM);
        let bottom = (size[1] - (raw[1] + raw[3])).max(0.0).max(DEFAULT_MARGIN_MM);
        let printable = [left, top, (size[0] - left - right).max(0.0), (size[1] - top - bottom).max(0.0)];
        (size, printable)
    }
}

// C++ sheetsAlong and bestPlan, target/cpp-ref/src/core/TilePrint.cpp:39-42,261-310. O(rows * cols).
fn tiled(drawing: [f64; 2], paper: &DevicePaper, landscape: bool, overlap: f64, marks: bool, overview: bool, scale: f64) -> Result<PrintPlan, String> {
    let (paper_mm, printable) = paper.clamped_printable(landscape);
    let content = [printable[2], printable[3] - if marks { LABEL_BAND_MM } else { 0.0 }];
    if content.iter().any(|v| !v.is_finite() || *v <= overlap + 1.0) {
        return Err("겹침과 여백이 용지보다 큽니다. 겹침을 줄여 주세요.".to_owned());
    }
    let output = [drawing[0] * scale, drawing[1] * scale];
    let along = |length: f64, side: f64| if length <= side + 1e-6 { 1.0 } else { ((length - overlap) / (side - overlap) - 1e-9).ceil() };
    let counts = [along(output[0], content[0]), along(output[1], content[1])];
    if counts[0] * counts[1] > 10_000.0 {
        return Err("인쇄 장수가 너무 많습니다.".to_owned());
    }
    let [cols, rows] = counts.map(|v| v as u32);
    let mut pages = Vec::with_capacity((cols * rows) as usize);
    let total = cols * rows;
    for row in 0..rows {
        for col in 0..cols {
            pages.push(Page {
                source_mm: [f64::from(col) * (content[0] - overlap), f64::from(row) * (content[1] - overlap), content[0], content[1]],
                target_mm: [printable[0], printable[1], content[0], content[1]],
                row,
                col,
                sheet_number: row * cols + col + 1,
                total_sheets: total,
            });
        }
    }
    Ok(PrintPlan { tiled: true, landscape, paper_mm, printable_mm: printable, ratio: scale, edge_may_clip: false, overlap_mm: overlap, rows, cols, marks, overview, pages })
}

#[cfg(test)]
#[path = "print_plan_tests.rs"]
mod tests;
