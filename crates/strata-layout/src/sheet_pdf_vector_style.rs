//! Per-layer vector styles and PDF 1.4 graphics state helpers for sheet PDFs.
//!
//! Emits isolated `q ... Q` graphics states per ring with ISO 32000-1 §8.4.5 `/ExtGState`
//! stroking/non-stroking alpha (`/CA` & `/ca`), paper-pt line widths, dashed strokes, and
//! two-pass text halos (`1 Tr` stroke tagged `/Artifact` under `0 Tr` fill, `LabelOps.cpp:40-43`).

use std::collections::BTreeSet;

use crate::sheet_composer::DrawingSheet;
use crate::sheet_pdf_export::mm_to_pdf_points;

use super::{Run, SheetPdfLabel, VectorSheetPdf};

/// One styled vector ring or polyline in work-CRS metres (EPSG:5186 or EPSG:5187).
#[derive(Debug, Clone, PartialEq)]
pub struct StyledSheetRing {
    pub xy: Vec<[f64; 2]>,
    pub closed: bool,
    pub stroke_rgba: Option<[u8; 4]>,
    pub stroke_width_pt: f64,
    pub fill_rgba: Option<[u8; 4]>,
    pub dashed: bool,
}

fn rgb_pdf([r, g, b]: [u8; 3]) -> String {
    format!(
        "{:.3} {:.3} {:.3}",
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0
    )
}

fn ring_flags(ring: &StyledSheetRing) -> (bool, bool) {
    let has_fill = ring.closed && ring.xy.len() >= 3 && ring.fill_rgba.is_some_and(|c| c[3] > 0);
    let has_stroke = ring.xy.len() >= 2
        && ring.stroke_rgba.is_some_and(|c| c[3] > 0)
        && ring.stroke_width_pt.is_finite()
        && ring.stroke_width_pt > 0.0;
    (has_fill, has_stroke)
}

fn ring_alphas(ring: &StyledSheetRing, has_fill: bool, has_stroke: bool) -> (u8, u8) {
    let fill_a = if has_fill { ring.fill_rgba.map_or(255, |c| c[3]) } else { 255 };
    let stroke_a = if has_stroke { ring.stroke_rgba.map_or(255, |c| c[3]) } else { 255 };
    (fill_a, stroke_a)
}

/// Builds an inline PDF 1.4 `/ExtGState << ... >>` resource entry for all translucent rings.
pub(crate) fn collect_ext_gstate(rings: &[StyledSheetRing]) -> String {
    let mut pairs = BTreeSet::new();
    for ring in rings {
        let (has_fill, has_stroke) = ring_flags(ring);
        if !has_fill && !has_stroke {
            continue;
        }
        let (fa, sa) = ring_alphas(ring, has_fill, has_stroke);
        if fa < 255 || sa < 255 {
            pairs.insert((fa, sa));
        }
    }
    if pairs.is_empty() {
        return String::new();
    }
    let mut out = String::from("/ExtGState <<");
    for (fa, sa) in pairs {
        out.push_str(&format!(
            " /GS{fa}_{sa} << /Type /ExtGState /ca {:.3} /CA {:.3} >>",
            f64::from(fa) / 255.0,
            f64::from(sa) / 255.0
        ));
    }
    out.push_str(" >>");
    out
}

/// Inserts a non-empty `/ExtGState` resource entry into a page dictionary's `/Resources << ... >>`.
pub(crate) fn inject_ext_gstate(page_dict: Vec<u8>, ext_gstate: &str) -> Vec<u8> {
    if ext_gstate.is_empty() {
        return page_dict;
    }
    match String::from_utf8(page_dict) {
        Ok(text) => text
            .replacen("/Resources << ", &format!("/Resources << {ext_gstate} "), 1)
            .into_bytes(),
        Err(err) => err.into_bytes(),
    }
}

