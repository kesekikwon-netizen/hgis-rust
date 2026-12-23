//! Letters and survey geometry for the vector sheet PDF.
//!
//! The page is the sheet the studio shows (`KaDrawingStudio::savePdf`,
//! `KaDrawingStudio.cpp:3819-3855`), not a picture of that sheet. Rings are work-CRS
//! metres (EPSG:5186 or EPSG:5187).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use strata_layout::sheet_pdf_export::mm_to_pdf_points;
use strata_layout::sheet_pdf_tiled::{
    format_scale_label, render_tiled_vector_sheet_pdf_styled_with_cancel, TiledPdfPage, TiledPdfPlan,
};
use strata_layout::sheet_pdf_vector::{
    render_vector_sheet_pdf_styled, PdfCoordCallout, PdfLegendSpec, SheetPdfLabel, StyledSheetRing,
    VectorSheetPdf,
};
use strata_types::crs::WorkCrs;

use super::gui_tab_drawing_print::{Made, TiledPdfJob};
use super::sheet_pdf_file::{put_pdf, CANCELLED};
use super::sheet_scene::{encode_basemap_jpeg, RasterInput};
use crate::app_state::StrataAppState;
use crate::dlg_drawing_print::print_plan::PrintPlan;
use crate::survey_paint_layers::{build_paint_layers_styled, paint_order, PaintPart};
use crate::survey_style::{domain_style_for_key, label_ink, DomainStyle, LABEL_SIZE_PT, MARKER_OUTLINE_MM};

#[path = "sheet_pdf_backdrop.rs"]
mod backdrop;
#[path = "sheet_pdf_source_legend.rs"]
mod legend;

/// Converts a paper-mm marker diameter into a work-CRS half-size in metres
/// (`LayerStyleDefaults.cpp:62-66`, `DrawingSheet::world_to_sheet_mm`), keeping paper size
/// invariant across all UI map scales (`1:10..=1:5,000,000`).
pub(crate) fn point_marker_half_m(marker_size_mm: f32, scale_denominator: u32) -> f64 {
    let size_mm = if marker_size_mm.is_finite() && marker_size_mm > 0.0 { f64::from(marker_size_mm).clamp(1.0, 20.0) } else { 3.5 };
    size_mm * 0.5 * f64::from(scale_denominator.max(1)) / 1000.0
}

pub(crate) struct SheetPdfInputs {
    sheet: strata_layout::sheet_composer::DrawingSheet,
    title: String,
    lines: [String; 5],
    scale: String,
    crs: &'static str,
    legend: String,
    rows: Vec<String>,
    pub(crate) legend_spec: PdfLegendSpec,
    coord_callouts: Vec<PdfCoordCallout>,
    pending_badges: Option<legend::PendingPdfBadges>,
    center: [f64; 2],
    rings: Vec<StyledSheetRing>,
    labels: Vec<SheetPdfLabel>,
}

impl SheetPdfInputs {
    fn as_doc<'a>(&'a self, map_jpeg: Option<&'a [u8]>, map_jpeg_px: [u32; 2]) -> VectorSheetPdf<'a> {
        VectorSheetPdf {
            sheet: &self.sheet, title: &self.title, lines: &self.lines,
            scale_label: &self.scale, crs_label: self.crs, legend_title: &self.legend,
            legend_rows: &self.rows, north_label: "N", map_center_xy: self.center,
            rings: &[], labels: &self.labels, map_jpeg, map_jpeg_px,
            legend_spec: Some(&self.legend_spec), coord_callouts: &self.coord_callouts,
        }
    }

    pub(crate) fn resolve_pending_badges(&mut self) {
        if let Some(pending) = self.pending_badges.take() {
            legend::apply_worker_badges(&mut self.legend_spec, &pending);
        }
    }
}

pub(crate) fn build_vector_pdf(inputs: &SheetPdfInputs, map_jpeg: Option<&[u8]>, map_jpeg_px: [u32; 2]) -> Result<Vec<u8>, String> {
    render_vector_sheet_pdf_styled(&inputs.as_doc(map_jpeg, map_jpeg_px), &inputs.rings).map_err(|err| err.to_string())
}

