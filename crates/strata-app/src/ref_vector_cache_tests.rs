//! PERF-10 & PERF-11 tests: LRU eviction of unchecked hidden textures, ViewRestState pan debounce,
//! and independent Map/Drawing texture slots.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;

#[test]
fn unchecked_ref_vectors_stay_in_lru_and_evict_oldest_when_budget_exceeded() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, rect) = map_app();
    let file = topo_file(dir.path());
    app.show_reference_vector_layer("ref_a", "레이어A", spec(file.clone()));
    app.show_reference_vector_layer("ref_b", "레이어B", spec(file));
    let ctx = egui::Context::default();
    assert_eq!(frame(&mut app, &ctx, rect).len(), 2);

    // Budget enough for ~1 hidden picture (1412 * 1112 * 4 ~= 6.28 MB) but not 2.
    app.ref_vectors.set_hidden_budget_bytes(7 * 1024 * 1024);
    // Keep B visible one frame longer so B has a newer last_used tick than A.
    app.home_map.real_survey.layer_visible.insert("레이어A".to_owned(), false);
    assert_eq!(frame(&mut app, &ctx, rect).len(), 1);
    assert!(app.ref_vectors.holds_picture("ref_a"), "A fits within budget alone");

    app.home_map.real_survey.layer_visible.insert("레이어B".to_owned(), false);
    assert!(frame(&mut app, &ctx, rect).is_empty());
    assert!(!app.ref_vectors.holds_picture("ref_a"), "oldest hidden texture A must be evicted first");
    assert!(app.ref_vectors.holds_picture("ref_b"), "newer hidden texture B stays within budget");
}

#[test]
fn ref_vector_view_rest_debounce_blocks_reraster_during_pan_and_dispatches_after_rest() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, rect) = map_app();
    let now = Arc::new(Mutex::new(Instant::now()));
    let clock = {
        let now = Arc::clone(&now);
        Arc::new(move || *now.lock().unwrap())
    };
    app.ref_vectors.enable_rest_debounce_with_clock(clock);
    app.show_reference_vector_layer(KEY, "수치지형도", spec(topo_file(dir.path())));

    let ctx = egui::Context::default();
    assert_eq!(frame(&mut app, &ctx, rect).len(), 1);
    assert_eq!(app.ref_vectors.pictures_made(), 1, "initial picture renders immediately");

    // Pan far outside margin: while settling (< 120ms), keep showing transformed old texture with 0 new rasters.
    *now.lock().unwrap() += Duration::from_millis(10);
    app.home_map.viewport.center_xy = [CENTRE[0] + 900.0, CENTRE[1]];
    assert_eq!(frame(&mut app, &ctx, rect).len(), 1);
    assert_eq!(app.ref_vectors.pictures_made(), 1, "no re-raster on pan frame");

    *now.lock().unwrap() += Duration::from_millis(60);
    assert_eq!(frame(&mut app, &ctx, rect).len(), 1);
    assert_eq!(app.ref_vectors.pictures_made(), 1, "still waiting for 120ms rest");

    *now.lock().unwrap() += Duration::from_millis(100);
    assert_eq!(frame(&mut app, &ctx, rect).len(), 1);
    assert_eq!(app.ref_vectors.pictures_made(), 2, "dispatches once after 120ms rest");
}

#[test]
fn map_and_drawing_slots_do_not_evict_each_other_on_tab_switch() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, rect) = map_app();
    app.show_reference_vector_layer(KEY, "수치지형도", spec(topo_file(dir.path())));
    let ctx = egui::Context::default();

    // Paint Map tab.
    assert_eq!(frame(&mut app, &ctx, rect).len(), 1);
    assert_eq!(app.ref_vectors.pictures_made(), 1);

    // Paint Drawing tab at a different scale and paper zoom.
    let draw_rect = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
    let draw_vp = strata_canvas2d::viewport::ViewportTransform::new(CENTRE, 1.25, [600.0, 400.0]);
    ctx.run_pass(RawInput { screen_rect: Some(draw_rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            app.paint_reference_vector_layers_in(ctx, &ui.painter_at(draw_rect), draw_rect, &draw_vp, 1.5, |_| true);
        }));
    }).textures_delta.clear();
    assert_eq!(app.ref_vectors.pictures_made(), 2, "drawing slot creates its own picture");

    // Switching back to Map must NOT re-rasterize Map's cached slot.
    assert_eq!(frame(&mut app, &ctx, rect).len(), 1);
    assert_eq!(app.ref_vectors.pictures_made(), 2, "map slot must remain intact after drawing render");

    // Switching back to Drawing must NOT re-rasterize Drawing's cached slot.
    ctx.run_pass(RawInput { screen_rect: Some(draw_rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            app.paint_reference_vector_layers_in(ctx, &ui.painter_at(draw_rect), draw_rect, &draw_vp, 1.5, |_| true);
        }));
    }).textures_delta.clear();
    assert_eq!(app.ref_vectors.pictures_made(), 2, "drawing slot must remain intact after map render");
}
