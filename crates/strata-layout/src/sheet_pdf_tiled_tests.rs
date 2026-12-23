//! Multi-page tiled vector PDF tests — ported from `target/cpp-ref/tests/test_tile_print.cpp:71-147, 258-302`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicBool, Ordering};

use crate::sheet_composer::{DrawingSheet, SheetOrientation, SheetPaperSize};
use crate::sheet_pdf_export::mm_to_pdf_points;
use crate::sheet_pdf_tiled::{
    format_scale_label, render_tiled_vector_sheet_pdf, render_tiled_vector_sheet_pdf_with_cancel,
    TiledPdfPage, TiledPdfPlan,
};
use crate::sheet_pdf_vector::{extracted_text, SheetVectorRing, VectorSheetPdf};

fn pt(mm: f64) -> String {
    format!("{:.2}", mm_to_pdf_points(mm))
}

fn media_boxes(pdf: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(pdf);
    let mut out = Vec::new();
    let mut rest = text.as_ref();
    while let Some(at) = rest.find("/MediaBox [0 0 ") {
        let tail = &rest[at..];
        let end = tail.find(']').unwrap();
        out.push(tail[..=end].to_owned());
        rest = &tail[end + 1..];
    }
    out
}

fn a0_a3_pages() -> Vec<TiledPdfPage> {
    // A3 portrait 297×420, 5mm margins, 6mm label band -> content 287×404, 10mm overlap -> 3×3.
    let mut pages = Vec::new();
    for row in 0..3 {
        for col in 0..3 {
            pages.push(TiledPdfPage {
                source_mm: [f64::from(col) * 277.0, f64::from(row) * 394.0, 287.0, 404.0],
                target_mm: [5.0, 5.0, 287.0, 404.0],
                row,
                col,
            });
        }
    }
    pages
}

fn sample_doc<'a>(
    sheet: &'a DrawingSheet,
    lines: &'a [String],
    legend: &'a [String],
    rings: &'a [SheetVectorRing],
) -> VectorSheetPdf<'a> {
    VectorSheetPdf {
        sheet,
        title: "유구배치도",
        lines,
        scale_label: "축척 1 : 5000",
        crs_label: "동부원점(GRS80) · EPSG:5187",
        legend_title: "범례",
        legend_rows: legend,
        north_label: "N",
        map_center_xy: [200_000.0, 400_000.0],
        rings,
        labels: &[],
        map_jpeg: None, map_jpeg_px: [0, 0], legend_spec: None, coord_callouts: &[],
    }
}

#[test]
fn scale_label_formats_with_commas_as_cpp_tile_print() {
    // target/cpp-ref/tests/test_tile_print.cpp:263-264, 387
    assert_eq!(format_scale_label(2500.0), "1:2,500");
    assert_eq!(format_scale_label(1766.2), "1:1,766");
    assert_eq!(format_scale_label(1200.0), "1:1,200");
    assert_eq!(format_scale_label(500.0), "1:500");
    assert_eq!(format_scale_label(0.0), "");
}

#[test]
fn a0_on_a3_tiled_pdf_has_overview_plus_nine_pages_and_extractable_text() {
    let mut sheet = DrawingSheet::new(SheetPaperSize::A0, SheetOrientation::Portrait);
    sheet.scale_denominator = 5_000;
    let lines = ["도면명   유구배치도".to_owned()];
    let legend = ["조사구역".to_owned()];
    let rings = [SheetVectorRing {
        xy: vec![[200_000.0, 400_000.0], [200_100.0, 400_000.0], [200_100.0, 400_050.0]],
        filled: true,
    }];
    let doc = sample_doc(&sheet, &lines, &legend, &rings);
    let pages = a0_a3_pages();
    let plan = TiledPdfPlan {
        paper_mm: [297.0, 420.0],
        printable_mm: [5.0, 5.0, 287.0, 410.0],
        landscape: false,
        scale: 1.0,
        overlap_mm: 10.0,
        rows: 3,
        cols: 3,
        marks: true,
        overview: true,
        sheet_name: "A3",
        paper_scale_text: "1:5,000",
        pages: &pages,
    };
    let pdf = render_tiled_vector_sheet_pdf(&doc, &plan).expect("tiled vector PDF");
    assert!(pdf.starts_with(b"%PDF-1.4"));
    let boxes = media_boxes(&pdf);
    assert_eq!(boxes.len(), 10, "overview 1 + 9 tiles = 10 pages");
    let expected_a3 = format!("/MediaBox [0 0 {} {}]", pt(297.0), pt(420.0));
    assert!(boxes.iter().all(|b| b == &expected_a3), "every page must be A3 portrait: {boxes:?}");
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("/Count 10"), "Pages /Count must be 10");
    assert!(raw.contains("/Subtype /Form"), "sheet should be embedded as reusable vector Form XObject");
    assert!(!raw.contains("/DCTDecode"), "no raster fallback when no basemap JPEG");
    let text = extracted_text(&pdf);
    assert!(text.contains("유구배치도 — 붙이는 순서"), "missing overview title: {text}");
    assert!(
        text.contains("A3 용지 9장 (세로로 놓고 가로 3장 × 세로 3장) · 붙이면 84.1 × 118.9 cm · 종이 위 축척 1:5,000"),
        "missing overview summary: {text}"
    );
    assert!(text.contains("1. 번호 순서대로 늘어놓습니다. 1번이 왼쪽 위입니다."), "{text}");
    assert!(text.contains("4. 각 장 아래의 확인선을 자로 재어 5 cm면 크기가 맞게 찍힌 것입니다."), "{text}");
    assert!(text.contains("1번 장 (1행 1열) / 전체 9장"), "{text}");
    assert!(text.contains("9번 장 (3행 3열) / 전체 9장"), "{text}");
    assert!(text.contains("5 cm 확인선"), "{text}");
    assert!(text.contains("조사구역"), "sheet vector text must stay extractable: {text}");
}

