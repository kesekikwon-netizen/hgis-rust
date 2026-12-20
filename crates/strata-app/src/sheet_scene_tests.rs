//! Tests for isolated offscreen `SheetScene` settling (`sheet_scene.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::ref_vector::data::{LoadSpec, Look};
use crate::ref_vector::map::tests::{draw_survey_area, CENTRE};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_refmap::heritage::{CODE_COLUMN, DATASETS, NAME_COLUMN, TABLE};
use strata_refmap::heritage_load::Loaded;

fn heritage_copy(dir: &Path) -> Loaded {
    let file = dir.join("국가지정유산.gpkg");
    let layout = TableLayout {
        table: TABLE,
        epsg: 5187,
        kind: ShapeKind::Polygons,
        columns: &[(NAME_COLUMN, ColumnKind::Text), (CODE_COLUMN, ColumnKind::Text)],
    };
    let (x, y, h) = (CENTRE[0] + 100.0, CENTRE[1], 20.0);
    let ring = vec![[x - h, y - h], [x + h, y - h], [x + h, y + h], [x - h, y + h], [x - h, y - h]];
    let row = Row {
        shapes: Shapes::Polygons(vec![vec![ring]]),
        cells: vec![Cell::Text("가 산성".to_owned()), Cell::Null],
    };
    write_new_table(&file, &layout, &mut std::iter::once(row)).unwrap();
    Loaded { title: "국가지정유산".to_owned(), file, sites: 1, kind: ShapeKind::Polygons, named: true }
}

fn topo_copy(dir: &Path, name: &str) -> PathBuf {
    let file = dir.join(name);
    let layout = TableLayout {
        table: "topo",
        epsg: 5187,
        kind: ShapeKind::Lines,
        columns: &[("sheet", ColumnKind::Text)],
    };
    let row = Row {
        shapes: Shapes::Lines(vec![vec![[CENTRE[0] - 50.0, CENTRE[1]], [CENTRE[0] + 50.0, CENTRE[1]]]]),
        cells: vec![Cell::Text("359012".to_owned())],
    };
    write_new_table(&file, &layout, &mut std::iter::once(row)).unwrap();
    file
}

fn topo_spec(file: PathBuf) -> LoadSpec {
    LoadSpec {
        file,
        table: "topo".to_owned(),
        work_epsg: 5187,
        look: Look::Lines { stroke: [80, 80, 80, 255], width_mm: 0.2 },
        label: None,
    }
}

/// `SheetScene::ready()` must wait while async `sheet_numbers` is busy, then become ready once completed.
#[test]
fn sheet_scene_waits_for_async_sheet_numbers_before_ready() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    draw_survey_area(&mut app, CENTRE, 5187);
    app.drawing.sheet_center = Some(CENTRE);
    app.show_heritage_layers(&DATASETS[0], &[heritage_copy(dir.path())]);

    let latch = Arc::new((Mutex::new(false), Condvar::new()));
    let worker_latch = Arc::clone(&latch);
    app.sheet_numbers.set_test_gate(Some(Arc::new(move || {
        let (lock, cv) = &*worker_latch;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = cv.wait(open).unwrap();
        }
    })));

    let mut scene = SheetScene::new([210.0, 297.0], 1.65, 300.0);
    scene.started = Instant::now() - crate::basemap_tile_key::VIEW_REST_TIME * 4;
    for _ in 0..4 {
        scene.pass(&mut app);
    }
    assert!(app.sheet_numbers.is_busy(), "background sheet_numbers worker should still be blocked");
    assert!(!scene.ready(), "SheetScene must not report ready while sheet_numbers is busy");

    {
        let (lock, cv) = &*latch;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while !scene.ready() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        scene.pass(&mut app);
    }
    assert!(!app.sheet_numbers.is_busy(), "sheet_numbers should be idle once settled");
    assert!(scene.ready(), "SheetScene must become ready once sheet_numbers completes");
}

/// P0-1 (`S3-15a-FIX2`): an in-flight screen ref-vector raster job and a hidden/unchecked loading
/// ref-vector row must NOT prevent offscreen `SheetScene` from settling.
#[test]
fn sheet_scene_settles_despite_in_flight_screen_ref_vector_and_hidden_loading_layer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    draw_survey_area(&mut app, CENTRE, 5187);
    app.drawing.sheet_center = Some(CENTRE);
    app.home_map.viewport =
        strata_canvas2d::viewport::ViewportTransform::new(CENTRE, 2.0, [900.0, 600.0]);
    // Hide default VWorld rows so test is strictly offline & hermetic.
    app.home_map.real_survey.layer_visible.insert("위성지도 (VWorld)".to_owned(), false);
    app.home_map.real_survey.layer_visible.insert("연속지적도 (VWorld WMS)".to_owned(), false);

    // 1. Load a visible ref-vector layer synchronously so its shapes are `Ready`.
    app.ref_vectors.run_at_once();
    app.show_reference_vector_layer("ref_topographic", "수치지형도", topo_spec(topo_copy(dir.path(), "topo.gpkg")));
    let screen_ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0));
    screen_ctx.run_pass(RawInput { screen_rect: Some(rect), ..RawInput::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            app.paint_reference_vector_layers(ctx, &ui.painter_at(rect), rect);
        }));
    }).textures_delta.clear();

    // 2. Inject a blocked background runner for the screen, pan far away to spawn an in-flight
    //    screen `slot.drawing` job, and add a second layer that is spawned then hidden/unchecked.
    let latch = Arc::new((Mutex::new(false), Condvar::new()));
    let worker_latch = Arc::clone(&latch);
    app.ref_vectors.set_test_runner(Arc::new(move |work| {
        let l = Arc::clone(&worker_latch);
        std::thread::spawn(move || {
            let (lock, cv) = &*l;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cv.wait(open).unwrap();
            }
            drop(open);
            work();
        });
    }));
    app.home_map.viewport.center_xy = [CENTRE[0] + 5_000.0, CENTRE[1]];
    app.show_reference_vector_layer("ref_geology", "숨긴지질도", topo_spec(topo_copy(dir.path(), "geo.gpkg")));
    screen_ctx.run_pass(RawInput { screen_rect: Some(rect), ..RawInput::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            app.paint_reference_vector_layers(ctx, &ui.painter_at(rect), rect);
        }));
    }).textures_delta.clear();
    assert!(app.ref_vectors.is_busy(), "screen ref-vector job should now be in flight");
    // Uncheck the second layer while its `Shapes::Loading` worker is still blocked.
    app.home_map.real_survey.layer_visible.insert("숨긴지질도".to_owned(), false);

    // 3. Offscreen `SheetScene` must settle cleanly while the screen job stays blocked.
    let mut scene = SheetScene::new_backdrop([210.0, 297.0], 1.65, 300.0);
    scene.started = Instant::now() - crate::basemap_tile_key::VIEW_REST_TIME * 4;
    for _ in 0..4 {
        scene.pass(&mut app);
    }
    let settled_local = scene.settled_local();
    let ready = scene.ready();
    let screen_still_busy = app.ref_vectors.is_busy();

    // Always release background worker threads before asserting so test cannot leak threads.
    {
        let (lock, cv) = &*latch;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }

    assert!(screen_still_busy, "screen's in-flight drawing job should stay isolated on the screen side");
    assert!(settled_local, "offscreen SheetScene::settled_local() must not be blocked by screen ref_vectors or hidden loading rows");
    assert!(ready, "offscreen SheetScene::ready() must not be blocked by screen ref_vectors or hidden loading rows");
}
