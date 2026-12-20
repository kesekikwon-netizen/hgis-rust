//! S3-15a TDD tests for `sheet_pdf_source.rs`: paper-mm point marker scaling across scales.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use strata_storage::gpkg::GpkgRepository;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;

use crate::app_state::StrataAppState;

fn app_with_control_point(dir: &std::path::Path, xy: [f64; 2]) -> StrataAppState {
    let gpkg = dir.join("pts.gpkg");
    GpkgRepository::create_new_survey(&gpkg, WorkCrs::Epsg5187).expect("gpkg");
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("점시험", &gpkg, WorkCrs::Epsg5187);
    app.left_layers.ensure_domain_layer(DomainLayerKey::ControlPoints);
    if let Some(table) = app.survey_tables.iter_mut().find(|t| t.table == "control_points") {
        let mut attrs = std::collections::BTreeMap::new();
        attrs.insert("point_id".to_owned(), "CP-1".to_owned());
        table
            .layer
            .add_unsaved_feature(format!("POINT ({} {})", xy[0], xy[1]), attrs);
    }
    app.drawing.sheet_center = Some(xy);
    app
}

fn cross_span_mm(app: &mut StrataAppState, scale_denom: u32) -> (f64, f64) {
    app.drawing.sheet.scale_denominator = scale_denom;
    let inputs = app.sheet_pdf_inputs();
    // Control point cross emits two 2-point unfilled segments (horizontal and vertical).
    assert_eq!(inputs.rings.len(), 2, "expected 2 cross segments, got {:?}", inputs.rings);
    let horiz = &inputs.rings[0].xy;
    let vert = &inputs.rings[1].xy;
    let p0 = inputs.sheet.world_to_sheet_mm(inputs.center, horiz[0]);
    let p1 = inputs.sheet.world_to_sheet_mm(inputs.center, horiz[1]);
    let q0 = inputs.sheet.world_to_sheet_mm(inputs.center, vert[0]);
    let q1 = inputs.sheet.world_to_sheet_mm(inputs.center, vert[1]);
    ((p1[0] - p0[0]).abs(), (q1[1] - q0[1]).abs())
}

/// P0-2: `PaintPart::Point(xy)` cross size must scale linearly with `scale_denominator` so paper
/// size matches `DomainStyle::marker_size_mm` (`control_points` = 4.0 mm) within `< 0.05 mm`
/// across 1:100, 1:1,000, and 1:25,000 (instead of hardcoded `±1.0 m`).
#[test]
fn point_marker_paper_mm_size_is_scale_invariant_within_0_05_mm() {
    let dir = tempfile::tempdir().expect("temp");
    // Work CRS EPSG:5187 metres.
    let mut app = app_with_control_point(dir.path(), [200_000.0, 400_000.0]);
    let expected_mm = f64::from(crate::survey_style::domain_style_for_key("control_points").marker_size_mm);

    let (w_100, h_100) = cross_span_mm(&mut app, 100);
    let (w_1k, h_1k) = cross_span_mm(&mut app, 1_000);
    let (w_25k, h_25k) = cross_span_mm(&mut app, 25_000);

    // Tolerance 0.05 mm (well below 0.1 mm cartographic line width; exact arithmetic is < 1e-9 mm).
    assert!(
        (w_1k - w_25k).abs() < 0.05 && (h_1k - h_25k).abs() < 0.05,
        "1:1,000 ({w_1k:.4}x{h_1k:.4} mm) vs 1:25,000 ({w_25k:.4}x{h_25k:.4} mm) must match within 0.05 mm"
    );
    assert!(
        (w_1k - expected_mm).abs() < 0.05 && (h_1k - expected_mm).abs() < 0.05,
        "1:1,000 ({w_1k:.4}x{h_1k:.4} mm) must match control_points marker_size_mm={expected_mm}"
    );
    assert!(
        (w_100 - expected_mm).abs() < 0.05 && (h_100 - expected_mm).abs() < 0.05,
        "1:100 ({w_100:.4}x{h_100:.4} mm) must match control_points marker_size_mm={expected_mm}"
    );
}

