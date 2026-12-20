//! Letters and survey geometry for the vector sheet PDF.
//!
//! The page is the sheet the studio shows (`KaDrawingStudio::savePdf`,
//! `KaDrawingStudio.cpp:3819-3855`), not a picture of that sheet. Rings are work-CRS
//! metres (EPSG:5186 or EPSG:5187).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use strata_layout::sheet_pdf_tiled::{
    format_scale_label, render_tiled_vector_sheet_pdf_with_cancel, TiledPdfPage, TiledPdfPlan,
};
use strata_layout::sheet_pdf_vector::{
    render_vector_sheet_pdf, SheetPdfLabel, SheetVectorRing, VectorSheetPdf,
};
use strata_types::crs::WorkCrs;

use super::gui_tab_drawing_print::{Made, TiledPdfJob};
use super::sheet_pdf_file::{put_pdf, CANCELLED};
use super::sheet_scene::{encode_basemap_jpeg, RasterInput};
use crate::app_state::StrataAppState;
use crate::dlg_drawing_print::print_plan::PrintPlan;
use crate::survey_paint_layers::{build_paint_layers_styled, PaintPart};

#[path = "sheet_pdf_backdrop.rs"]
mod backdrop;

/// Converts a paper-mm marker diameter into a work-CRS half-size in metres
/// (`LayerStyleDefaults.cpp:62-66`, `DrawingSheet::world_to_sheet_mm`), clamped cleanly so point
/// markers stay readable and consistent in paper mm across all map scales.
pub(crate) fn point_marker_half_m(marker_size_mm: f32, scale_denominator: u32) -> f64 {
    let size_mm = if marker_size_mm.is_finite() {
        f64::from(marker_size_mm).clamp(1.0, 20.0)
    } else {
        3.5
    };
    let scale = f64::from(scale_denominator.max(1));
    (size_mm * 0.5 * scale / 1000.0).clamp(0.01, 5_000.0)
}

pub(crate) struct SheetPdfInputs {
    sheet: strata_layout::sheet_composer::DrawingSheet,
    title: String,
    lines: [String; 5],
    scale: String,
    crs: &'static str,
    legend: String,
    rows: Vec<String>,
    center: [f64; 2],
    rings: Vec<SheetVectorRing>,
    labels: Vec<SheetPdfLabel>,
}

impl SheetPdfInputs {
    fn as_doc<'a>(&'a self, map_jpeg: Option<&'a [u8]>, map_jpeg_px: [u32; 2]) -> VectorSheetPdf<'a> {
        VectorSheetPdf {
            sheet: &self.sheet,
            title: &self.title,
            lines: &self.lines,
            scale_label: &self.scale,
            crs_label: self.crs,
            legend_title: &self.legend,
            legend_rows: &self.rows,
            north_label: "N",
            map_center_xy: self.center,
            rings: &self.rings,
            labels: &self.labels,
            map_jpeg,
            map_jpeg_px,
        }
    }
}

pub(crate) fn build_vector_pdf(inputs: &SheetPdfInputs, map_jpeg: Option<&[u8]>, map_jpeg_px: [u32; 2]) -> Result<Vec<u8>, String> {
    render_vector_sheet_pdf(&inputs.as_doc(map_jpeg, map_jpeg_px)).map_err(|err| err.to_string())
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
    let paper_scale = if denom > 0.0 && plan.ratio > 0.0 {
        format_scale_label(denom / plan.ratio)
    } else {
        String::new()
    };
    let pages: Vec<TiledPdfPage> = plan
        .pages
        .iter()
        .map(|p| TiledPdfPage { source_mm: p.source_mm, target_mm: p.target_mm, row: p.row, col: p.col })
        .collect();
    let tiled = TiledPdfPlan {
        paper_mm: plan.paper_mm,
        printable_mm: plan.printable_mm,
        landscape: plan.landscape,
        scale: plan.ratio,
        overlap_mm: plan.overlap_mm,
        rows: plan.rows,
        cols: plan.cols,
        marks: plan.marks,
        overview: plan.overview,
        sheet_name,
        paper_scale_text: &paper_scale,
        pages: &pages,
    };
    render_tiled_vector_sheet_pdf_with_cancel(&inputs.as_doc(map_jpeg, map_jpeg_px), &tiled, Some(cancel), progress)
        .map_err(|err| err.to_string())
}

