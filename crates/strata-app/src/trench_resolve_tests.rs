//! TDD regression tests for P0 #1 (async cached contour slope), P1 #2 (CRS fail-closed & 5186->5187),
//! P2 #6 (azimuth spinbox disabled & effective azimuth display), and P2 #7 (Escape key consumption).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Event, Key, Modifiers, Pos2, RawInput, Rect, Vec2};
use strata_engine::{write_new_table, Cell as EngineCell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer};
use strata_geo::trench_grid::TrenchShapeKind;
use strata_geo::grid_transform::GridTransform;
use strata_storage::edit_buffer::FeatureRecord;
use strata_storage::gpkg::GpkgRepository;
use strata_types::crs::WorkCrs;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::{render_active_modal_dialogs, ActiveModalDialog};
use crate::real_survey::PendingTrenchReplace;
use crate::ref_vector::data::{LoadSpec, Look};

use super::guard;

const X0: f64 = 220_000.0;
const Y0: f64 = 460_000.0;

fn opened_with_square(x0: f64, y0: f64, size: f64) -> (StrataAppState, PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp");
    let path = dir.path().join("trench_resolve.gpkg");
    GpkgRepository::create_new_survey(&path, WorkCrs::Epsg5187).expect("new survey");
    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&path));
    let (x1, y1) = (x0 + size, y0 + size);
    let wkt = format!("POLYGON (({x0} {y0}, {x1} {y0}, {x1} {y1}, {x0} {y1}, {x0} {y0}))");
    let area = app.survey_tables.iter_mut().find(|t| t.table == "survey_area").expect("area");
    area.layer.features.push(FeatureRecord { fid: 1, wkt_geom: wkt, attributes: BTreeMap::new() });
    app.modals.trench_auto_place = true;
    app.modals.trench_survey_kind_idx = 0;
    app.modals.trench_azimuth_deg = 0.0;
    app.modals.active = Some(ActiveModalDialog::TrenchGenerator);
    (app, path, dir)
}

fn east_sloping_dem(x0: f64, y0: f64) -> (GridTransform, Vec<f64>) {
    let tf = GridTransform { origin_x: x0 - 10.0, origin_y: y0 + 110.0, cell_size: 10.0, width: 12, height: 12 };
    let mut heights = Vec::with_capacity(144);
    for r in 0..12 {
        for c in 0..12 {
            let [wx, _wy] = tf.pixel_to_world(r, c);
            heights.push(100.0 + 0.10 * (wx - x0));
        }
    }
    (tf, heights)
}

fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.job.text.clone()),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
        _ => {}
    }
}

fn render_trench_frame(app: &mut StrataAppState, ctx: &egui::Context, time: f64) -> String {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 900.0))),
        time: Some(time),
        ..RawInput::default()
    };
    let mut out = ctx.run_pass(raw, |ctx| render_active_modal_dialogs(app, ctx)); out.textures_delta.clear();
    let mut texts = Vec::new();
    for cs in &out.shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    texts.join("\n")
}

/// P1 #2: `compute_trench_slope` must fail closed on `srs_id <= 0` and transform
/// `survey_area.srs_id` (EPSG:5186) into `work_crs` (EPSG:5187) before sampling DEM.
#[test]
fn trench_slope_cross_crs_and_invalid_srs_fail_closed() {
    let (mut app, _path, _dir) = opened_with_square(X0, Y0, 100.0);
    app.work_crs = WorkCrs::Epsg5187;
    app.home_map.dem_grid = Some(east_sloping_dem(X0, Y0));

    // Invalid srs_id <= 0 must fail closed even when a valid DEM exists.
    for bad_srs in [0, -1] {
        app.survey_tables.iter_mut().find(|t| t.table == "survey_area").unwrap().srs_id = bad_srs;
        let aspect = guard::compute_trench_slope(&app);
        assert!(!aspect.valid && aspect.samples == 0, "srs_id={bad_srs} must fail closed: {aspect:?}");
    }

    // Cross-CRS: survey_area stored in EPSG:5186, DEM & work_crs in EPSG:5187.
    let to_5186 = Transformer::new(5187, 5186).expect("5187->5186");
    let pts = [[X0, Y0], [X0 + 100.0, Y0], [X0 + 100.0, Y0 + 100.0], [X0, Y0 + 100.0], [X0, Y0]];
    let in_5186 = to_5186.transform_all(&pts).expect("transform");
    let ring = in_5186.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(", ");
    {
        let area = app.survey_tables.iter_mut().find(|t| t.table == "survey_area").unwrap();
        area.srs_id = 5186;
        area.layer.features[0].wkt_geom = format!("POLYGON (({ring}))");
    }
    let aspect = guard::compute_trench_slope(&app);
    assert!(aspect.valid, "5186 survey_area must transform into 5187 DEM: {aspect:?}");
    assert!((aspect.azimuth_deg - 90.0).abs() < 2.0, "expected ~90 deg east upslope: {aspect:?}");
    assert!((aspect.slope_pct - 10.0).abs() < 1.0, "expected ~10% slope: {aspect:?}");
}

