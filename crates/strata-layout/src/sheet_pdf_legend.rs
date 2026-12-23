//! Structured legend card (swatches, geology/soil categories, heritage badges/colors, DEM ramp)
//! and coordinate-point callouts rendered as crisp vector paths & text in sheet PDFs.

use crate::sheet_geometry::SheetRectMm;
use crate::sheet_heritage::ink_for_badge_rgb;
use crate::sheet_legend_flow::{
    composite_over_white, heritage_badge_diam_mm, heritage_badge_digit_pt, heritage_kind_square_mm,
    legend_body_pt, legend_heading_mm, legend_row_height_mm, LEGEND_BADGE_EDGE_MM,
    LEGEND_FONT_MAX_PT, LEGEND_FONT_MIN_PT, LEGEND_PAD_MM, MM_PER_PT,
};
use crate::sheet_legend_layout::{plan_legend_with_dem, LegendLayoutItem, LEGEND_ICON_GAP_MM};
use crate::sheet_pdf_export::mm_to_pdf_points;

use crate::sheet_pdf_vector::Run;

const INK_RGB: [u8; 3] = [17, 24, 39];
const COORD_INK_RGB: [u8; 3] = [0x1C, 0x19, 0x17];
const DEM_BLOCK_W_MM: f64 = 24.0;
const DEM_BAR_W_MM: f64 = 4.6;
const DEM_BAR_H_MM: f64 = 22.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfSwatch {
    Fill { fill_rgba: [u8; 4], stroke_rgba: [u8; 4] },
    Line { stroke_rgba: [u8; 4] },
    Marker { fill_rgba: [u8; 4], stroke_rgba: [u8; 4] },
    Outline { stroke_rgba: [u8; 4] },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfLegendRow {
    Layer { swatch: PdfSwatch, text: String },
    HeritageKind { colour: [u8; 3], text: String },
    HeritageSite { number: u32, colour: [u8; 3], text: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfDemRamp {
    pub title: String,
    pub note: String,
    /// Tick labels from bottom (low) to top (high), matching `dem_legend::ticks`.
    pub ticks: Vec<String>,
    /// RGB samples from top (high) to bottom (low).
    pub colors_rgb: Vec<[u8; 3]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfLegendSpec {
    pub visible: bool,
    pub rect_mm: SheetRectMm,
    pub title: String,
    pub font_pt: u32,
    pub heritage_font_pt: u32,
    pub rows: Vec<PdfLegendRow>,
    pub dem: Option<PdfDemRamp>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfCoordCallout {
    pub shaft_mm: [[f64; 2]; 2],
    pub head_mm: [[f64; 2]; 3],
    pub box_mm: [f64; 4],
    pub letter_box_mm: [f64; 4],
    pub tag: char,
    pub line_x: String,
    pub line_y: String,
}

fn rgb(c: [u8; 3]) -> String {
    format!("{:.3} {:.3} {:.3}", f64::from(c[0]) / 255.0, f64::from(c[1]) / 255.0, f64::from(c[2]) / 255.0)
}

fn pt(mm: f64) -> f64 {
    mm_to_pdf_points(mm)
}

fn pdf_y(page_h: f64, top_mm: f64) -> f64 {
    pt(page_h - top_mm)
}

fn rect_pdf(page_h: f64, x_mm: f64, y_mm: f64, w_mm: f64, h_mm: f64) -> [f64; 4] {
    [pt(x_mm), pt(page_h - y_mm - h_mm), pt(w_mm), pt(h_mm)]
}

/// 4-segment cubic Bezier circle path (`k = 4*(sqrt(2)-1)/3 ≈ 0.55228475`).
fn circle_path(cx: f64, cy: f64, r: f64) -> String {
    let k = r * 0.552_284_75;
    format!(
        "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c h ",
        cx + r, cy,
        cx + r, cy + k, cx + k, cy + r, cx, cy + r,
        cx - k, cy + r, cx - r, cy + k, cx - r, cy,
        cx - r, cy - k, cx - k, cy - r, cx, cy - r,
        cx + k, cy - r, cx + r, cy - k, cx + r, cy,
    )
}

fn push_run(runs: &mut Vec<Run>, size: f64, pos: [f64; 2], text: String, color: [u8; 3], clip: [f64; 4], center: bool) {
    if text.is_empty() { return; }
    runs.push(Run { size, x: pos[0], y: pos[1], max_width_pt: None, text, color_rgb: Some(color), halo_rgb: None, clip_pt: Some(clip), align_center: center });
}

/// Emits vector paths and text runs for the structured sheet legend card.
pub(crate) fn append_pdf_legend(body: &mut String, runs: &mut Vec<Run>, page_h: f64, spec: &PdfLegendSpec) {
    let r = spec.rect_mm;
    if !spec.visible
        || !page_h.is_finite()
        || !r.x_mm.is_finite()
        || !r.y_mm.is_finite()
        || !r.width_mm.is_finite()
        || !r.height_mm.is_finite()
        || r.width_mm <= 0.0
        || r.height_mm <= 0.0
    {
        return;
    }
    let clip = rect_pdf(page_h, r.x_mm, r.y_mm, r.width_mm, r.height_mm);
    // Opaque white card with ink frame; clipped inside for rows and DEM ramp.
    body.push_str(&format!(
        "q 1.000 1.000 1.000 rg {} RG 0.90 w {:.2} {:.2} {:.2} {:.2} re B\n{:.2} {:.2} {:.2} {:.2} re W n\n",
        rgb(INK_RGB), clip[0], clip[1], clip[2], clip[3], clip[0], clip[1], clip[2], clip[3]
    ));
    let heading_mm = legend_heading_mm(spec.font_pt);
    let title_pt = f64::from(spec.font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT));
    push_run(runs, title_pt, [pt(r.x_mm + LEGEND_PAD_MM), pdf_y(page_h, r.y_mm + heading_mm * 0.5) - title_pt * 0.35], spec.title.clone(), INK_RGB, clip, false);
    let div_y = pdf_y(page_h, r.y_mm + heading_mm - 0.5);
    body.push_str(&format!("0.50 w 0.784 0.776 0.745 RG {:.2} {:.2} m {:.2} {:.2} l S\n", pt(r.x_mm + 1.4), div_y, pt(r.x_mm + r.width_mm - 1.4), div_y));

    let body_pt = legend_body_pt(spec.font_pt);
    let heritage_pt = f64::from(spec.heritage_font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT));
    let layout_items: Vec<LegendLayoutItem> = spec
        .rows
        .iter()
        .map(|row| match row {
            PdfLegendRow::Layer { text, .. } => LegendLayoutItem {
                icon_w_mm: 4.6,
                base_h_mm: legend_row_height_mm(spec.font_pt, spec.heritage_font_pt, false, None),
                font_pt: body_pt,
                text: text.clone(),
            },
            PdfLegendRow::HeritageKind { text, .. } => LegendLayoutItem {
                icon_w_mm: heritage_kind_square_mm(spec.heritage_font_pt),
                base_h_mm: legend_row_height_mm(spec.font_pt, spec.heritage_font_pt, true, None),
                font_pt: heritage_pt,
                text: text.clone(),
            },
            PdfLegendRow::HeritageSite { number, text, .. } => LegendLayoutItem {
                icon_w_mm: heritage_badge_diam_mm(*number, spec.heritage_font_pt),
                base_h_mm: legend_row_height_mm(spec.font_pt, spec.heritage_font_pt, true, Some(*number)),
                font_pt: heritage_pt,
                text: text.clone(),
            },
        })
        .collect();
    let dem_wh = spec.dem.as_ref().map(|_| [DEM_BLOCK_W_MM, DEM_BAR_H_MM + 9.0]);
    let (plan, _, dem_rel) = plan_legend_with_dem(&layout_items, r.width_mm, r.height_mm, heading_mm, dem_wh);
    let body_top_mm = r.y_mm + heading_mm + 0.8;
    for placed in &plan.placements {
        let row = &spec.rows[placed.item_index];
        let x0 = r.x_mm + LEGEND_PAD_MM + placed.x_mm;
        let y0 = body_top_mm + placed.y_mm;
        let rh = placed.height_mm;
        let cell_clip = rect_pdf(page_h, x0, y0, placed.width_mm, rh);
        let eff_clip = intersect_clip(cell_clip, clip);
        if eff_clip[2] <= 0.0 || eff_clip[3] <= 0.0 { continue; }
        let single_line = placed.lines.len() <= 1;
        let top_pad = if single_line { rh * 0.5 - placed.line_h_mm * 0.5 } else { 0.3 };
        let line1_cy = if single_line { y0 + rh * 0.5 } else { y0 + top_pad + placed.line_h_mm * 0.5 };
        match row {
            PdfLegendRow::Layer { swatch, .. } => {
                let sw_w = 4.6;
                let sw_h = (body_pt * MM_PER_PT * 0.92).clamp(1.6, 12.0);
                let icon_cy = if single_line { line1_cy } else { line1_cy.max(y0 + sw_h * 0.5 + 0.3) };
                paint_pdf_swatch(body, page_h, x0, icon_cy, sw_w, sw_h, swatch);
                for (li, line) in placed.lines.iter().enumerate() {
                    let ly = if single_line { line1_cy } else { y0 + top_pad + (li as f64 + 0.5) * placed.line_h_mm };
                    push_run(runs, body_pt, [pt(x0 + sw_w + LEGEND_ICON_GAP_MM), pdf_y(page_h, ly) - body_pt * 0.34], line.clone(), INK_RGB, eff_clip, false);
                }
            }
            PdfLegendRow::HeritageKind { colour, .. } => {
                let side = heritage_kind_square_mm(spec.heritage_font_pt);
                let icon_cy = if single_line { line1_cy } else { line1_cy.max(y0 + side * 0.5 + 0.3) };
                let sr = rect_pdf(page_h, x0, icon_cy - side * 0.5, side, side);
                body.push_str(&format!("{} rg 0 0 0 RG {:.2} w {:.2} {:.2} {:.2} {:.2} re B\n", rgb(*colour), pt(LEGEND_BADGE_EDGE_MM), sr[0], sr[1], sr[2], sr[3]));
                for (li, line) in placed.lines.iter().enumerate() {
                    let ly = if single_line { line1_cy } else { y0 + top_pad + (li as f64 + 0.5) * placed.line_h_mm };
                    push_run(runs, heritage_pt, [pt(x0 + side + LEGEND_ICON_GAP_MM), pdf_y(page_h, ly) - heritage_pt * 0.34], line.clone(), *colour, eff_clip, false);
                }
            }
            PdfLegendRow::HeritageSite { number, colour, .. } => {
                let diam = heritage_badge_diam_mm(*number, spec.heritage_font_pt);
                let icon_cy = if single_line { line1_cy } else { line1_cy.max(y0 + diam * 0.5 + LEGEND_BADGE_EDGE_MM + 0.3) };
                let cx = pt(x0 + diam * 0.5);
                let cy = pdf_y(page_h, icon_cy);
                let path = circle_path(cx, cy, pt(diam * 0.5));
                body.push_str(&format!("{} rg 0 0 0 RG {:.2} w {path}B\n", rgb(*colour), pt(LEGEND_BADGE_EDGE_MM)));
                let digit_pt = heritage_badge_digit_pt(spec.heritage_font_pt);
                push_run(runs, digit_pt, [cx, cy - digit_pt * 0.34], number.to_string(), ink_for_badge_rgb(*colour), eff_clip, true);
                for (li, line) in placed.lines.iter().enumerate() {
                    let ly = if single_line { line1_cy } else { y0 + top_pad + (li as f64 + 0.5) * placed.line_h_mm };
                    push_run(runs, heritage_pt, [pt(x0 + diam + LEGEND_ICON_GAP_MM), pdf_y(page_h, ly) - heritage_pt * 0.34], line.clone(), *colour, eff_clip, false);
                }
            }
        }
    }
    if let (Some(dem), Some([dx, dy])) = (&spec.dem, dem_rel) {
        paint_pdf_dem(body, runs, page_h, [r.x_mm + dx, r.y_mm + dy], spec.font_pt, dem, clip);
    }
    body.push_str("Q\n");
}

fn paint_pdf_swatch(body: &mut String, page_h: f64, x0: f64, cy_mm: f64, w: f64, h: f64, swatch: &PdfSwatch) {
    match swatch {
        PdfSwatch::Line { stroke_rgba } => {
            let y = pdf_y(page_h, cy_mm);
            body.push_str(&format!("{} RG 1.20 w {:.2} {:.2} m {:.2} {:.2} l S\n", rgb(composite_over_white(*stroke_rgba)), pt(x0), y, pt(x0 + w), y));
        }
        PdfSwatch::Marker { fill_rgba, stroke_rgba } => {
            let path = circle_path(pt(x0 + w * 0.5), pdf_y(page_h, cy_mm), pt(h * 0.42));
            body.push_str(&format!("{} rg {} RG 0.80 w {path}B\n", rgb(composite_over_white(*fill_rgba)), rgb(composite_over_white(*stroke_rgba))));
        }
        PdfSwatch::Outline { stroke_rgba } => {
            let sr = rect_pdf(page_h, x0, cy_mm - h * 0.5, w, h);
            body.push_str(&format!("{} RG 0.80 w {:.2} {:.2} {:.2} {:.2} re S\n", rgb(composite_over_white(*stroke_rgba)), sr[0], sr[1], sr[2], sr[3]));
        }
        PdfSwatch::Fill { fill_rgba, stroke_rgba } => {
            let sr = rect_pdf(page_h, x0, cy_mm - h * 0.5, w, h);
            if fill_rgba[3] > 0 {
                body.push_str(&format!("{} rg {} RG 0.70 w {:.2} {:.2} {:.2} {:.2} re B\n", rgb(composite_over_white(*fill_rgba)), rgb(composite_over_white(*stroke_rgba)), sr[0], sr[1], sr[2], sr[3]));
            } else {
                body.push_str(&format!("{} RG 0.70 w {:.2} {:.2} {:.2} {:.2} re S\n", rgb(composite_over_white(*stroke_rgba)), sr[0], sr[1], sr[2], sr[3]));
            }
        }
    }
}

fn paint_pdf_dem(body: &mut String, runs: &mut Vec<Run>, page_h: f64, at_mm: [f64; 2], font_pt: u32, dem: &PdfDemRamp, clip: [f64; 4]) {
    let [x_mm, y_mm] = at_mm;
    let label_pt = (legend_body_pt(font_pt) * 0.90).clamp(f64::from(LEGEND_FONT_MIN_PT), 9.0);
    push_run(runs, label_pt, [pt(x_mm), pdf_y(page_h, y_mm + 2.2)], dem.title.clone(), INK_RGB, clip, false);
    let bar_top = y_mm + 4.0;
    let steps = dem.colors_rgb.len().max(1);
    let seg_h = DEM_BAR_H_MM / steps as f64;
    for (i, &c) in dem.colors_rgb.iter().enumerate() {
        let sr = rect_pdf(page_h, x_mm, bar_top + i as f64 * seg_h, DEM_BAR_W_MM, seg_h + 0.08);
        body.push_str(&format!("{} rg {:.2} {:.2} {:.2} {:.2} re f\n", rgb(c), sr[0], sr[1], sr[2], sr[3]));
    }
    let frame = rect_pdf(page_h, x_mm, bar_top, DEM_BAR_W_MM, DEM_BAR_H_MM);
    body.push_str(&format!("0.353 0.373 0.392 RG 0.50 w {:.2} {:.2} {:.2} {:.2} re S\n", frame[0], frame[1], frame[2], frame[3]));
    if dem.ticks.len() >= 2 {
        let denom = (dem.ticks.len() - 1) as f64;
        for (idx, tick) in dem.ticks.iter().enumerate() {
            let ty_mm = bar_top + DEM_BAR_H_MM * (1.0 - idx as f64 / denom);
            let py = pdf_y(page_h, ty_mm);
            body.push_str(&format!("0.353 0.373 0.392 RG 0.50 w {:.2} {:.2} m {:.2} {:.2} l S\n", pt(x_mm + DEM_BAR_W_MM), py, pt(x_mm + DEM_BAR_W_MM + 1.4), py));
            push_run(runs, label_pt, [pt(x_mm + DEM_BAR_W_MM + 2.2), py - label_pt * 0.34], tick.clone(), INK_RGB, clip, false);
        }
    }
    let note_pt = (label_pt * 0.85).max(3.5);
    push_run(runs, note_pt, [pt(x_mm), pdf_y(page_h, bar_top + DEM_BAR_H_MM + 3.0)], dem.note.clone(), [85, 90, 95], clip, false);
}

/// Emits vector paths and text runs for coordinate callouts (NO connecting orange polygon).
pub(crate) fn append_pdf_coord_callouts(body: &mut String, runs: &mut Vec<Run>, page_h: f64, page_w: f64, callouts: &[PdfCoordCallout]) {
    if callouts.is_empty() { return; }
    let page_clip = rect_pdf(page_h, 0.0, 0.0, page_w, page_h);
    body.push_str(&format!("q {} RG {} rg\n", rgb(COORD_INK_RGB), rgb(COORD_INK_RGB)));
    for c in callouts {
        let (ax, ay) = (pt(c.shaft_mm[0][0]), pdf_y(page_h, c.shaft_mm[0][1]));
        let (bx, by) = (pt(c.shaft_mm[1][0]), pdf_y(page_h, c.shaft_mm[1][1]));
        body.push_str(&format!("{:.2} w {:.2} {:.2} m {:.2} {:.2} l S\n", pt(0.22), ax, ay, bx, by));
        body.push_str(&format!(
            "{:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l h f\n",
            pt(c.head_mm[0][0]), pdf_y(page_h, c.head_mm[0][1]),
            pt(c.head_mm[1][0]), pdf_y(page_h, c.head_mm[1][1]),
            pt(c.head_mm[2][0]), pdf_y(page_h, c.head_mm[2][1]),
        ));
        let br = rect_pdf(page_h, c.box_mm[0], c.box_mm[1], c.box_mm[2], c.box_mm[3]);
        body.push_str(&format!("1 1 1 rg 0 0 0 RG {:.2} w {:.2} {:.2} {:.2} {:.2} re B {} rg {} RG\n", pt(0.30), br[0], br[1], br[2], br[3], rgb(COORD_INK_RGB), rgb(COORD_INK_RGB)));
        push_run(runs, 6.0, [pt(c.box_mm[0] + 0.5), pdf_y(page_h, c.box_mm[1] + c.box_mm[3] * 0.30) - 2.0], c.line_x.clone(), COORD_INK_RGB, page_clip, false);
        push_run(runs, 6.0, [pt(c.box_mm[0] + 0.5), pdf_y(page_h, c.box_mm[1] + c.box_mm[3] * 0.72) - 2.0], c.line_y.clone(), COORD_INK_RGB, page_clip, false);
        let lx = pt(c.letter_box_mm[0] + c.letter_box_mm[2] * 0.5);
        let ly = pdf_y(page_h, c.letter_box_mm[1] + c.letter_box_mm[3] * 0.5) - 2.8;
        push_run(runs, 8.0, [lx, ly], c.tag.to_string(), COORD_INK_RGB, page_clip, true);
    }
    body.push_str("Q\n");
}

fn intersect_clip(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)]
}
