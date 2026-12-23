//! Multi-page tiled vector PDF (`TilePrint::renderTiles`, `TilePrint.cpp:104-255, 374-457`).
//!
//! Embeds the WU-12a vector sheet once as a PDF Form XObject (`/Fm0`) and clips/translates it
//! onto each physical tile page at exact millimetre scale, with optional C++ overview page,
//! dashed cut marks, corner alignment ticks, mini grid map and 5 cm verification bar.

use std::sync::atomic::{AtomicBool, Ordering};

use strata_types::error::{StrataError, StrataResult};

use crate::sheet_pdf_export::mm_to_pdf_points;
use crate::sheet_pdf_vector::{
    append_runs, append_runs_with_widths, encode, font, sheet_streams_styled, style, Run,
    StyledSheetRing, VectorSheetPdf,
};

#[path = "sheet_pdf_tiled_marks.rs"]
mod marks;
pub use marks::format_decimal_1;

const TILED_CANCELLED: &str = "인쇄를 멈췄습니다.";

/// One tile page in a tiled vector PDF (`TilePrint::TileSheet`, `TilePrint.h:26-30`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TiledPdfPage {
    /// Region in scaled drawing top-down mm: `[x, y, width, height]`.
    pub source_mm: [f64; 4],
    /// Placement in paper top-down mm: `[x, y, width, height]`.
    pub target_mm: [f64; 4],
    pub row: u32,
    pub col: u32,
}

/// Parameters for `render_tiled_vector_sheet_pdf` (`TilePrint::TilePlan` + `Options`,
/// `TilePrint.h:32-46, 73-81`).
#[derive(Debug, Clone, Copy)]
pub struct TiledPdfPlan<'a> {
    pub paper_mm: [f64; 2],
    pub printable_mm: [f64; 4],
    pub landscape: bool,
    pub scale: f64,
    pub overlap_mm: f64,
    pub rows: u32,
    pub cols: u32,
    pub marks: bool,
    pub overview: bool,
    pub sheet_name: &'a str,
    pub paper_scale_text: &'a str,
    pub pages: &'a [TiledPdfPage],
}

/// Formats a scale denominator with thousands commas (`TilePrint::scaleLabel`, `TilePrint.cpp:356-358`).
#[must_use]
pub fn format_scale_label(denominator: f64) -> String {
    if !denominator.is_finite() || denominator <= 0.0 {
        return String::new();
    }
    let digits = (denominator.round() as u64).to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        let rem = digits.len() - i;
        if i > 0 && rem.is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("1:{grouped}")
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Acquire))
}

/// Renders a multi-page tiled vector PDF of `doc` according to `plan`.
pub fn render_tiled_vector_sheet_pdf(doc: &VectorSheetPdf<'_>, plan: &TiledPdfPlan<'_>) -> StrataResult<Vec<u8>> {
    render_tiled_vector_sheet_pdf_with_cancel(doc, plan, None, &mut |_, _| true)
}