/// P0 #1: repeated modal frames with the same inputs must NOT re-scan contour files on disk
/// every frame (cached + background async scan).
#[test]
fn trench_slope_cached_and_async_contour_nonblocking() {
    let (mut app, _path, dir) = opened_with_square(X0, Y0, 100.0);
    let contour_file = dir.path().join("contours.gpkg");
    let layout = TableLayout {
        table: "contours",
        epsg: 5187,
        kind: ShapeKind::Lines,
        columns: &[("elevation", ColumnKind::Real)],
    };
    let rows = vec![
        Row { shapes: Shapes::Lines(vec![vec![[X0 + 10.0, Y0 + 10.0], [X0 + 10.0, Y0 + 90.0]]]), cells: vec![EngineCell::Real(101.0)] },
        Row { shapes: Shapes::Lines(vec![vec![[X0 + 50.0, Y0 + 10.0], [X0 + 50.0, Y0 + 90.0]]]), cells: vec![EngineCell::Real(105.0)] },
        Row { shapes: Shapes::Lines(vec![vec![[X0 + 90.0, Y0 + 10.0], [X0 + 90.0, Y0 + 90.0]]]), cells: vec![EngineCell::Real(109.0)] },
    ];
    write_new_table(&contour_file, &layout, &mut rows.into_iter()).expect("write contour gpkg");
    app.show_reference_vector_layer(
        "topo_contours",
        "등고선",
        LoadSpec {
            file: contour_file.clone(),
            table: "contours".to_owned(),
            work_epsg: 5187,
            look: Look::Lines { stroke: [120, 80, 40, 255], width_mm: 0.3 },
            label: None,
        },
    );

    let ctx = egui::Context::default();
    let mut time = 0.0;
    let started = std::time::Instant::now();
    let mut txt = String::new();
    // Wait up to 5 s for async contour scan to complete and populate the cache.
    while started.elapsed() < std::time::Duration::from_secs(5) {
        time += 0.05;
        txt = render_trench_frame(&mut app, &ctx, time);
        if txt.contains("오르막 90°") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    assert!(txt.contains("오르막 90°"), "expected contour upslope 90 deg after async scan: {txt}");

    // Delete the contour file on disk: subsequent frames with the same stamp MUST serve from cache
    // without touching disk (0 rescans on UI thread).
    assert_eq!(app.home_map.real_survey.trench_slope_cache.contour_scan_count(), 1);
    std::fs::remove_file(&contour_file).expect("remove contour gpkg");
    for _ in 0..4 {
        time += 0.05;
        let cached_txt = render_trench_frame(&mut app, &ctx, time);
        assert!(
            cached_txt.contains("오르막 90°"),
            "repeated frames with same stamp must use cached slope without re-reading disk: {cached_txt}"
        );
    }
    assert_eq!(app.home_map.real_survey.trench_slope_cache.contour_scan_count(), 1);
}

/// P2 #6: when terrain slope align or grid lock is active, dial note and summary must display
/// `effective_trench_azimuth(app)` rather than the manual `trench_azimuth_deg`.
#[test]
fn trench_azimuth_spin_disabled_and_effective_display() {
    let (mut app, _path, _dir) = opened_with_square(X0, Y0, 100.0);
    app.home_map.dem_grid = Some(east_sloping_dem(X0, Y0));
    app.modals.trench_azimuth_deg = 0.0;
    app.modals.trench_slope_align = true;

    let ctx = egui::Context::default();
    let mut txt = String::new();
    for step in 0..3 {
        txt = render_trench_frame(&mut app, &ctx, f64::from(step) * 0.1);
    }
    assert!(txt.contains("북에서 시계 방향 90°"), "dial note must show effective slope azimuth 90°: {txt}");
    assert!(txt.contains("방위 90°"), "summary must show effective slope azimuth 90°: {txt}");

    // Now test grid lock precedence (35° grid rotation over 90° terrain slope and 0° manual spin).
    app.modals.trench_shape = TrenchShapeKind::LShapeSw;
    app.modals.trench_grid_snap = true;
    app.home_map.grid_enabled = true;
    app.home_map.real_survey.coord_grid_step_m = 20.0;
    app.home_map.real_survey.coord_grid_rotation_deg = 35.0;
    app.home_map.real_survey.coord_grid_is_geo = false;
    for step in 3..6 {
        txt = render_trench_frame(&mut app, &ctx, f64::from(step) * 0.1);
    }
    assert!(txt.contains("북에서 시계 방향 35°"), "dial note must show grid lock azimuth 35°: {txt}");
    assert!(txt.contains("방위 35°"), "summary must show grid lock azimuth 35°: {txt}");
}

/// P2 #7: Escape in `render_trench_replace_ask` must consume the key so background modals do not also close.
#[test]
fn trench_replace_ask_consumes_escape() {
    let (mut app, _path, _dir) = opened_with_square(X0, Y0, 100.0);
    app.home_map.real_survey.trench_replace_ask = Some(PendingTrenchReplace {
        cells: Vec::new(),
        area_m2: 10_000.0,
        target_pct: 10.0,
        existing_count: 3,
    });
    let ctx = egui::Context::default();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 900.0))),
        time: Some(0.1),
        events: vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        ..RawInput::default()
    };
    let mut esc_still_unconsumed = true;
    ctx.run_pass(raw, |ctx| {
        guard::render_trench_replace_ask(&mut app, ctx);
        esc_still_unconsumed = ctx.input(|i| i.key_pressed(Key::Escape));
    }).textures_delta.clear();
    assert!(app.home_map.real_survey.trench_replace_ask.is_none(), "Escape must dismiss replace confirm");
    assert!(!esc_still_unconsumed, "Escape must be consumed so parent modal does not close on same frame");
}