pub(crate) fn build_tiled_pdf(
    inputs: &SheetPdfInputs,
    plan: &PrintPlan,
    sheet_name: &str,
    map_jpeg: Option<&[u8]>,
    map_jpeg_px: [u32; 2],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<Vec<u8>, String> {
    let denom = f64::from(inputs.sheet.scale_denominator);
    let paper_scale = if denom > 0.0 && plan.ratio > 0.0 { format_scale_label(denom / plan.ratio) } else { String::new() };
    let pages: Vec<TiledPdfPage> = plan
        .pages
        .iter()
        .map(|p| TiledPdfPage { source_mm: p.source_mm, target_mm: p.target_mm, row: p.row, col: p.col })
        .collect();
    let tiled = TiledPdfPlan {
        paper_mm: plan.paper_mm, printable_mm: plan.printable_mm, landscape: plan.landscape,
        scale: plan.ratio, overlap_mm: plan.overlap_mm, rows: plan.rows, cols: plan.cols,
        marks: plan.marks, overview: plan.overview, sheet_name, paper_scale_text: &paper_scale, pages: &pages,
    };
    render_tiled_vector_sheet_pdf_styled_with_cancel(&inputs.as_doc(map_jpeg, map_jpeg_px), &inputs.rings, &tiled, Some(cancel), progress)
        .map_err(|err| err.to_string())
}

/// Runs basemap JPEG encoding, vector/tiled PDF generation (with per-page cancel checks) and
/// atomic draft-to-target commit off the UI thread (`TilePrint.cpp:419-453`).
pub(crate) fn spawn_pdf_worker(
    target: PathBuf,
    cancel: Arc<AtomicBool>,
    tiled: Option<TiledPdfJob>,
    mut inputs: SheetPdfInputs,
    basemap: Option<(RasterInput, [f64; 4], f32)>,
) -> Receiver<Made> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let stop = || drop(send.send(Made::Done(Err(CANCELLED.to_owned()))));
        if cancel.load(Ordering::Acquire) { return stop(); }
        inputs.resolve_pending_badges();
        if cancel.load(Ordering::Acquire) { return stop(); }
        let jpeg = basemap.and_then(|(raster, frame, dpi)| encode_basemap_jpeg(&raster, frame, dpi));
        if cancel.load(Ordering::Acquire) { return stop(); }
        let (jpeg_bytes, jpeg_px) = jpeg.as_ref().map_or((None, [0, 0]), |(b, px)| (Some(b.as_slice()), *px));
        let built = match tiled {
            Some(job) => build_tiled_pdf(&inputs, &job.plan, job.sheet_name, jpeg_bytes, jpeg_px, &cancel, &mut |done, total| {
                drop(send.send(Made::Progress { done, total }));
                !cancel.load(Ordering::Acquire)
            }),
            None => build_vector_pdf(&inputs, jpeg_bytes, jpeg_px),
        };
        if cancel.load(Ordering::Acquire) { return stop(); }
        let pdf = match built { Ok(bytes) => bytes, Err(why) => return drop(send.send(Made::Done(Err(why)))) };
        drop(send.send(Made::Saving));
        let written = put_pdf(&target, &pdf, &cancel);
        drop(send.send(Made::Done(written.map(|()| 0))));
    });
    receive
}

impl StrataAppState {
    pub(crate) fn sheet_pdf_inputs(&mut self) -> SheetPdfInputs {
        let center = self.sheet_map_center();
        let lines = self.sheet_title_block_lines_on(chrono::Local::now().date_naive());
        let scale = super::gui_tab_drawing_decoration::scale_text(self.drawing.sheet.scale_denominator);
        let crs = match self.work_crs {
            WorkCrs::Epsg5186 => "중부원점(GRS80) · EPSG:5186",
            WorkCrs::Epsg5187 => "동부원점(GRS80) · EPSG:5187",
        };
        let sheet = self.drawing.sheet.clone();
        let (legend_spec, coord_callouts, pending_badges) = legend::build_pdf_legend_and_callouts(self, &sheet, center);
        let rows = legend::pdf_legend_row_texts(&legend_spec);
        let (rings, labels) = self.sheet_pdf_marks();
        let title = self.drawing.title_ko.clone();
        let legend = sheet.legend_title.clone();
        SheetPdfInputs { sheet, title, lines, scale, crs, legend, rows, legend_spec, coord_callouts, pending_badges, center, rings, labels }
    }

