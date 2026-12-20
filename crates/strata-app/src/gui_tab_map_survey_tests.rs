//! PERF-04 tests: revision-based cache reuse/invalidation, viewport bbox culling, and shared local earcut.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{
    self,
    epaint::{Mesh, TessellationOptions, Tessellator},
    Pos2, RawInput, Rect, Shape, Vec2,
};
use strata_canvas2d::viewport::ViewportTransform;
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::{CrsCode, WorkCrs};
use strata_types::schema::DomainLayerKey;

use super::cached_layers;
use crate::app_state::StrataAppState;

fn poly_table(wkts: &[(&str, &str)]) -> SurveyFileTable {
    let mut layer = LayerEditBuffer::new(DomainLayerKey::FeaturePoly);
    for (wkt, kind) in wkts {
        let mut attrs = BTreeMap::new();
        attrs.insert("kind".to_owned(), (*kind).to_owned());
        layer.add_unsaved_feature((*wkt).to_owned(), attrs);
    }
    let baseline = layer.features.to_vec();
    SurveyFileTable {
        table: "feature_poly".to_owned(),
        srs_id: 5186,
        geometry_type: "POLYGON".to_owned(),
        columns: vec![("kind".to_owned(), "TEXT".to_owned())],
        layer,
        baseline,
    }
}

#[test]
fn cached_layers_reuses_arc_until_revision_or_label_view_changes() {
    let ctx = egui::Context::default();
    let mut tables = vec![poly_table(&[(
        "POLYGON ((200000 500000, 200020 500000, 200020 500020, 200000 500020, 200000 500000))",
        "주거지",
    )])];
    let mut views = BTreeMap::new();
    let first = cached_layers(&ctx, &tables, CrsCode::Epsg5186, &views);
    let second = cached_layers(&ctx, &tables, CrsCode::Epsg5186, &views);
    assert!(Arc::ptr_eq(&first, &second), "unchanged tables must reuse cached Arc");

    tables[0].layer.add_unsaved_feature(
        "POLYGON ((200040 500000, 200060 500000, 200060 500020, 200040 500020, 200040 500000))".to_owned(),
        BTreeMap::new(),
    );
    let after_add = cached_layers(&ctx, &tables, CrsCode::Epsg5186, &views);
    assert!(!Arc::ptr_eq(&first, &after_add), "add must invalidate cache");
    assert_eq!(after_add.1[0].features.len(), 2);

    assert!(tables[0].layer.undo());
    let after_undo = cached_layers(&ctx, &tables, CrsCode::Epsg5186, &views);
    assert!(!Arc::ptr_eq(&after_add, &after_undo), "undo must invalidate cache");
    assert_eq!(after_undo.1[0].features.len(), 1);

    views.insert("feature_poly".to_owned(), crate::real_survey::LabelView {
        rule: None, size_tenths: Some(110), color_rgb: Some([153, 27, 27]), halo: Some(false),
    });
    let after_style = cached_layers(&ctx, &tables, CrsCode::Epsg5186, &views);
    assert!(Arc::ptr_eq(&after_undo, &after_style), "size/color/halo edits must reuse cached Arc");

    views.insert("feature_poly".to_owned(), crate::real_survey::LabelView {
        rule: Some(crate::survey_style::LabelRule::Field("kind".to_owned())), size_tenths: Some(110), ..Default::default()
    });
    let after_rule = cached_layers(&ctx, &tables, CrsCode::Epsg5186, &views);
    assert!(!Arc::ptr_eq(&after_style, &after_rule), "label rule change must invalidate cache");
}

fn is_beveled_closed_outline(shape: &Shape) -> bool {
    match shape {
        Shape::Path(path) => {
            !path.closed && path.points.len() >= 5 && path.points.first() == path.points.last()
        }
        Shape::Vec(parts) => {
            !parts.is_empty()
                && parts
                    .iter()
                    .all(|part| matches!(part, Shape::Path(path) if !path.closed && path.points.len() >= 2))
        }
        _ => false,
    }
}

