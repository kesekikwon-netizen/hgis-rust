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
