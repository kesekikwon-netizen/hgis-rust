//! The sheet PDF is a page of text and paths, at the C++ paper sizes.
//!
//! Page boxes: A4 portrait 210×297 mm (`KaDrawingStudio.h:58-59`), the field sheet
//! 317×220 mm (`KaDrawingStudio.h:60-67`), A3 297×420 mm (`KaPaperDialog.cpp:162-164`).
//! 1 mm = 72/25.4 pt. A picture page has no text operators, so it fails here.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::picture_pdf::picture_page_pdf;
use crate::sheet_composer::{DrawingSheet, SheetOrientation, SheetPaperSize};
use crate::sheet_pdf_export::mm_to_pdf_points;
use crate::sheet_pdf_tiled::{render_tiled_vector_sheet_pdf_styled_with_cancel, TiledPdfPage, TiledPdfPlan};
use crate::sheet_pdf_vector::{
    extracted_text, render_vector_sheet_pdf, render_vector_sheet_pdf_styled, SheetPdfLabel,
    SheetVectorRing, StyledSheetRing, VectorSheetPdf,
};

fn pt(mm: f64) -> String {
    format!("{:.2}", mm_to_pdf_points(mm))
}

fn page(paper: SheetPaperSize, orientation: SheetOrientation) -> DrawingSheet {
    DrawingSheet::new(paper, orientation)
}

fn paint<'a>(
    sheet: &'a DrawingSheet,
    title: &'a str,
    lines: &'a [String],
    rings: &'a [SheetVectorRing],
    center: [f64; 2],
) -> Vec<u8> {
    render_vector_sheet_pdf(&VectorSheetPdf {
        sheet,
        title,
        lines,
        scale_label: "축척 1 : 5000",
        crs_label: "동부원점(GRS80) · EPSG:5187",
        legend_title: "범례",
        legend_rows: &["조사구역".to_owned()],
        north_label: "N",
        map_center_xy: center,
        rings,
        labels: &[],
        map_jpeg: None, map_jpeg_px: [0, 0], legend_spec: None, coord_callouts: &[],
    })
    .unwrap()
}

fn media_box(pdf: &[u8]) -> String {
    let text = String::from_utf8_lossy(pdf);
    let at = text.find("/MediaBox [0 0 ").unwrap();
    text[at..].split_once(']').unwrap().0.to_owned() + "]"
}

#[test]
fn vector_pdf_has_extractable_text_paths_and_cpp_page_boxes() {
    let a4 = page(SheetPaperSize::A4, SheetOrientation::Portrait);
    let lines = ["도면명   유구배치도".to_owned()];
    let pdf = paint(&a4, "유구배치도", &lines, &[], [200_000.0, 400_000.0]);
    let text = extracted_text(&pdf);
    assert!(text.contains("유구배치도"), "title is not text: {text}");
    assert!(text.contains("도면명   유구배치도"), "{text}");
    assert!(text.contains("축척 1 : 5000"), "{text}");
    assert!(text.contains("동부원점(GRS80) · EPSG:5187"), "{text}");
    assert!(text.contains("범례"), "{text}");
    assert!(text.contains("조사구역"), "{text}");
    assert!(text.contains('N'), "{text}");
    let raw = String::from_utf8_lossy(&pdf);
    assert!(
        raw.contains("BT") && raw.contains("Tj") && raw.contains("ET"),
        "no text operators"
    );
    assert!(
        raw.contains("Malgun Gothic") || raw.contains("Noto Sans KR") || raw.contains("IBM Plex Sans KR"),
        "layout face is not the embedded Hangul font"
    );
    assert!(
        raw.contains("15 Tf"),
        "title is not 15 pt (LayoutService.cpp:416)"
    );
    assert!(
        raw.contains("/FontFile2") || raw.contains("/FontFile3"),
        "the Hangul face is not embedded"
    );
    assert!(
        !raw.contains("/DCTDecode") && !raw.contains("/Subtype /Image"),
        "the page is a picture"
    );
    assert!(raw.contains("re"), "the frame is not a path");
    assert_eq!(
        media_box(&pdf),
        format!("/MediaBox [0 0 {} {}]", pt(210.0), pt(297.0))
    );
    assert!((a4.map_frame.x_mm - 10.0).abs() < 1e-9 && (a4.map_frame.y_mm - 10.0).abs() < 1e-9);
    let (x, y, w, h) = (
        pt(a4.map_frame.x_mm),
        pt(a4.height_mm - a4.map_frame.y_mm - a4.map_frame.height_mm),
        pt(a4.map_frame.width_mm),
        pt(a4.map_frame.height_mm),
    );
    assert!(
        raw.contains(&format!("{x} {y} {w} {h} re")),
        "map frame is not the 10 mm margin"
    );

    let field = page(SheetPaperSize::A4, SheetOrientation::Landscape);
    assert_eq!((field.width_mm, field.height_mm), (317.0, 220.0));
    let field_pdf = paint(&field, "현장", &[], &[], [0.0, 0.0]);
    assert_eq!(
        media_box(&field_pdf),
        format!("/MediaBox [0 0 {} {}]", pt(317.0), pt(220.0))
    );

    let a3 = page(SheetPaperSize::A3, SheetOrientation::Portrait);
    assert_eq!((a3.width_mm, a3.height_mm), (297.0, 420.0));
    let a3_pdf = paint(&a3, "A3", &[], &[], [0.0, 0.0]);
    assert_eq!(
        media_box(&a3_pdf),
        format!("/MediaBox [0 0 {} {}]", pt(297.0), pt(420.0))
    );
}