/// Runs basemap JPEG encoding, vector/tiled PDF generation (with per-page cancel checks) and
/// atomic draft-to-target commit off the UI thread (`TilePrint.cpp:419-453`).
pub(crate) fn spawn_pdf_worker(
    target: PathBuf,
    cancel: Arc<AtomicBool>,
    tiled: Option<TiledPdfJob>,
    inputs: SheetPdfInputs,
    basemap: Option<(RasterInput, [f64; 4], f32)>,
) -> Receiver<Made> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        if cancel.load(Ordering::Acquire) {
            drop(send.send(Made::Done(Err(CANCELLED.to_owned()))));
            return;
        }
        let jpeg = basemap.and_then(|(raster, frame, dpi)| encode_basemap_jpeg(&raster, frame, dpi));
        if cancel.load(Ordering::Acquire) {
            drop(send.send(Made::Done(Err(CANCELLED.to_owned()))));
            return;
        }
        let jpeg_bytes = jpeg.as_ref().map(|img| img.0.as_slice());
        let jpeg_px = jpeg.as_ref().map(|img| img.1).unwrap_or([0, 0]);
        let built = match tiled {
            Some(job) => build_tiled_pdf(&inputs, &job.plan, job.sheet_name, jpeg_bytes, jpeg_px, &cancel, &mut |done, total| {
                drop(send.send(Made::Progress { done, total }));
                !cancel.load(Ordering::Acquire)
            }),
            None => build_vector_pdf(&inputs, jpeg_bytes, jpeg_px),
        };
        if cancel.load(Ordering::Acquire) {
            drop(send.send(Made::Done(Err(CANCELLED.to_owned()))));
            return;
        }
        let pdf = match built {
            Ok(bytes) => bytes,
            Err(why) => {
                drop(send.send(Made::Done(Err(why))));
                return;
            }
        };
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
        let rows = self.sheet_legend_pdf_names();
        let (rings, labels) = self.sheet_pdf_marks();
        let sheet = self.drawing.sheet.clone();
        let title = self.drawing.title_ko.clone();
        let legend = sheet.legend_title.clone();
        SheetPdfInputs { sheet, title, lines, scale, crs, legend, rows, center, rings, labels }
    }

    /// The PDF 「PDF 내보내기」 and submit package (`submit_package_write.rs`) write.
    pub(crate) fn vector_sheet_pdf(&mut self, map_jpeg: Option<&[u8]>, map_jpeg_px: [u32; 2]) -> Result<Vec<u8>, String> {
        let inputs = self.sheet_pdf_inputs();
        build_vector_pdf(&inputs, map_jpeg, map_jpeg_px)
    }

    /// Rings and the names C++ prints on them (`LabelOps.cpp:67-130`, area text `:217-245`,
    /// cadastral `JIBUN` while the scale is closer than 1:10000, `CadastralImport.cpp:250-263`).
    fn sheet_pdf_marks(&self) -> (Vec<SheetVectorRing>, Vec<SheetPdfLabel>) {
        let mut rings = Vec::new();
        let mut labels = Vec::new();
        let rs = &self.home_map.real_survey;
        if rs.is_layer_visible("조사구역") {
            for ring in &rs.survey_rings {
                push_ring(&mut rings, ring, true);
            }
        }
        if rs.is_layer_visible("시굴격자") {
            for trench in &rs.trenches {
                push_ring(&mut rings, &trench.ring, true);
            }
        }
        if rs.is_layer_visible("지적도 · 조사 주변 5km") {
            let letters = self.drawing.sheet.scale_denominator <= 10_000 && rs.is_label_visible("지적도 · 조사 주변 5km");
            for parcel in &rs.cadastral_parcels {
                push_ring(&mut rings, &parcel.ring, false);
                if letters && !parcel.jibun.is_empty() {
                    labels.push(SheetPdfLabel { text: parcel.jibun.clone(), xy: parcel.center, size_pt: 8.0 });
                }
            }
        }
        if rs.is_layer_visible("참조 지도") && rs.is_layer_visible("지정유산") {
            for site in &rs.heritage_polys {
                if rs.is_layer_visible(&site.layer_name) {
                    push_ring(&mut rings, &site.ring, true);
                }
            }
        }
        for (meters, ring) in &rs.distance_rings {
            if rs.is_layer_visible(&format!("주변 {meters}m")) {
                for line in &ring.lines {
                    push_ring(&mut rings, line, false);
                }
            }
        }
        for poly in &self.home_map.scene.polygons {
            push_ring(&mut rings, &poly.world_pts, true);
        }
        let layers = build_paint_layers_styled(
            &self.survey_tables,
            self.work_crs.into(),
            &rs.label_views,
            &rs.layer_styles,
        );
        let scale_denom = self.drawing.sheet.scale_denominator;
        for layer in &layers {
            let title = self
                .left_layers
                .entries
                .iter()
                .find(|entry| entry.layer_key == layer.table)
                .map_or(layer.title.as_str(), |entry| entry.label_ko.as_str());
            if !rs.is_layer_visible(title) {
                continue;
            }
            let letters = rs.is_label_visible(title);
            let half_m = point_marker_half_m(layer.style.marker_size_mm, scale_denom);
            for feature in &layer.features {
                if letters {
                    if let (Some(text), Some(anchor)) = (&feature.label, feature.anchor) {
                        if !text.is_empty() {
                            labels.push(SheetPdfLabel { text: text.clone(), xy: anchor.xy, size_pt: 8.0 });
                        }
                    }
                }
                for part in &feature.parts {
                    match part {
                        PaintPart::Point(xy) => {
                            push_ring(
                                &mut rings,
                                &[[xy[0] - half_m, xy[1]], [xy[0] + half_m, xy[1]]],
                                false,
                            );
                            push_ring(
                                &mut rings,
                                &[[xy[0], xy[1] - half_m], [xy[0], xy[1] + half_m]],
                                false,
                            );
                        }
                        PaintPart::Line(pts) => push_ring(&mut rings, pts, false),
                        PaintPart::Polygon(parts) => {
                            for ring in parts {
                                push_ring(&mut rings, ring, true);
                            }
                        }
                    }
                }
            }
        }
        (rings, labels)
    }
}

fn push_ring(out: &mut Vec<SheetVectorRing>, xy: &[[f64; 2]], filled: bool) {
    if xy.len() >= 2 {
        out.push(SheetVectorRing {
            xy: xy.to_vec(),
            filled,
        });
    }
}

#[cfg(test)]
#[path = "sheet_pdf_source_tests.rs"]
mod tests;