#[test]
fn viewport_bbox_culling_skips_offscreen_features_and_keeps_visible_ones() {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    // One polygon inside the viewport around (200_000, 500_000), one 50 km away.
    let inside = "POLYGON ((200000 500000, 200020 500000, 200020 500020, 200000 500020, 200000 500000))";
    let outside = "POLYGON ((250000 550000, 250020 550000, 250020 550020, 250000 550020, 250000 550000))";
    app.survey_tables.push(poly_table(&[(inside, "주거지"), (outside, "수혈")]));
    app.home_map.real_survey.layer_visible.insert("유구(면)".to_owned(), true);
    app.home_map.real_survey.label_visible.insert("유구(면)".to_owned(), false);

    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
    let vp = ViewportTransform::new([200_010.0, 500_010.0], 0.5, [400.0, 300.0]);
    let ctx = egui::Context::default();
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            app.paint_survey_tables_in(ctx, &ui.painter_at(rect), rect, &vp, 1.0);
        }));
    }); out.textures_delta.clear();
    assert!(
        !out.shapes.iter().any(|s| matches!(&s.shape, Shape::Path(path) if path.closed)),
        "survey polygon outlines must not emit epaint closed_line shapes"
    );
    let closed_paths = out
        .shapes
        .iter()
        .filter(|s| is_beveled_closed_outline(&s.shape))
        .count();
    assert_eq!(closed_paths, 1, "off-screen polygon must be culled before emitting shapes");
}

#[test]
fn acute_survey_polygon_emits_open_beveled_outline_without_miter_spike() {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    // Tilted 180 deg backtracking corner in EPSG:5186 inside the viewport.
    let acute = "POLYGON ((200000 500000, 200016 500016, 199968 499968, 200000 500050, 200000 500000))";
    app.survey_tables.push(poly_table(&[(acute, "주거지")]));
    app.home_map.real_survey.layer_visible.insert("유구(면)".to_owned(), true);
    app.home_map.real_survey.label_visible.insert("유구(면)".to_owned(), false);

    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
    let vp = ViewportTransform::new([200_000.0, 500_000.0], 1.0, [400.0, 300.0]);
    let ctx = egui::Context::default();
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            app.paint_survey_tables_in(ctx, &ui.painter_at(rect), rect, &vp, 1.0);
        }));
    }); out.textures_delta.clear();
    assert!(
        !out.shapes.iter().any(|s| matches!(&s.shape, Shape::Path(path) if path.closed)),
        "acute survey polygon must not use epaint closed_line"
    );
    let outlines: Vec<Shape> = out
        .shapes
        .into_iter()
        .map(|s| s.shape)
        .filter(is_beveled_closed_outline)
        .collect();
    assert_eq!(outlines.len(), 1, "expected one beveled polygon outline");

    let mut tess = Tessellator::new(1.0, TessellationOptions::default(), [1, 1], Vec::new());
    let mut mesh = Mesh::default();
    tess.tessellate_shape(outlines[0].clone(), &mut mesh);
    assert!(!mesh.indices.is_empty());
    // At 1 m/px around (200_000, 500_000) centered in 400x300, the 82x82 px polygon sits well inside rect.
    let expected_bbox = Rect::from_points(&[
        super::w2s(rect, &vp, [200_000.0, 500_000.0]),
        super::w2s(rect, &vp, [200_016.0, 500_016.0]),
        super::w2s(rect, &vp, [199_968.0, 499_968.0]),
        super::w2s(rect, &vp, [200_000.0, 500_050.0]),
    ])
    .expand(6.0);
    for v in &mesh.vertices {
        assert!(v.pos.is_finite() && expected_bbox.contains(v.pos), "spiked vertex {:?}", v.pos);
    }
}

