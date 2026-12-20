//! TDD regression tests for P2 #5 (non-finite brightness/tint guard & positive brightness tile-only overlay).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Color32, ColorImage, Pos2, RawInput, Rect, Vec2};
use strata_net::tile_fetcher::BasemapSource;
use strata_types::crs::WorkCrs;

use crate::app_state::StrataAppState;
use crate::basemap_mesh::screen_tile_range;
use crate::basemap_paint::{tm_params_for, TileView};
use crate::basemap_tiles::{basemap_zoom_for, TileKind};

#[test]
fn rail_brightness_and_tint_reject_non_finite() {
    let mut app = StrataAppState::new_startup();
    app.left_layers.apply_default_basemaps();
    app.is_dirty = false;
    let before_global = app.home_map.real_survey.layer_brightness;
    let before_base = app.home_map.basemap_brightness;

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        app.apply_rail_brightness("위성지도 (VWorld)", bad);
        assert!(!app.is_dirty, "non-finite brightness must not dirty state");
        assert!(app.home_map.real_survey.layer_brightness.is_finite());
        assert_eq!(app.home_map.real_survey.layer_brightness, before_global);
        assert_eq!(app.home_map.basemap_brightness, before_base);
        let entry = app
            .left_layers
            .entries
            .iter()
            .find(|e| e.layer_key == "vworld_satellite")
            .unwrap();
        assert!(entry.brightness.is_finite() && entry.brightness == 0.0);
    }

    assert_eq!(StrataAppState::basemap_tile_tint(f32::NAN, 0.0), Color32::WHITE);
    assert_eq!(StrataAppState::basemap_tile_tint(1.0, f32::NAN), Color32::WHITE);
    assert_eq!(StrataAppState::basemap_tile_tint(f32::INFINITY, f32::NEG_INFINITY), Color32::WHITE);
}

fn collect_shapes(shape: &egui::Shape, rects: &mut Vec<(Rect, Color32)>, meshes: &mut Vec<(egui::TextureId, Rect, Color32)>) {
    match shape {
        egui::Shape::Rect(r) => rects.push((r.rect, r.fill)),
        egui::Shape::Mesh(m) if !m.vertices.is_empty() => {
            let pts: Vec<Pos2> = m.vertices.iter().map(|v| v.pos).collect();
            meshes.push((m.texture_id, Rect::from_points(&pts), m.vertices[0].color));
        }
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_shapes(s, rects, meshes)),
        _ => {}
    }
}

/// Positive brightness white lift must only paint over actual painted tile geometry,
/// never over unloaded viewport margins via a full-viewport `rect_filled(rect, ...)`.
#[test]
fn basemap_positive_brightness_overlay_only_covers_painted_tiles() {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.left_layers.apply_default_basemaps();
    app.home_map.active_basemap = BasemapSource::VworldSatellite;
    app.home_map.viewport.center_xy = [200_000.0, 450_000.0];
    app.home_map.viewport.meters_per_pixel = 1.0;
    app.apply_rail_brightness("위성지도 (VWorld)", 0.75); // signed brightness = +0.5

    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0));
    let ctx = egui::Context::default();
    let z = basemap_zoom_for(app.home_map.viewport.meters_per_pixel, rect);
    let view = TileView::from_viewport(&app.home_map.viewport, rect, app.work_crs);
    let params = tm_params_for(app.work_crs).unwrap();
    let (x0, y0, x1, y1) = screen_tile_range(&view, &params, rect, z).unwrap();
    assert!(x1 > x0 || y1 > y0, "viewport must span multiple tiles so margins stay unloaded");

    // Preload ONLY one single tile (x0, y0) so the rest of the viewport is unloaded margin.
    let tex = ctx.load_texture("one_tile", ColorImage::filled([4, 4], Color32::GRAY), egui::TextureOptions::LINEAR);
    app.basemap_textures.insert((TileKind::Satellite, z, x0, y0), tex);

    let mut out = ctx.run_pass(
        RawInput { screen_rect: Some(rect), time: Some(0.1), ..RawInput::default() },
        |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().frame(egui::Frame::NONE).show(root_ui, |ui| {
                let p = ui.painter_at(rect);
                app.paint_basemap_layer_with(ctx, &p, rect, |_k, _key, _z, _x, _y| move || None);
            }));
        },
    ); out.textures_delta.clear();
    assert_eq!(app.basemap_tiles_painted, 1, "exactly one tile should be painted");

    let (mut rects, mut meshes) = (Vec::new(), Vec::new());
    for cs in &out.shapes {
        collect_shapes(&cs.shape, &mut rects, &mut meshes);
    }
    let full_white_rect = rects.iter().any(|(r, fill)| {
        fill.r() == fill.g()
            && fill.g() == fill.b()
            && fill.a() > 0
            && (r.width() - rect.width()).abs() < 1.0
            && (r.height() - rect.height()).abs() < 1.0
    });
    assert!(!full_white_rect, "positive brightness must not paint a full-viewport white overlay rect: {rects:?}");

    let tile_lift_mesh = meshes.iter().find(|(tex_id, bounds, color)| {
        *tex_id == egui::TextureId::default()
            && color.a() > 0
            && bounds.width() < rect.width() * 0.9
            && bounds.height() < rect.height() * 0.9
    });
    assert!(tile_lift_mesh.is_some(), "expected white-lift overlay mesh scoped to the painted tile only; meshes={meshes:?}");
}