    /// The PDF 「PDF 내보내기」 and submit package (`submit_package_write.rs`) write.
    #[cfg(test)]
    pub(crate) fn vector_sheet_pdf(&mut self, map_jpeg: Option<&[u8]>, map_jpeg_px: [u32; 2]) -> Result<Vec<u8>, String> {
        let mut inputs = self.sheet_pdf_inputs();
        inputs.resolve_pending_badges();
        build_vector_pdf(&inputs, map_jpeg, map_jpeg_px)
    }

    /// Rings and the names C++ prints on them (`LabelOps.cpp:67-130`, area text `:217-245`,
    /// cadastral `JIBUN` while the scale is closer than 1:10000, `CadastralImport.cpp:250-263`).
    fn sheet_pdf_marks(&self) -> (Vec<StyledSheetRing>, Vec<SheetPdfLabel>) {
        let (mut rings, mut labels) = (Vec::new(), Vec::new());
        let rs = &self.home_map.real_survey;
        let style_or = |k: &str| rs.layer_styles.get(k).copied().unwrap_or_else(|| domain_style_for_key(k));
        if rs.is_layer_visible("조사구역") {
            let s = style_or("survey_area");
            rs.survey_rings.iter().for_each(|r| push_poly(&mut rings, r, s));
        }
        if rs.is_layer_visible("시굴격자") {
            let s = style_or("trial_trench");
            rs.trenches.iter().for_each(|t| push_poly(&mut rings, &t.ring, s));
        }
        if rs.is_layer_visible("지적도 · 조사 주변 5km") {
            let s = style_or("cadastral_copied");
            let letters = self.drawing.sheet.scale_denominator <= 10_000 && rs.is_label_visible("지적도 · 조사 주변 5km");
            for parcel in &rs.cadastral_parcels {
                push_poly(&mut rings, &parcel.ring, s);
                if letters && !parcel.jibun.is_empty() {
                    labels.push(make_label(parcel.jibun.clone(), parcel.center, f64::from(LABEL_SIZE_PT), [31, 35, 40]));
                }
            }
        }
        if rs.is_layer_visible("참조 지도") && rs.is_layer_visible("지정유산") {
            for site in &rs.heritage_polys {
                if rs.is_layer_visible(&site.layer_name) {
                    let [r, g, b] = if site.is_green { [34, 148, 52] } else { [176, 28, 128] };
                    let s = DomainStyle {
                        fill: [r, g, b, 42], stroke: [r, g, b, 255], stroke_width_mm: 0.45,
                        ..domain_style_for_key("survey_area")
                    };
                    push_poly(&mut rings, &site.ring, s);
                }
            }
        }
        for (meters, ring) in &rs.distance_rings {
            if rs.is_layer_visible(&format!("주변 {meters}m")) {
                ring.lines.iter().for_each(|line| push_line(&mut rings, line, [184, 58, 24, 255], 0.7, false));
            }
        }
        let scene_style = style_or("survey_area");
        self.home_map.scene.polygons.iter().for_each(|p| push_poly(&mut rings, &p.world_pts, scene_style));
        let layers = build_paint_layers_styled(&self.survey_tables, self.work_crs.into(), &rs.label_views, &rs.layer_styles);
        let scale_denom = self.drawing.sheet.scale_denominator;
        for idx in paint_order(&self.left_layers.entries, &layers) {
            let layer = &layers[idx];
            let entry = self.left_layers.entries.iter().find(|e| e.layer_key == layer.table);
            let title = entry.map_or(layer.title.as_str(), |e| e.label_ko.as_str());
            if !rs.is_layer_visible(title) {
                continue;
            }
            let opacity = entry.map_or(1.0, |e| e.opacity.clamp(0.0, 1.0));
            let letters = rs.is_label_visible(title);
            let view = rs.label_views.get(&layer.table);
            let size_pt = view.map_or(f64::from(LABEL_SIZE_PT), |v| v.size_pt(f64::from(LABEL_SIZE_PT)));
            let color_rgb = view.and_then(|v| v.color_rgb).unwrap_or_else(|| label_ink(&layer.rule));
            let halo_rgb = view.and_then(|v| v.halo).unwrap_or(true).then_some([255, 255, 255]);
            for feature in &layer.features {
                let style = fade_style(feature.classification.resolve(layer.style).0, opacity);
                if letters {
                    if let (Some(text), Some(anchor)) = (&feature.label, feature.anchor) {
                        if !text.is_empty() {
                            labels.push(SheetPdfLabel { text: text.clone(), xy: anchor.xy, size_pt, color_rgb, halo_rgb });
                        }
                    }
                }
                let half_m = point_marker_half_m(style.marker_size_mm, scale_denom);
                for part in &feature.parts {
                    push_part(&mut rings, part, style, half_m);
                }
            }
        }
        let (user_rings, user_labels) = self.ref_vectors.collect_vector_pdf_marks(
            &|k| self.left_layers.entries.iter().find(|e| e.layer_key == k).is_some_and(|e| rs.is_layer_visible(&e.label_ko)),
            &|k| self.left_layers.entries.iter().find(|e| e.layer_key == k).is_some_and(|e| rs.is_label_visible(&e.label_ko)),
        );
        let user_w = mm_to_pdf_points(0.2);
        for r in user_rings {
            if r.xy.len() >= 2 {
                rings.push(StyledSheetRing {
                    xy: r.xy, closed: r.filled, stroke_rgba: Some([0, 0, 0, 255]),
                    stroke_width_pt: user_w, fill_rgba: r.filled.then_some([0, 0, 0, 32]), dashed: false,
                });
            }
        }
        labels.extend(user_labels);
        (rings, labels)
    }
}