#[test]
fn a_survey_ring_is_a_path_at_the_paper_scale() {
    // Work CRS EPSG:5187, metres. At 1:5000, 1 m is 0.2 mm on the paper (1000/denominator).
    let mut sheet = page(SheetPaperSize::A4, SheetOrientation::Portrait);
    sheet.scale_denominator = 5_000;
    let center = [200_000.0, 400_000.0];
    let east = [center[0] + 100.0, center[1]];
    let ring = SheetVectorRing {
        xy: vec![center, east, [center[0] + 100.0, center[1] + 50.0]],
        filled: true,
    };
    let pdf = paint(&sheet, "유구", &[], &[ring], center);
    let raw = String::from_utf8_lossy(&pdf);
    assert!(
        raw.contains(" m") && raw.contains(" l"),
        "the ring is not a path: {raw}"
    );
    let cx = sheet.map_frame.x_mm + sheet.map_frame.width_mm * 0.5;
    let cy = sheet.map_frame.y_mm + sheet.map_frame.height_mm * 0.5;
    let x_mm = cx + 100.0 * (1000.0 / 5000.0);
    let y_mm = cy;
    let x_pt = pt(x_mm);
    let y_pt = pt(sheet.height_mm - y_mm);
    assert!(
        raw.contains(&format!("{x_pt} {y_pt} l")),
        "100 m east is not 20 mm on the page"
    );
}

/// A feature name is text at its ground point (`LabelOps.cpp:67-130`, PreferText at
/// `PdfExportSettings.cpp:17`).
#[test]
fn a_feature_label_is_extractable_text() {
    let sheet = page(SheetPaperSize::A4, SheetOrientation::Portrait);
    let center = [200_000.0, 400_000.0];
    let label = SheetPdfLabel {
        text: "1호 주거지".to_owned(),
        xy: center,
        size_pt: 8.0,
        color_rgb: [31, 35, 40],
        halo_rgb: Some([255, 255, 255]),
    };
    let pdf = render_vector_sheet_pdf(&VectorSheetPdf {
        sheet: &sheet,
        title: "유구",
        lines: &[],
        scale_label: "축척 1 : 5000",
        crs_label: "",
        legend_title: "",
        legend_rows: &[],
        north_label: "N",
        map_center_xy: center,
        rings: &[],
        labels: &[label],
        map_jpeg: None, map_jpeg_px: [0, 0], legend_spec: None, coord_callouts: &[],
    })
    .unwrap();
    let text = extracted_text(&pdf);
    assert!(text.contains("1호 주거지"), "{text}");
}

#[test]
fn a_picture_page_has_no_extractable_layout_text() {
    let pdf = picture_page_pdf(
        [210.0, 297.0],
        "유구배치도",
        &[0xFF, 0xD8, 0xFF, 0xD9],
        [1, 1],
    );
    let text = extracted_text(&pdf);
    assert!(!text.contains("유구배치도"), "{text}");
    assert!(pdf.windows(10).any(|w| w == b"/DCTDecode"));
}

