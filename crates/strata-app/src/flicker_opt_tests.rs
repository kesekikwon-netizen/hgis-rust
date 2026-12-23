//! Regression tests for pan/zoom/drag flicker & UI-thread stall optimizations (Stages 1-4).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use eframe::egui::{self, Color32, Pos2, RawInput, Rect, Shape, Vec2};
use strata_canvas2d::viewport::ViewportTransform;
use strata_engine::Transformer;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;

use crate::app_state::picture_layers::outer_minus_inner_strips;
use crate::app_state::StrataAppState;
use crate::basemap_cadastral::{cadastral_image_ground_mpp, cadastral_zoom_with_hysteresis};
use crate::basemap_mesh::tile_work_points_cached;
use crate::basemap_paint::TileTextureCache;
use crate::basemap_tiles::{korea_grid_point_5179, tile_point_lon_lat, TileGrid, TileKind};
use crate::gui_tab_drawing::gui_tab_drawing_frame::quantize_screen_font_px;
use crate::gui_tab_map::{nice_label_stride, paint_projected_grid, ShellGridConfig};

/// Stage 1: Interactive screen font quantization buckets fractional zoom changes to 0.5 px steps,
/// capping glyph-atlas rasterization churn while preserving non-interactive exact sizing.
#[test]
fn screen_font_quantization_buckets_fractional_zoom_sizes() {
    assert_eq!(quantize_screen_font_px(10.12), 10.0);
    assert_eq!(quantize_screen_font_px(10.26), 10.5);
    assert_eq!(quantize_screen_font_px(24.4), 24.0);
    assert_eq!(quantize_screen_font_px(50.9), 50.0);
    assert_eq!(quantize_screen_font_px(0.5), 1.0);
    assert_eq!(quantize_screen_font_px(120.0), 96.0);
}

/// Stage 3: PROJ tile mesh cache hits return the exact same `Arc` buffer with `0.0 m` error vs
/// direct PROJ `Transformer` for both WebMercator (EPSG:4326 -> 5187) and Korea5179 (5179 -> 5187).
#[test]
fn tile_work_mesh_cache_hits_with_zero_proj_error() {
    let tr_wm = Transformer::new(4326, 5187).expect("PROJ 4326->5187");
    let tile = (15_u8, 28_112_u32, 12_880_u32);
    let a = tile_work_points_cached(TileGrid::WebMercator, 5187, &tr_wm, tile, 4).expect("wm miss");
    let b = tile_work_points_cached(TileGrid::WebMercator, 5187, &tr_wm, tile, 4).expect("wm hit");
    assert!(Arc::ptr_eq(&a, &b), "second lookup must hit thread-local LRU cache");
    assert_eq!(a.len(), 25);
    let (lon0, lat0) = tile_point_lon_lat(tile.0, f64::from(tile.1), f64::from(tile.2));
    let exact0 = tr_wm.transform([lon0, lat0]).expect("direct PROJ");
    // Derivation: cached vertices come verbatim from the same PROJ Transformer; tolerance = 0.0 m.
    assert_eq!(a[0], exact0);

    let tr_k = Transformer::new(5179, 5187).expect("PROJ 5179->5187");
    let ktile = (10_u8, 600_u32, 400_u32);
    let ka = tile_work_points_cached(TileGrid::Korea5179, 5187, &tr_k, ktile, 4).expect("k5179 miss");
    let kb = tile_work_points_cached(TileGrid::Korea5179, 5187, &tr_k, ktile, 4).expect("k5179 hit");
    assert!(Arc::ptr_eq(&ka, &kb));
    let ksrc0 = korea_grid_point_5179(ktile.0, f64::from(ktile.1), f64::from(ktile.2)).expect("5179 corner");
    assert_eq!(ka[0], tr_k.transform(ksrc0).expect("direct PROJ 5179"));
}