fn make_label(text: String, xy: [f64; 2], size_pt: f64, color_rgb: [u8; 3]) -> SheetPdfLabel {
    SheetPdfLabel { text, xy, size_pt, color_rgb, halo_rgb: Some([255, 255, 255]) }
}

fn fade_style(mut s: DomainStyle, opacity: f32) -> DomainStyle {
    if opacity < 1.0 {
        let fade = |c: [u8; 4]| [c[0], c[1], c[2], (f32::from(c[3]) * opacity).round() as u8];
        (s.fill, s.stroke, s.casing) = (fade(s.fill), fade(s.stroke), s.casing.map(|(c, w)| (fade(c), w)));
    }
    s
}

fn push_part(rings: &mut Vec<StyledSheetRing>, part: &PaintPart, style: DomainStyle, half_m: f64) {
    match part {
        PaintPart::Point(xy) => {
            let pen = if style.stroke[3] > 0 { style.stroke } else { style.fill };
            push_line(rings, &[[xy[0] - half_m, xy[1]], [xy[0] + half_m, xy[1]]], pen, MARKER_OUTLINE_MM, false);
            push_line(rings, &[[xy[0], xy[1] - half_m], [xy[0], xy[1] + half_m]], pen, MARKER_OUTLINE_MM, false);
        }
        PaintPart::Line(pts) => {
            if let Some((c, w)) = style.casing { push_line(rings, pts, c, w, false); }
            push_line(rings, pts, style.stroke, style.stroke_width_mm, style.dashed);
        }
        PaintPart::Polygon(parts) => parts.iter().for_each(|ring| push_poly(rings, ring, style)),
    }
}

fn push_poly(out: &mut Vec<StyledSheetRing>, xy: &[[f64; 2]], s: DomainStyle) {
    if xy.len() >= 2 {
        out.push(StyledSheetRing { xy: xy.to_vec(), closed: true, stroke_rgba: (s.stroke[3] > 0).then_some(s.stroke), stroke_width_pt: mm_to_pdf_points(f64::from(s.stroke_width_mm)), fill_rgba: (s.fill[3] > 0).then_some(s.fill), dashed: s.dashed });
    }
}

fn push_line(out: &mut Vec<StyledSheetRing>, xy: &[[f64; 2]], stroke: [u8; 4], width_mm: f32, dashed: bool) {
    if xy.len() >= 2 && stroke[3] > 0 {
        out.push(StyledSheetRing { xy: xy.to_vec(), closed: false, stroke_rgba: Some(stroke), stroke_width_pt: mm_to_pdf_points(f64::from(width_mm)), fill_rgba: None, dashed });
    }
}

#[cfg(test)]
#[path = "sheet_pdf_source_tests.rs"]
mod tests;