/// P2: `point_marker_half_m` falls back to 3.5 mm for non-positive/non-finite sizes and stays
/// paper-mm invariant across all UI scale extremes (`1:10..=1:5,000,000`).
#[test]
fn point_marker_half_m_handles_nonpositive_fallback_and_extreme_scales() {
    assert!((super::point_marker_half_m(0.0, 1_000) - 1.75).abs() < 1e-9);
    assert!((super::point_marker_half_m(-3.0, 1_000) - 1.75).abs() < 1e-9);
    assert!((super::point_marker_half_m(f32::NAN, 1_000) - 1.75).abs() < 1e-9);
    // 4.0 mm diameter at 1:10 -> half = 0.02 m; at 1:5,000,000 -> half = 10,000.0 m.
    assert!((super::point_marker_half_m(4.0, 10) - 0.02).abs() < 1e-9);
    assert!((super::point_marker_half_m(4.0, 5_000_000) - 10_000.0).abs() < 1e-6);
}

/// P0-2: `sheet.map_frame` and `standard_chrome().map` (and `sheet_frame_for().map_rect`) must
/// match with 0.00 mm shift across all paper presets so backdrop JPEG and vector PDF align exactly.
#[test]
fn map_frame_and_standard_chrome_have_zero_vertical_shift() {
    use strata_layout::sheet_composer::{DrawingSheet, SheetOrientation, SheetPaperSize};
    for (size, ori) in [
        (SheetPaperSize::A4, SheetOrientation::Portrait),
        (SheetPaperSize::A4, SheetOrientation::Landscape),
        (SheetPaperSize::A3, SheetOrientation::Portrait),
        (SheetPaperSize::A3, SheetOrientation::Landscape),
    ] {
        let sheet = DrawingSheet::new(size, ori);
        let chrome = sheet.standard_chrome();
        assert!(
            (sheet.map_frame.x_mm - chrome.map.x_mm).abs() < 1e-9
                && (sheet.map_frame.y_mm - chrome.map.y_mm).abs() < 1e-9
                && (sheet.map_frame.width_mm - chrome.map.width_mm).abs() < 1e-9
                && (sheet.map_frame.height_mm - chrome.map.height_mm).abs() < 1e-9,
            "{size:?} {ori:?}: map_frame {:?} != chrome.map {:?}",
            sheet.map_frame,
            chrome.map
        );
    }

    // Verify `sheet_frame_for().map_rect` matches `sheet.map_frame` to 0.00 mm and
    // `paint_sheet_backdrop_for_pdf` omits survey vectors and egui legend text.
    let dir = tempfile::tempdir().expect("temp");
    let mut app = app_with_control_point(dir.path(), [200_000.0, 400_000.0]);
    app.home_map.real_survey.survey_rings = vec![vec![
        [199_950.0, 399_950.0],
        [200_050.0, 399_950.0],
        [200_050.0, 400_050.0],
        [199_950.0, 400_050.0],
    ]];
    let paper_mm = [app.drawing.sheet.width_mm, app.drawing.sheet.height_mm];
    let px_per_mm = 2.0_f32;
    let paper = eframe::egui::Rect::from_min_size(
        eframe::egui::Pos2::ZERO,
        eframe::egui::vec2(paper_mm[0] as f32, paper_mm[1] as f32) * px_per_mm,
    );
    let ctx = eframe::egui::Context::default();
    let mut out = ctx.run_pass(
        eframe::egui::RawInput { screen_rect: Some(paper), ..Default::default() },
        |ctx| {
            let f = app.sheet_frame_for(
                paper,
                paper,
                px_per_mm,
                ctx.layer_painter(eframe::egui::LayerId::background()),
                false,
            );
            let expected_y = app.drawing.sheet.map_frame.y_mm as f32 * px_per_mm;
            let expected_h = app.drawing.sheet.map_frame.height_mm as f32 * px_per_mm;
            assert!((f.map_rect.top() - expected_y).abs() < 1e-4, "{:?}", f.map_rect);
            assert!((f.map_rect.height() - expected_h).abs() < 1e-4, "{:?}", f.map_rect);
            app.paint_sheet_backdrop_for_pdf(ctx, paper, px_per_mm);
        },
    ); out.textures_delta.clear();
    let has_legend_text = out.shapes.iter().any(|c| match &c.shape {
        eframe::egui::epaint::Shape::Text(t) => t.galley.text().contains("범례"),
        _ => false,
    });
    assert!(!has_legend_text, "backdrop-only render must exclude egui legend card");
    let has_survey_path = out.shapes.iter().any(|c| matches!(c.shape, eframe::egui::epaint::Shape::Path(_)));
    assert!(!has_survey_path, "backdrop-only render must exclude survey vector paths");
}