#[test]
fn local_earcut_preserves_large_epsg5186_precision_and_shares_fill_and_hatch_mesh() {
    use crate::survey_paint_layers::cache::triangulate_local;

    // EPSG:5186 polygon with hole and sub-metre detail at (200_000, 500_000).
    let outer = vec![
        [200_000.125, 500_000.375],
        [200_010.125, 500_000.375],
        [200_010.125, 500_010.375],
        [200_000.125, 500_010.375],
        [200_000.125, 500_000.375],
    ];
    let hole = vec![
        [200_003.125, 500_003.375],
        [200_003.125, 500_006.375],
        [200_006.125, 500_006.375],
        [200_006.125, 500_003.375],
        [200_003.125, 500_003.375],
    ];
    let tri = triangulate_local(&[outer, hole]).expect("valid polygon with hole");
    assert_eq!(tri.origin, [200_000.125, 500_000.375]);
    assert!(tri.local_vertices.iter().all(|v| v[0].abs() <= 10.0 + 1e-9 && v[1].abs() <= 10.0 + 1e-9));
    assert!(!tri.indices.is_empty() && tri.indices.len().is_multiple_of(3));
    // Degenerate and non-finite inputs safely return None.
    assert!(triangulate_local(&[]).is_none());
    assert!(triangulate_local(&[vec![[f64::NAN, 0.0], [1.0, 0.0], [1.0, 1.0]]]).is_none());

    // Hatched feature (수혈 -> Pattern::Bdiagonal, 삼국 -> #ABA571 fill in Preset mode) emits fill + hatch sharing cached indices.
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    let wkt = "POLYGON ((200000.125 500000.375, 200010.125 500000.375, 200010.125 500010.375, 200000.125 500010.375, 200000.125 500000.375), (200003.125 500003.375, 200003.125 500006.375, 200006.125 500006.375, 200006.125 500003.375, 200003.125 500003.375))";
    let mut tbl = poly_table(&[(wkt, "수혈")]);
    tbl.columns.push(("period".to_owned(), "TEXT".to_owned()));
    tbl.layer.features[0].attributes.insert("period".to_owned(), "삼국".to_owned());
    app.survey_tables.push(tbl);
    app.home_map.real_survey.layer_visible.insert("유구(면)".to_owned(), true);
    app.home_map.real_survey.label_visible.insert("유구(면)".to_owned(), false);
    let mut style = crate::survey_paint_layers::base_style_for_table("feature_poly");
    style.mode = crate::feature_style::StyleMode::Preset;
    app.home_map.real_survey.layer_styles.insert("feature_poly".to_owned(), style);

    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
    let vp = ViewportTransform::new([200_005.125, 500_005.375], 0.05, [400.0, 300.0]);
    let ctx = egui::Context::default();
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            app.paint_survey_tables_in(ctx, &ui.painter_at(rect), rect, &vp, 1.0);
        }));
    }); out.textures_delta.clear();
    let meshes: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Mesh(m) => Some(m),
            _ => None,
        })
        .collect();
    assert_eq!(meshes.len(), 2, "expected 1 fill mesh + 1 hatch mesh");
    assert_eq!(meshes[0].indices, meshes[1].indices, "fill and hatch must share identical cached earcut indices");
    assert_eq!(meshes[0].vertices.len(), meshes[1].vertices.len());
    for (a, b) in meshes[0].vertices.iter().zip(&meshes[1].vertices) {
        assert!((a.pos - b.pos).length() < 1e-5, "fill and hatch vertices must match: {:?} vs {:?}", a.pos, b.pos);
    }
}

