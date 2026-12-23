//! Tests for structured vector-PDF legend cards (geology/soil categories, DEM ramp,
//! heritage shape-colored text & numbered badges, independent heritage font size) and coord callouts.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::sheet_composer::{DrawingSheet, SheetOrientation, SheetPaperSize, SheetRectMm};
use crate::sheet_pdf_vector::{
    extracted_text, render_vector_sheet_pdf_styled, PdfCoordCallout, PdfDemRamp, PdfLegendRow,
    PdfLegendSpec, PdfSwatch, SheetPdfLabel, VectorSheetPdf,
};

#[test]
fn structured_pdf_legend_emits_geology_soil_dem_heritage_colors_and_overlays_map_labels() {
    let mut sheet = DrawingSheet::new(SheetPaperSize::A4, SheetOrientation::Landscape);
    sheet.legend_heritage_font_pt = 14;
    let legend_spec = PdfLegendSpec {
        visible: true,
        rect_mm: SheetRectMm { x_mm: 240.0, y_mm: 15.0, width_mm: 62.0, height_mm: 110.0 },
        title: "범례".to_owned(),
        font_pt: 10,
        heritage_font_pt: 14,
        rows: vec![
            PdfLegendRow::Layer {
                swatch: PdfSwatch::Fill { fill_rgba: [127, 198, 78, 220], stroke_rgba: [80, 80, 80, 130] },
                text: "백악기 퇴적암".to_owned(),
            },
            PdfLegendRow::Layer {
                swatch: PdfSwatch::Fill { fill_rgba: [180, 140, 90, 175], stroke_rgba: [40, 44, 52, 180] },
                text: "산악지".to_owned(),
            },
            PdfLegendRow::HeritageSite {
                number: 1,
                colour: [0x2E, 0x86, 0xC1],
                text: "대구 동촌 유적추정지".to_owned(),
            },
        ],
        dem: Some(PdfDemRamp {
            title: "해발높이 (m)".to_owned(),
            note: "비선형 눈금".to_owned(),
            ticks: vec!["0".to_owned(), "100".to_owned(), "500".to_owned(), "2000".to_owned()],
            colors_rgb: vec![[244, 243, 239], [208, 220, 120], [114, 198, 181]],
        }),
    };
    let callouts = [
        PdfCoordCallout {
            shaft_mm: [[60.0, 60.0], [50.0, 65.0]],
            head_mm: [[48.0, 66.0], [50.5, 64.0], [51.0, 66.0]],
            box_mm: [60.0, 56.0, 26.0, 7.2],
            letter_box_mm: [45.6, 60.6, 5.2, 4.2],
            tag: 'A',
            line_x: "X=400000.000".to_owned(),
            line_y: "Y=200000.000".to_owned(),
        },
        PdfCoordCallout {
            shaft_mm: [[110.0, 80.0], [100.0, 85.0]],
            head_mm: [[98.0, 86.0], [100.5, 84.0], [101.0, 86.0]],
            box_mm: [110.0, 76.0, 26.0, 7.2],
            letter_box_mm: [95.6, 80.6, 5.2, 4.2],
            tag: 'B',
            line_x: "X=400100.000".to_owned(),
            line_y: "Y=200100.000".to_owned(),
        },
    ];
    let map_labels = [SheetPdfLabel {
        text: "MAP_FEATURE_LABEL".to_owned(),
        xy: [200_000.0, 400_000.0],
        size_pt: 8.0,
        color_rgb: [31, 35, 40],
        halo_rgb: Some([255, 255, 255]),
    }];
    let doc = VectorSheetPdf {
        sheet: &sheet,
        title: "조사도면",
        lines: &[],
        scale_label: "축척 1 : 10,000",
        crs_label: "EPSG:5187",
        legend_title: "범례",
        legend_rows: &[],
        north_label: "N",
        map_center_xy: [200_000.0, 400_000.0],
        rings: &[],
        labels: &map_labels,
        map_jpeg: None,
        map_jpeg_px: [0, 0],
        legend_spec: Some(&legend_spec),
        coord_callouts: &callouts,
    };
    let pdf = render_vector_sheet_pdf_styled(&doc, &[]).expect("structured legend PDF");
    let text = extracted_text(&pdf);
    for expected in [
        "범례",
        "백악기 퇴적암",
        "산악지",
        "대구 동촌 유적추정지",
        "해발높이 (m)",
        "비선형 눈금",
        "2000",
        "X=400000.000",
        "Y=200000.000",
        "X=400100.000",
        "A",
        "B",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in PDF text: {text}");
    }
    let raw = String::from_utf8_lossy(&pdf);
    // Heritage label color #2E86C1 = 0.180 0.525 0.757 rg at 14 Tf.
    assert!(raw.contains("0.180 0.525 0.757 rg"), "heritage shape color missing on PDF legend text");
    assert!(raw.contains("/F1 14 Tf"), "independent heritage_font_pt=14 missing in PDF");
    // No orange #C2410C (0.761 0.255 0.047) stray polygon between coord callouts.
    assert!(!raw.contains("0.761 0.255 0.047 RG"), "stray orange coord frame must not appear in PDF");
    // Z-order: map feature label must appear BEFORE the opaque white legend card fill.
    let label_pos = raw.find("/Artifact BMC").expect("map feature label halo");
    let card_pos = raw.find("1.000 1.000 1.000 rg").expect("legend white card");
    assert!(label_pos < card_pos, "map feature labels must paint beneath legend card overlay");
}