/// S3-11: per-layer `layer_styles` stroke/fill/width (paper mm -> PDF pt) and `LabelView::size_tenths`
/// flow cleanly into `SheetPdfInputs` and into the rendered vector PDF stream.
#[test]
fn per_layer_styles_and_label_size_tenths_flow_into_vector_sheet_pdf() {
    use strata_layout::sheet_pdf_export::mm_to_pdf_points;
    use crate::real_survey::LabelView;
    use crate::survey_style::DomainStyle;

    let dir = tempfile::tempdir().expect("temp");
    let gpkg = dir.path().join("styled.gpkg");
    GpkgRepository::create_new_survey(&gpkg, WorkCrs::Epsg5187).expect("gpkg");
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("스타일시험", &gpkg, WorkCrs::Epsg5187);
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    // Work CRS EPSG:5187 metres.
    let center = [200_000.0, 400_000.0];
    if let Some(table) = app.survey_tables.iter_mut().find(|t| t.table == "feature_poly") {
        let mut attrs = std::collections::BTreeMap::new();
        attrs.insert("feature_no".to_owned(), "1호 주거지".to_owned());
        table.layer.add_unsaved_feature(
            "POLYGON ((199990 399990, 200010 399990, 200010 400010, 199990 400010, 199990 399990))".to_owned(),
            attrs,
        );
    }
    app.drawing.sheet_center = Some(center);
    app.drawing.sheet.scale_denominator = 1_000;
    app.home_map.real_survey.layer_styles.insert(
        "feature_poly".to_owned(),
        DomainStyle {
            fill: [0x25, 0x63, 0xEB, 50],
            stroke: [0x25, 0x63, 0xEB, 255],
            stroke_width_mm: 2.4,
            marker_size_mm: 3.5,
            casing: None,
            mode: crate::feature_style::StyleMode::Single,
            dashed: false,
        },
    );
    app.home_map.real_survey.label_views.insert(
        "feature_poly".to_owned(),
        LabelView { size_tenths: Some(115), ..LabelView::default() },
    );
    let inputs = app.sheet_pdf_inputs();
    assert_eq!(inputs.rings.len(), 1);
    assert_eq!(inputs.rings[0].stroke_rgba, Some([0x25, 0x63, 0xEB, 255]));
    assert_eq!(inputs.rings[0].fill_rgba, Some([0x25, 0x63, 0xEB, 50]));
    assert!((inputs.rings[0].stroke_width_pt - mm_to_pdf_points(2.4)).abs() < 1e-6);
    assert_eq!(inputs.labels.len(), 1);
    assert!((inputs.labels[0].size_pt - 11.5).abs() < 1e-6);
    assert_eq!(inputs.labels[0].color_rgb, [15, 23, 42]);
    assert_eq!(inputs.labels[0].halo_rgb, Some([255, 255, 255]));

    let pdf = super::build_vector_pdf(&inputs, None, [0, 0]).expect("vector PDF");
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("/ExtGState << /GS50_255"));
    assert!(raw.contains(&format!("{:.2} w 0.145 0.388 0.922 RG", mm_to_pdf_points(2.4))));
    assert!(raw.contains("/F1 11.5 Tf"));
}