/// Renders styled vector rings clipped to `sheet.map_frame`, isolating each ring in `q ... Q`.
pub(crate) fn styled_rings_path(
    sheet: &DrawingSheet,
    center: [f64; 2],
    rings: &[StyledSheetRing],
) -> String {
    if !rings.iter().any(|r| {
        let (f, s) = ring_flags(r);
        f || s
    }) {
        return String::new();
    }
    let (x, y, w, h) = (
        mm_to_pdf_points(sheet.map_frame.x_mm),
        mm_to_pdf_points(sheet.height_mm - sheet.map_frame.y_mm - sheet.map_frame.height_mm),
        mm_to_pdf_points(sheet.map_frame.width_mm),
        mm_to_pdf_points(sheet.map_frame.height_mm),
    );
    let mut out = format!("q {x:.2} {y:.2} {w:.2} {h:.2} re W n\n");
    for ring in rings {
        let (has_fill, has_stroke) = ring_flags(ring);
        if !has_fill && !has_stroke {
            continue;
        }
        let (fa, sa) = ring_alphas(ring, has_fill, has_stroke);
        out.push_str("q ");
        if fa < 255 || sa < 255 {
            out.push_str(&format!("/GS{fa}_{sa} gs "));
        }
        if let Some([r, g, b, _]) = ring.fill_rgba.filter(|_| has_fill) {
            out.push_str(&format!("{} rg ", rgb_pdf([r, g, b])));
        }
        if let Some([r, g, b, _]) = ring.stroke_rgba.filter(|_| has_stroke) {
            out.push_str(&format!("{:.2} w {} RG 1 J 1 j ", ring.stroke_width_pt, rgb_pdf([r, g, b])));
            if ring.dashed {
                out.push_str("[5.67 2.83] 0 d ");
            }
        }
        out.push('\n');
        for (i, xy) in ring.xy.iter().enumerate() {
            let p = sheet.world_to_sheet_mm(center, *xy);
            let cmd = if i == 0 { "m" } else { "l" };
            out.push_str(&format!(
                "{:.2} {:.2} {cmd}\n",
                mm_to_pdf_points(p[0]),
                mm_to_pdf_points(sheet.height_mm - p[1])
            ));
        }
        let op = match (has_fill, has_stroke, ring.closed) {
            (true, true, _) => "h B",
            (true, false, _) => "h f",
            (false, true, true) => "h S",
            (false, true, false) => "S",
            (false, false, _) => continue,
        };
        out.push_str(&format!("{op}\nQ\n"));
    }
    out.push_str("Q\n");
    out
}

/// Appends one PDF text run; chrome runs emit plain `BT ... Tj ET`, while feature labels support
/// map-frame clipping, foreground ink, and a round-join `1 Tr` `/Artifact` halo beneath `0 Tr` fill.
pub(crate) fn append_run(body: &mut String, run: &Run, hex: &str) {
    let size = format!("{:.2}", run.size)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned();
    if run.color_rgb.is_none() && run.halo_rgb.is_none() && run.clip_pt.is_none() {
        body.push_str(&format!("BT /F1 {size} Tf {:.2} {:.2} Td <{hex}> Tj ET\n", run.x, run.y));
        return;
    }
    body.push_str("q ");
    if let Some([cx, cy, cw, ch]) = run.clip_pt {
        body.push_str(&format!("{cx:.2} {cy:.2} {cw:.2} {ch:.2} re W n "));
    }
    if let Some(halo) = run.halo_rgb {
        // Centered stroke of 1.6 mm leaves a 0.8 mm outer buffer (`LabelOps.cpp:40-43`).
        let halo_w = mm_to_pdf_points(1.6);
        body.push_str(&format!(
            "1 j 1 J {halo_w:.2} w {} RG /Artifact BMC BT /F1 {size} Tf 1 Tr {:.2} {:.2} Td <{hex}> Tj ET EMC\n",
            rgb_pdf(halo),
            run.x,
            run.y
        ));
    }
    let fg = run.color_rgb.unwrap_or([31, 35, 40]);
    body.push_str(&format!(
        "{} rg BT /F1 {size} Tf 0 Tr {:.2} {:.2} Td <{hex}> Tj ET\nQ\n",
        rgb_pdf(fg),
        run.x,
        run.y
    ));
}

/// Converts map feature labels into clipped, multi-line PDF text runs (`LabelOps.cpp:67-130`).
pub(crate) fn push_feature_labels(runs: &mut Vec<Run>, doc: &VectorSheetPdf<'_>) {
    let frame = &doc.sheet.map_frame;
    let clip_pt = [
        mm_to_pdf_points(frame.x_mm),
        mm_to_pdf_points(doc.sheet.height_mm - frame.y_mm - frame.height_mm),
        mm_to_pdf_points(frame.width_mm),
        mm_to_pdf_points(frame.height_mm),
    ];
    for label in doc.labels {
        push_one_label(runs, doc, frame, clip_pt, label);
    }
}

fn push_one_label(
    runs: &mut Vec<Run>,
    doc: &VectorSheetPdf<'_>,
    frame: &crate::sheet_composer::SheetRectMm,
    clip_pt: [f64; 4],
    label: &SheetPdfLabel,
) {
    let at = doc.sheet.world_to_sheet_mm(doc.map_center_xy, label.xy);
    let in_frame = at[0].is_finite()
        && at[1].is_finite()
        && at[0] >= frame.x_mm
        && at[0] <= frame.x_mm + frame.width_mm
        && at[1] >= frame.y_mm
        && at[1] <= frame.y_mm + frame.height_mm;
    if !in_frame {
        return;
    }
    let size = if label.size_pt.is_finite() && label.size_pt > 0.0 { label.size_pt } else { 8.0 };
    let line_step_mm = size * 1.2 * 25.4 / 72.0;
    for (idx, line) in label.text.split('\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        runs.push(Run {
            size,
            x: mm_to_pdf_points(at[0]),
            y: mm_to_pdf_points(doc.sheet.height_mm - (at[1] + line_step_mm * idx as f64)) - size * 0.8,
            max_width_pt: None,
            text: line.to_owned(),
            color_rgb: Some(label.color_rgb),
            halo_rgb: label.halo_rgb,
            clip_pt: Some(clip_pt),
            align_center: false,
        });
    }
}