/// Stage 3: Per-kind LRU eviction isolates Satellite/Base from reference tile layers (`OldMap`/`Terrain`)
/// and evicts oldest unused tiles first while preserving currently visible keys.
#[test]
fn tile_texture_cache_lru_isolates_kinds_and_evicts_oldest() {
    let ctx = egui::Context::default();
    let img = egui::ColorImage::filled([2, 2], Color32::WHITE);
    let mut cache = TileTextureCache::default();
    let k_old = (TileKind::Satellite, 16, 1, 1);
    let k_mid = (TileKind::Satellite, 16, 2, 1);
    let k_new = (TileKind::Base, 16, 3, 1);
    let k_ref1 = (TileKind::Daedongyeojido, 12, 10, 10);
    let k_ref2 = (TileKind::Terrain, 12, 11, 11);
    for k in [k_old, k_mid, k_new, k_ref1, k_ref2] {
        cache.insert(k, ctx.load_texture("t", img.clone(), egui::TextureOptions::NEAREST));
    }
    // Touch k_old so k_mid becomes the oldest Satellite/Base entry.
    let used = HashSet::from([k_old]);
    cache.touch_used(&used);
    cache.evict_kinds_lru(&[TileKind::Satellite, TileKind::Base], &used, 2);
    assert!(cache.get(&k_old).is_some(), "used Satellite tile must stay");
    assert!(cache.get(&k_new).is_some(), "newest unused Base tile must stay under limit=2");
    assert!(cache.get(&k_mid).is_none(), "oldest unused Satellite tile must be evicted");
    assert!(cache.get(&k_ref1).is_some() && cache.get(&k_ref2).is_some(), "reference kinds must never be evicted by basemap cap");
}

/// Stage 3: Cadastral zoom hysteresis holds `prev_z` across Korea's N-S latitude range (33N..39N)
/// at constant `meters_per_pixel` so pure N/S panning never flips zoom level.
#[test]
fn cadastral_zoom_hysteresis_holds_across_korea_latitude_pan() {
    let mpp_half = cadastral_image_ground_mpp(18, 36.0) * 2.0_f64.powf(0.49);
    let mut prev = Some(18_u8);
    for lat in [33.2, 34.5, 35.8, 37.5, 38.6] {
        let z = cadastral_zoom_with_hysteresis(mpp_half, lat, prev);
        assert_eq!(z, Some(18), "N/S pan to lat={lat} must not flip cadastral z=18");
        prev = z;
    }
    // Deliberate zoom-out by 1 full octave (> 0.62 deadband) switches cleanly to z=17.
    let zoomed_out = cadastral_zoom_with_hysteresis(cadastral_image_ground_mpp(17, 36.0), 36.0, prev);
    assert_eq!(zoomed_out, Some(17));
}

/// Stage 3: Disjoint source-pixel 4-strip decomposition `outer \ inner` covers the exact complement
/// area with zero overlap and valid `[0, 1]` UV rectangles.
#[test]
fn outer_minus_inner_strips_partitions_exact_disjoint_complement() {
    let outer = [10, 20, 100, 80];
    let inner = [30, 35, 40, 30];
    let strips = outer_minus_inner_strips(outer, inner);
    assert_eq!(strips.len(), 4);
    let area: usize = strips.iter().map(|(w, _)| w[2] * w[3]).sum();
    assert_eq!(area, 100 * 80 - 40 * 30, "strips must cover exact complement area");
    for (i, (a, uv)) in strips.iter().enumerate() {
        assert!(uv.min.x >= 0.0 && uv.min.y >= 0.0 && uv.max.x <= 1.0 && uv.max.y <= 1.0);
        // Must not overlap `inner` or any other strip.
        let overlaps = |p: [usize; 4], q: [usize; 4]| {
            p[0] < q[0] + q[2] && p[0] + p[2] > q[0] && p[1] < q[1] + q[3] && p[1] + p[3] > q[1]
        };
        assert!(!overlaps(*a, inner), "strip must not overlap inner crop");
        for (j, (b, _)) in strips.iter().enumerate() {
            if i != j {
                assert!(!overlaps(*a, *b), "strips must be pairwise disjoint");
            }
        }
    }
}

/// Stage 4: World-modulo projected grid labels emit multiple Y-axis labels (fixing the negative-delta
/// bug) and keep the exact same world coordinates labelled across arbitrary sub-step pans.
#[test]
fn projected_grid_labels_are_pan_invariant_and_show_multiple_y_labels() {
    assert_eq!(nice_label_stride(100.0, 60.0), 1);
    assert_eq!(nice_label_stride(25.0, 60.0), 5);
    assert_eq!(nice_label_stride(12.0, 60.0), 5);
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
    let cfg = ShellGridConfig { step_m: 10.0, ..ShellGridConfig::default() };
    let labels_at = |cx: f64, cy: f64| -> (HashSet<String>, usize) {
        let vp = ViewportTransform::new([cx, cy], 0.25, [400.0, 300.0]);
        let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            paint_projected_grid(&p, rect, &vp, &cfg, [0.0, 0.0], false, true);
        });
        out.textures_delta.clear();
        let mut texts = HashSet::new();
        let mut left_count = 0_usize;
        for s in &out.shapes {
            if let Shape::Text(t) = &s.shape {
                texts.insert(t.galley.text().to_owned());
                if t.pos.x < 40.0 {
                    left_count += 1;
                }
            }
        }
        (texts, left_count)
    };
    let (a, y_a) = labels_at(200_050.0, 500_050.0);
    let (b, y_b) = labels_at(200_053.7, 500_054.2);
    assert!(y_a >= 3 && y_b >= 3, "must draw multiple Y labels along left band, got {y_a} and {y_b}");
    // Any coordinate inside the common interior must keep its label across fractional-step pan.
    assert!(a.contains("200040 m") && b.contains("200040 m"));
    assert!(a.contains("500040 m") && b.contains("500040 m"));
}