/// Renders a multi-page tiled vector PDF while checking `cancel` and `progress` per page
/// (`TilePrint::renderTiles`, `TilePrint.cpp:419-453`).
pub fn render_tiled_vector_sheet_pdf_with_cancel(
    doc: &VectorSheetPdf<'_>,
    plan: &TiledPdfPlan<'_>,
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> StrataResult<Vec<u8>> {
    render_tiled_vector_sheet_pdf_styled_with_cancel(doc, &[], plan, cancel, progress)
}

/// Renders a multi-page tiled vector PDF with per-layer styled vector rings
/// (`TilePrint::renderTiles`, `TilePrint.cpp:419-453`).
pub fn render_tiled_vector_sheet_pdf_styled_with_cancel(
    doc: &VectorSheetPdf<'_>,
    styled_rings: &[StyledSheetRing],
    plan: &TiledPdfPlan<'_>,
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> StrataResult<Vec<u8>> {
    if plan.paper_mm.iter().any(|v| !v.is_finite() || *v <= 0.0) || !plan.scale.is_finite() || plan.scale <= 0.0 {
        return Err(StrataError::Export("도면이나 용지 크기를 알 수 없습니다.".to_owned()));
    }
    if plan.pages.is_empty() && !plan.overview {
        return Err(StrataError::Export("찍을 장을 하나 이상 고르세요.".to_owned()));
    }
    if is_cancelled(cancel) {
        return Err(StrataError::Export(TILED_CANCELLED.to_owned()));
    }
    let total = plan.pages.len() + usize::from(plan.overview);
    let mut done = 0usize;
    let streams = sheet_streams_styled(doc, styled_rings);
    let ext_gstate = style::collect_ext_gstate(styled_rings);
    let mut page_parts: Vec<(String, Vec<Run>)> = Vec::with_capacity(total);
    if plan.overview {
        page_parts.push(marks::build_overview_page(doc, plan));
        done += 1;
        if !progress(done, total) || is_cancelled(cancel) {
            return Err(StrataError::Export(TILED_CANCELLED.to_owned()));
        }
    }
    for page in plan.pages {
        if is_cancelled(cancel) {
            return Err(StrataError::Export(TILED_CANCELLED.to_owned()));
        }
        page_parts.push(marks::build_tile_page(doc, plan, page));
        done += 1;
        if !progress(done, total) || is_cancelled(cancel) {
            return Err(StrataError::Export(TILED_CANCELLED.to_owned()));
        }
    }
    // Include '…' so TrueType metrics and glyph outline are always embedded for right-elided text.
    let Some(face) = font::embed_face(
        streams
            .map_runs
            .iter()
            .chain(&streams.overlay_runs)
            .chain(page_parts.iter().flat_map(|(_, runs)| runs.iter()))
            .flat_map(|r| r.text.chars())
            .chain(std::iter::once('…')),
    )
    .filter(|f| !f.ttf.is_empty()) else {
        return Err(StrataError::Export(
            "PDF 한글 글꼴을 불러오거나 포함하지 못했습니다.".to_owned(),
        ));
    };
    for (_, runs) in &mut page_parts {
        marks::elide_runs(runs, Some(&face));
    }
    if is_cancelled(cancel) {
        return Err(StrataError::Export(TILED_CANCELLED.to_owned()));
    }
    let all_runs: Vec<Run> = streams
        .map_runs
        .iter()
        .chain(&streams.overlay_runs)
        .chain(page_parts.iter().flat_map(|(_, runs)| runs.iter()))
        .cloned()
        .collect();
    let (cids, cmap) = encode::unicode_map(&all_runs, &face.cid);
    let mut sheet_body = streams.map_body;
    append_runs_with_widths(&mut sheet_body, &streams.map_runs, &cids, Some(&face.width));
    sheet_body.push_str(&streams.overlay_body);
    append_runs_with_widths(&mut sheet_body, &streams.overlay_runs, &cids, Some(&face.width));
    let image = doc.map_jpeg.filter(|bytes| !bytes.is_empty());
    if image.is_some() {
        let f = &doc.sheet.map_frame;
        let (x, y, w, h) = (
            mm_to_pdf_points(f.x_mm),
            mm_to_pdf_points(doc.sheet.height_mm - f.y_mm - f.height_mm),
            mm_to_pdf_points(f.width_mm),
            mm_to_pdf_points(f.height_mm),
        );
        sheet_body = format!("q {x:.2} {y:.2} {w:.2} {h:.2} re W n q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /Im0 Do Q Q\n{sheet_body}");
    }
    let family = &face.family;
    let widths = encode::width_array(&face.width);
    let base = family.replace(' ', "");
    // Object layout: 1=Catalog, 2=Pages, 3=Type0, 4=CIDFont, 5=FontDescriptor, 6=ToUnicode, 7=FontFile2.
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        Vec::new(),
        format!("<< /Type /Font /Subtype /Type0 /BaseFont /{base} /Encoding /Identity-H /DescendantFonts [4 0 R] /ToUnicode 6 0 R >>").into_bytes(),
        format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{base} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 5 0 R /CIDToGIDMap /Identity {widths} >>").into_bytes(),
        format!("<< /Type /FontDescriptor /FontName /{base} /FontFamily ({family}) /Flags 32 /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 700 /StemV 80 /FontFile2 7 0 R >>").into_bytes(),
        encode::stream_obj(&cmap),
        encode::stream_bytes(&face.ttf),
    ];
    let form_xobj = if let Some(jpeg) = image {
        objects.push(encode::image_obj_bytes(jpeg, doc.map_jpeg_px));
        format!(" /XObject << /Im0 {} 0 R >>", objects.len())
    } else {
        String::new()
    };
    let form_extgstate = if ext_gstate.is_empty() { String::new() } else { format!(" {ext_gstate}") };
    let form_dict = format!(
        "<< /Type /XObject /Subtype /Form /FormType 1 /BBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R >>{form_xobj}{form_extgstate} >> /Length {} >>\nstream\n{sheet_body}endstream",
        mm_to_pdf_points(doc.sheet.width_mm),
        mm_to_pdf_points(doc.sheet.height_mm),
        sheet_body.len()
    );
    objects.push(form_dict.into_bytes());
    let form_obj = objects.len();
    let (pw, ph) = (mm_to_pdf_points(plan.paper_mm[0]), mm_to_pdf_points(plan.paper_mm[1]));
    let mut kids = Vec::with_capacity(page_parts.len());
    for (mut body, runs) in page_parts {
        append_runs(&mut body, &runs, &cids);
        let page_obj = objects.len() + 1;
        let stream_obj = objects.len() + 2;
        kids.push(format!("{page_obj} 0 R"));
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /Font << /F1 3 0 R >> /XObject << /Fm0 {form_obj} 0 R >> >> /Contents {stream_obj} 0 R >>"
            )
            .into_bytes(),
        );
        objects.push(encode::stream_obj(&body));
    }
    objects[1] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes();
    let title_hex = encode::utf16be_hex(doc.title);
    objects.push(format!("<< /Title <{title_hex}> /Creator (ka-hgis) /Producer (Strata) >>").into_bytes());
    let info = objects.len();
    Ok(encode::pdf_file(&objects, info))
}

#[cfg(test)]
#[path = "sheet_pdf_tiled_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sheet_pdf_tiled_tests_b.rs"]
mod tests_b;