#[test]
fn adjacent_tiles_overlap_by_exact_overlap_mm_and_clip_outside_drawing() {
    // target/cpp-ref/tests/test_tile_print.cpp:115-147: 400×300 drawing on A4 landscape (297×210, 5mm margins, 10mm overlap) -> 2×2.
    let mut sheet = DrawingSheet::new(SheetPaperSize::A4, SheetOrientation::Landscape);
    sheet.reset_paper_mm(400.0, 300.0);
    let doc = sample_doc(&sheet, &[], &[], &[]);
    let pages = [
        TiledPdfPage { source_mm: [0.0, 0.0, 287.0, 200.0], target_mm: [5.0, 5.0, 287.0, 200.0], row: 0, col: 0 },
        TiledPdfPage { source_mm: [277.0, 0.0, 287.0, 200.0], target_mm: [5.0, 5.0, 287.0, 200.0], row: 0, col: 1 },
        TiledPdfPage { source_mm: [0.0, 190.0, 287.0, 200.0], target_mm: [5.0, 5.0, 287.0, 200.0], row: 1, col: 0 },
        TiledPdfPage { source_mm: [277.0, 190.0, 287.0, 200.0], target_mm: [5.0, 5.0, 287.0, 200.0], row: 1, col: 1 },
    ];
    let plan = TiledPdfPlan {
        paper_mm: [297.0, 210.0],
        printable_mm: [5.0, 5.0, 287.0, 200.0],
        landscape: true,
        scale: 1.0,
        overlap_mm: 10.0,
        rows: 2,
        cols: 2,
        marks: false,
        overview: false,
        sheet_name: "A4",
        paper_scale_text: "",
        pages: &pages,
    };
    let pdf = render_tiled_vector_sheet_pdf(&doc, &plan).expect("4-tile PDF");
    let boxes = media_boxes(&pdf);
    assert_eq!(boxes.len(), 4);
    let expected_a4_land = format!("/MediaBox [0 0 {} {}]", pt(297.0), pt(210.0));
    assert!(boxes.iter().all(|b| b == &expected_a4_land));
    let raw = String::from_utf8_lossy(&pdf);
    // Tile 0 shifts x by +(5 - 0) = +5 mm; Tile 1 shifts x by +(5 - 277) = -272 mm (277 mm step = 287 - 10 mm overlap).
    let dx0 = pt(5.0);
    let dx1 = pt(-272.0);
    assert!(raw.contains(&format!("1.000000 0 0 1.000000 {dx0} ")), "tile 0 x-translation missing");
    assert!(raw.contains(&format!("1.000000 0 0 1.000000 {dx1} ")), "tile 1 x-translation (10mm overlap) missing");
    // Last tile (row 1, col 1): visible drawing extent is (400-277)=123 mm × (300-190)=110 mm, clipped at (5, 210-5-110=95).
    let clip_last = format!("{} {} {} {} re W n", pt(5.0), pt(95.0), pt(123.0), pt(110.0));
    assert!(raw.contains(&clip_last), "last tile must clip outside drawing boundary: expected {clip_last}");
    // Marks and overview are off.
    let text = extracted_text(&pdf);
    assert!(!text.contains("붙이는 순서"));
    assert!(!text.contains("5 cm 확인선"));
}

#[test]
fn empty_pages_without_overview_is_rejected() {
    let sheet = DrawingSheet::new(SheetPaperSize::A4, SheetOrientation::Portrait);
    let doc = sample_doc(&sheet, &[], &[], &[]);
    let plan = TiledPdfPlan {
        paper_mm: [210.0, 297.0],
        printable_mm: [5.0, 5.0, 200.0, 287.0],
        landscape: false,
        scale: 1.0,
        overlap_mm: 10.0,
        rows: 0,
        cols: 0,
        marks: false,
        overview: false,
        sheet_name: "A4",
        paper_scale_text: "",
        pages: &[],
    };
    assert!(render_tiled_vector_sheet_pdf(&doc, &plan).is_err());
}