#[test]
fn per_layer_label_view_color_and_halo_render_independently() {
    use eframe::egui::Color32;
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);

    let mut fp = poly_table(&[("POLYGON ((200000 500000, 200020 500000, 200020 500020, 200000 500020, 200000 500000))", "주거지")]);
    fp.columns.push(("feature_no".to_owned(), "TEXT".to_owned()));
    fp.layer.features[0].attributes.insert("feature_no".to_owned(), "1호".to_owned());
    app.survey_tables.push(fp);
    let mut sa_buf = LayerEditBuffer::new(DomainLayerKey::SurveyArea);
    sa_buf.add_unsaved_feature("POLYGON ((200060 500000, 200080 500000, 200080 500020, 200060 500020, 200060 500000))".to_owned(), BTreeMap::new());
    let sa_base = sa_buf.features.to_vec();
    app.survey_tables.push(SurveyFileTable { table: "survey_area".to_owned(), srs_id: 5186, geometry_type: "POLYGON".to_owned(), columns: vec![("survey_name".to_owned(), "TEXT".to_owned())], layer: sa_buf, baseline: sa_base });
    for name in ["유구_면", "조사구역"] {
        app.home_map.real_survey.layer_visible.insert(name.to_owned(), true);
        app.home_map.real_survey.label_visible.insert(name.to_owned(), true);
    }
    let red = [153_u8, 27, 27];
    app.home_map.real_survey.label_views.insert("feature_poly".to_owned(), crate::real_survey::LabelView {
        rule: Some(crate::survey_style::LabelRule::Field("feature_no".to_owned())), size_tenths: Some(140), color_rgb: Some(red), halo: Some(false),
    });

    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 300.0));
    let vp = ViewportTransform::new([200_040.0, 500_010.0], 0.25, [600.0, 300.0]);
    let run = |app: &StrataAppState| -> Vec<(String, Option<Color32>, f32)> {
        let ctx = egui::Context::default();
        let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_survey_tables_in(ctx, &ui.painter_at(rect), rect, &vp, 1.0)));
        }); out.textures_delta.clear();
        out.shapes.into_iter().filter_map(|s| match s.shape {
            Shape::Text(t) => Some((t.galley.text().to_owned(), t.override_text_color, t.galley.job.sections[0].format.font_id.size)),
            _ => None,
        }).collect()
    };

    let shapes = run(&app);
    let fp_shapes: Vec<_> = shapes.iter().filter(|(t, ..)| t == "1호").collect();
    let sa_shapes: Vec<_> = shapes.iter().filter(|(t, ..)| t == "400.00 ㎡").collect();
    assert_eq!(fp_shapes.len(), 1, "halo=false must emit only 1 body TextShape, got {fp_shapes:?}");
    assert_eq!(fp_shapes[0].1, Some(Color32::from_rgb(red[0], red[1], red[2])));
    assert!((fp_shapes[0].2 - crate::survey_style::label_font_size_points(14.0)).abs() < 0.01);
    assert_eq!(sa_shapes.len(), 9, "default survey_area must emit 8 halo + 1 body shapes");
    let sa_body = sa_shapes.last().expect("survey_area body shape");
    assert_eq!(sa_body.1, Some(Color32::from_rgb(15, 23, 42)));
    assert!((sa_body.2 - crate::survey_style::label_font_size_points(8.0)).abs() < 0.01);

    let view = app.home_map.real_survey.label_views.get_mut("feature_poly").expect("feature_poly label view");
    (view.halo, view.size_tenths) = (Some(true), Some(200));
    let shapes_on = run(&app);
    let fp_on: Vec<_> = shapes_on.iter().filter(|(t, ..)| t == "1호").collect();
    assert_eq!(fp_on.len(), 9, "halo=true must emit 8 halo + 1 red body shape");
    let fp_body = fp_on.last().expect("feature_poly body shape");
    assert_eq!(fp_body.1, Some(Color32::from_rgb(red[0], red[1], red[2])));
    assert!((fp_body.2 - crate::survey_style::label_font_size_points(20.0)).abs() < 0.01);
    let halo_col = Some(super::rgba(crate::survey_style::LABEL_HALO_RGBA));
    let last_halo = shapes_on.iter().rposition(|(_, c, _)| *c == halo_col).expect("halo shapes");
    let first_body = shapes_on.iter().position(|(_, c, _)| *c != halo_col).expect("body shapes");
    assert!(last_halo < first_body, "all halos must render before all body ink shapes");
}