#[test]
fn hidden_structured_legend_emits_no_legend_title_or_card() {
    let sheet = DrawingSheet::new(SheetPaperSize::A4, SheetOrientation::Portrait);
    let hidden = PdfLegendSpec {
        visible: false,
        rect_mm: sheet.legend_rect,
        title: "숨긴범례".to_owned(),
        font_pt: 10,
        heritage_font_pt: 10,
        rows: vec![PdfLegendRow::HeritageKind { colour: [0x8E, 0x44, 0xAD], text: "지정유산".to_owned() }],
        dem: None,
    };
    let doc = VectorSheetPdf {
        sheet: &sheet, title: "도면", lines: &[], scale_label: "1:5,000", crs_label: "EPSG:5187",
        legend_title: "숨긴범례", legend_rows: &[], north_label: "N", map_center_xy: [0.0, 0.0],
        rings: &[], labels: &[], map_jpeg: None, map_jpeg_px: [0, 0],
        legend_spec: Some(&hidden), coord_callouts: &[],
    };
    let pdf = render_vector_sheet_pdf_styled(&doc, &[]).expect("PDF");
    let text = extracted_text(&pdf);
    assert!(!text.contains("숨긴범례") && !text.contains("지정유산"), "hidden legend leaked into PDF: {text}");
}

#[test]
fn narrow_pdf_legend_wraps_long_korean_name_across_multiple_runs_preserving_full_text() {
    let sheet = DrawingSheet::new(SheetPaperSize::A4, SheetOrientation::Portrait);
    let long_site = "대구 동촌유원지 조성사업부지내 문화재 지표조사";
    let spec = PdfLegendSpec {
        visible: true,
        rect_mm: SheetRectMm { x_mm: 15.0, y_mm: 15.0, width_mm: 40.0, height_mm: 80.0 },
        title: "범례".to_owned(),
        font_pt: 8,
        heritage_font_pt: 8,
        rows: vec![PdfLegendRow::HeritageSite { number: 12, colour: [0x2E, 0x86, 0xC1], text: long_site.to_owned() }],
        dem: None,
    };
    let doc = VectorSheetPdf {
        sheet: &sheet, title: "도면", lines: &[], scale_label: "1:10,000", crs_label: "EPSG:5187",
        legend_title: "범례", legend_rows: &[], north_label: "N", map_center_xy: [0.0, 0.0],
        rings: &[], labels: &[], map_jpeg: None, map_jpeg_px: [0, 0],
        legend_spec: Some(&spec), coord_callouts: &[],
    };
    let pdf = render_vector_sheet_pdf_styled(&doc, &[]).expect("wrapped legend PDF");
    let text = extracted_text(&pdf);
    assert!(text.contains(long_site), "wrapped PDF legend must preserve full text + spaces: {text}");
}