#[test]
fn font_failure_or_empty_ttf_returns_error_and_never_emits_zero_byte_fontfile2() {
    use std::collections::BTreeMap;
    use crate::sheet_pdf_vector::{font::EmbeddedFace, render_vector_sheet_pdf_with_face, sheet_runs_and_body};

    let sheet = page(SheetPaperSize::A4, SheetOrientation::Portrait);
    let doc = VectorSheetPdf {
        sheet: &sheet,
        title: "유구배치도",
        lines: &[],
        scale_label: "축척 1 : 5000",
        crs_label: "EPSG:5187",
        legend_title: "범례",
        legend_rows: &[],
        north_label: "N",
        map_center_xy: [200_000.0, 400_000.0],
        rings: &[],
        labels: &[],
        map_jpeg: None, map_jpeg_px: [0, 0], legend_spec: None, coord_callouts: &[],
    };
    let (runs, body) = sheet_runs_and_body(&doc);
    let err_none = render_vector_sheet_pdf_with_face(&doc, runs, body, None)
        .expect_err("missing font must return Err instead of 0-byte FontFile2 PDF");
    assert!(err_none.to_string().contains("글꼴"), "expected Korean font error, got: {err_none}");

    let (runs, body) = sheet_runs_and_body(&doc);
    let empty_face = EmbeddedFace {
        family: "IBM Plex Sans KR".to_owned(),
        ttf: Vec::new(),
        cid: BTreeMap::new(),
        width: BTreeMap::new(),
    };
    let err_empty = render_vector_sheet_pdf_with_face(&doc, runs, body, Some(empty_face))
        .expect_err("empty font bytes must return Err");
    assert!(err_empty.to_string().contains("글꼴"), "expected Korean font error, got: {err_empty}");

    let ok_pdf = render_vector_sheet_pdf(&doc).expect("valid PDF with non-empty embedded font");
    let raw = String::from_utf8_lossy(&ok_pdf);
    assert!(raw.contains("/FontFile2 9 0 R"), "missing FontFile2 reference");
    assert!(!raw.contains("9 0 obj\n<< /Length 0 >>"), "FontFile2 stream must not be 0 bytes");
}

#[test]
fn styled_rings_and_labels_emit_extgstate_widths_halos_and_tiled_form_resources() {
    let mut sheet = page(SheetPaperSize::A4, SheetOrientation::Portrait);
    sheet.scale_denominator = 5_000;
    let center = [200_000.0, 400_000.0];
    let styled = [
        StyledSheetRing {
            xy: vec![center, [center[0] + 80.0, center[1]], [center[0] + 80.0, center[1] + 40.0]],
            closed: true,
            stroke_rgba: Some([0x25, 0x63, 0xEB, 255]),
            stroke_width_pt: mm_to_pdf_points(1.8),
            fill_rgba: Some([0x25, 0x63, 0xEB, 50]),
            dashed: false,
        },
        StyledSheetRing {
            xy: vec![center, [center[0] - 40.0, center[1]]],
            closed: false,
            stroke_rgba: Some([190, 24, 93, 255]),
            stroke_width_pt: mm_to_pdf_points(1.2),
            fill_rgba: None,
            dashed: true,
        },
    ];
    let labels = [SheetPdfLabel {
        text: "T-1\n(40.0 ㎡)".to_owned(),
        xy: center,
        size_pt: 11.5,
        color_rgb: [15, 23, 42],
        halo_rgb: Some([255, 255, 255]),
    }];
    let doc = VectorSheetPdf {
        sheet: &sheet, title: "유구", lines: &[], scale_label: "축척 1 : 5000", crs_label: "EPSG:5187",
        legend_title: "범례", legend_rows: &[], north_label: "N", map_center_xy: center,
        rings: &[], labels: &labels, map_jpeg: None, map_jpeg_px: [0, 0], legend_spec: None, coord_callouts: &[],
    };
    let pdf = render_vector_sheet_pdf_styled(&doc, &styled).expect("styled vector PDF");
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("/ExtGState << /GS50_255 << /Type /ExtGState /ca 0.196 /CA 1.000 >> >>"), "{raw}");
    assert!(raw.contains("/GS50_255 gs") && raw.contains("h B\nQ\n") && raw.contains("[5.67 2.83] 0 d"));
    assert!(raw.contains(&format!("{:.2} w 0.145 0.388 0.922 RG", mm_to_pdf_points(1.8))));
    assert!(raw.contains("1 j 1 J") && raw.contains("/Artifact BMC") && raw.contains("1 Tr") && raw.contains("0 Tr"));
    assert!(raw.contains("/F1 11.5 Tf"), "label font size_pt must be forwarded");
    let text = extracted_text(&pdf);
    assert!(text.contains("T-1") && text.contains("(40.0 ㎡)"), "{text}");

    let tile = [TiledPdfPage { source_mm: [0.0, 0.0, 200.0, 287.0], target_mm: [5.0, 5.0, 200.0, 287.0], row: 0, col: 0 }];
    let plan = TiledPdfPlan {
        paper_mm: [210.0, 297.0], printable_mm: [5.0, 5.0, 200.0, 287.0], landscape: false,
        scale: 1.0, overlap_mm: 10.0, rows: 1, cols: 1, marks: false, overview: false,
        sheet_name: "A4", paper_scale_text: "1:5,000", pages: &tile,
    };
    let tiled = render_tiled_vector_sheet_pdf_styled_with_cancel(&doc, &styled, &plan, None, &mut |_, _| true)
        .expect("styled tiled PDF");
    let tiled_raw = String::from_utf8_lossy(&tiled);
    assert!(tiled_raw.contains("/Subtype /Form") && tiled_raw.contains("/ExtGState << /GS50_255"));
}
