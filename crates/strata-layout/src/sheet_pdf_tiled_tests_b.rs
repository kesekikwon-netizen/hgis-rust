//! Additional TDD tests for `WU-D4-02` (`D4-02` skipped tile preserves original sheet number and grid total).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::sheet_composer::{DrawingSheet, SheetOrientation, SheetPaperSize};
use crate::sheet_pdf_tiled::{render_tiled_vector_sheet_pdf, TiledPdfPage, TiledPdfPlan};
use crate::sheet_pdf_vector::{extracted_text, VectorSheetPdf};

#[test]
fn sheet_pdf_tiled_preserves_original_sheet_number_when_tile_skipped() {
    let mut sheet = DrawingSheet::new(SheetPaperSize::A4, SheetOrientation::Landscape);
    sheet.reset_paper_mm(400.0, 300.0);
    let doc = VectorSheetPdf {
        sheet: &sheet,
        title: "유구배치도",
        lines: &[],
        scale_label: "축척 1 : 1000",
        crs_label: "동부원점(GRS80) · EPSG:5187",
        legend_title: "범례",
        legend_rows: &[],
        north_label: "N",
        map_center_xy: [200_000.0, 400_000.0],
        rings: &[],
        labels: &[],
        map_jpeg: None, map_jpeg_px: [0, 0], legend_spec: None, coord_callouts: &[],
    };
    // 2x2 grid with sheet #2 (row 0, col 1) omitted -> 3 pages: #1 (0,0), #3 (1,0), #4 (1,1).
    let pages = [
        TiledPdfPage { source_mm: [0.0, 0.0, 287.0, 194.0], target_mm: [5.0, 5.0, 287.0, 194.0], row: 0, col: 0 },
        TiledPdfPage { source_mm: [0.0, 184.0, 287.0, 194.0], target_mm: [5.0, 5.0, 287.0, 194.0], row: 1, col: 0 },
        TiledPdfPage { source_mm: [277.0, 184.0, 287.0, 194.0], target_mm: [5.0, 5.0, 287.0, 194.0], row: 1, col: 1 },
    ];
    let plan = TiledPdfPlan {
        paper_mm: [297.0, 210.0],
        printable_mm: [5.0, 5.0, 287.0, 200.0],
        landscape: true,
        scale: 1.0,
        overlap_mm: 10.0,
        rows: 2,
        cols: 2,
        marks: true,
        overview: false,
        sheet_name: "A4",
        paper_scale_text: "1:1,000",
        pages: &pages,
    };
    let pdf = render_tiled_vector_sheet_pdf(&doc, &plan).expect("skipped tiled PDF");
    let text = extracted_text(&pdf);
    assert!(
        text.contains("3번 장 (2행 1열) / 전체 4장"),
        "skipped tile must keep original 3/4 numbering, got: {text}"
    );
    assert!(
        text.contains("4번 장 (2행 2열) / 전체 4장"),
        "skipped tile must keep original 4/4 numbering, got: {text}"
    );
}