#[test]
fn long_korean_title_and_overview_lines_are_elided_to_fit_before_check_bar() {
    // target/cpp-ref/src/core/TilePrint.cpp:152-177, 199-202, 249-252
    let mut sheet = DrawingSheet::new(SheetPaperSize::A3, SheetOrientation::Portrait);
    sheet.scale_denominator = 5_000;
    let long_title = "경상북도 경주시 월성동 일원 문화유산 발굴조사 전체 유구배치도 및 시굴조사 종합현황도면 제1구역 확장판";
    let doc = VectorSheetPdf {
        sheet: &sheet,
        title: long_title,
        lines: &[],
        scale_label: "축척 1 : 5000",
        crs_label: "동부원점(GRS80) · EPSG:5187",
        legend_title: "범례",
        legend_rows: &[],
        north_label: "N",
        map_center_xy: [200_000.0, 400_000.0],
        rings: &[],
        labels: &[],
        map_jpeg: None, map_jpeg_px: [0, 0], legend_spec: None, coord_callouts: &[],
    };
    // A4 portrait with narrow content width 200mm; 5 cm check bar takes 50mm + 3mm gap on the right.
    let pages = [
        TiledPdfPage { source_mm: [0.0, 0.0, 200.0, 281.0], target_mm: [5.0, 5.0, 200.0, 281.0], row: 0, col: 0 },
        TiledPdfPage { source_mm: [190.0, 0.0, 200.0, 281.0], target_mm: [5.0, 5.0, 200.0, 281.0], row: 0, col: 1 },
    ];
    let plan = TiledPdfPlan {
        paper_mm: [210.0, 297.0],
        printable_mm: [5.0, 5.0, 200.0, 287.0],
        landscape: false,
        scale: 1.0,
        overlap_mm: 10.0,
        rows: 1,
        cols: 2,
        marks: true,
        overview: true,
        sheet_name: "A4",
        paper_scale_text: "1:5,000",
        pages: &pages,
    };
    let pdf = render_tiled_vector_sheet_pdf(&doc, &plan).expect("elided tiled PDF");
    let text = extracted_text(&pdf);
    // Title in the tile band must be elided before the 5 cm check bar; the tail must not appear in band/overview.
    assert!(text.contains('…'), "long title/overview text must be elided with ellipsis: {text}");
    let tail_hits = text.matches("제1구역 확장판").count();
    assert_eq!(tail_hits, 1, "only the sheet Form XObject title should contain the full tail, not overview/tile bands (hits={tail_hits})");

    // Narrow printable width (90 mm) must also elide overview summary and assembly step lines.
    let narrow_plan = TiledPdfPlan {
        paper_mm: [100.0, 200.0],
        printable_mm: [5.0, 5.0, 90.0, 190.0],
        ..plan
    };
    let narrow_pdf = render_tiled_vector_sheet_pdf(&doc, &narrow_plan).expect("narrow elided PDF");
    let narrow_text = extracted_text(&narrow_pdf);
    assert!(!narrow_text.contains("맨 오른쪽 줄과 맨 아래 줄은 그쪽을 자르지 않습니다."), "narrow overview step must be elided: {narrow_text}");
    assert!(narrow_text.contains("2. 각 장의"), "elided step must preserve its prefix: {narrow_text}");
}

#[test]
fn cancel_during_tiled_page_generation_stops_immediately() {
    // target/cpp-ref/tests/test_tile_print.cpp:304-318 (stoppingMidwayEndsTheRun)
    let sheet = DrawingSheet::new(SheetPaperSize::A0, SheetOrientation::Portrait);
    let doc = sample_doc(&sheet, &[], &[], &[]);
    let pages = a0_a3_pages();
    let plan = TiledPdfPlan {
        paper_mm: [297.0, 420.0],
        printable_mm: [5.0, 5.0, 287.0, 410.0],
        landscape: false,
        scale: 1.0,
        overlap_mm: 10.0,
        rows: 3,
        cols: 3,
        marks: true,
        overview: true,
        sheet_name: "A3",
        paper_scale_text: "1:5,000",
        pages: &pages,
    };
    let cancel = AtomicBool::new(false);
    let mut visited = 0usize;
    let res = render_tiled_vector_sheet_pdf_with_cancel(&doc, &plan, Some(&cancel), &mut |done, total| {
        visited = done;
        assert_eq!(total, 10);
        if done >= 1 {
            cancel.store(true, Ordering::Release);
            return false;
        }
        true
    });
    assert!(res.is_err(), "cancellation during page generation must stop and return Err");
    assert_eq!(visited, 1, "must stop right after page 1 without building all 10 pages");
}