/// Stage 4: World-anchored polygon hatch UVs translate rigidly with terrain on pan (fractional UV
/// delta <= 1e-3 across an arbitrary fractional-pixel pan, proving zero hatch swimming).
#[test]
fn polygon_hatch_uv_is_invariant_under_map_pan() {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    let wkt = "POLYGON ((200000 500000, 200010 500000, 200010 500010, 200000 500010, 200000 500000))";
    let mut buf = strata_storage::edit_buffer::LayerEditBuffer::new(DomainLayerKey::FeaturePoly);
    let mut attrs = std::collections::BTreeMap::new();
    attrs.insert("kind".to_owned(), "수혈".to_owned());
    attrs.insert("period".to_owned(), "삼국".to_owned());
    buf.add_unsaved_feature(wkt.to_owned(), attrs);
    let base = buf.features.to_vec();
    app.survey_tables.push(strata_storage::survey_gpkg_read::SurveyFileTable {
        table: "feature_poly".to_owned(),
        srs_id: 5186,
        geometry_type: "POLYGON".to_owned(),
        columns: vec![("kind".to_owned(), "TEXT".to_owned()), ("period".to_owned(), "TEXT".to_owned())],
        layer: buf,
        baseline: base,
    });
    app.home_map.real_survey.layer_visible.insert("유구(면)".to_owned(), true);
    app.home_map.real_survey.label_visible.insert("유구(면)".to_owned(), false);
    let mut style = crate::survey_paint_layers::base_style_for_table("feature_poly");
    style.mode = crate::feature_style::StyleMode::Preset;
    app.home_map.real_survey.layer_styles.insert("feature_poly".to_owned(), style);

    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
    let hatch_uvs = |center: [f64; 2]| -> Vec<Pos2> {
        let vp = ViewportTransform::new(center, 0.05, [400.0, 300.0]);
        let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
            ctx.root_ui(|r| egui::CentralPanel::default().show(r, |ui| {
                app.paint_survey_tables_in(ctx, &ui.painter_at(rect), rect, &vp, 1.0);
            }));
        });
        out.textures_delta.clear();
        let meshes: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape { Shape::Mesh(m) => Some(m), _ => None }).collect();
        assert_eq!(meshes.len(), 2, "fill + hatch mesh");
        meshes[1].vertices.iter().map(|v| v.uv).collect()
    };
    let uv0 = hatch_uvs([200_005.0, 500_005.0]);
    let uv1 = hatch_uvs([200_006.37, 500_003.81]);
    assert_eq!(uv0.len(), uv1.len());
    for (a, b) in uv0.iter().zip(&uv1) {
        let dx = (b.x - a.x).rem_euclid(1.0);
        let dy = (b.y - a.y).rem_euclid(1.0);
        // Tolerance 1e-3 UV (~0.007 px on 1.8 mm tile): accounts for f32 vertex rounding only.
        assert!(dx.min(1.0 - dx) < 1e-3, "hatch U drifted on pan: {a:?} vs {b:?}");
        assert!(dy.min(1.0 - dy) < 1e-3, "hatch V drifted on pan: {a:?} vs {b:?}");
    }
}

/// Stage 4: Zero-stat `layer_row_label_caption` matches `layer_menu_input` for every row in demo.gpkg.
#[test]
fn zero_stat_row_caption_matches_full_layer_menu_input() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("demo.gpkg");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"), &path).expect("copy");
    let mut app = StrataAppState::new_startup();
    app.open_survey_gpkg(&path);
    for e in &app.left_layers.entries {
        let full = app.layer_menu_input(&e.layer_key).filter(|i| i.has_labeling).map(|i| i.label.caption);
        let fast = app.layer_row_label_caption(&e.layer_key);
        assert_eq!(fast, full, "mismatch for layer_key={}", e.layer_key);
    }
}
