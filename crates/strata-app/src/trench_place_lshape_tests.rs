//! TDD tests for D2-B01 (L-shape placement), D2-B02 (coordinate grid snap),
//! D2-B05 (real DEM slope & manual summary area), and D2-B06 (hand-edit protection & stamp).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Pos2, RawInput, Rect, Vec2};
use strata_geo::trench_grid::{TrenchShapeKind, TrenchStandardLength};
use strata_geo::grid_transform::GridTransform;
use strata_storage::edit_buffer::FeatureRecord;
use strata_storage::gpkg::GpkgRepository;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::WorkCrs;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::{render_active_modal_dialogs, ActiveModalDialog};

use super::job::place_stamp;
use super::place_trenches_in_area;

const X0: f64 = 220_000.0;
const Y0: f64 = 460_000.0;

fn opened_with_square(x0: f64, y0: f64, size: f64) -> (StrataAppState, PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp");
    let path = dir.path().join("survey.gpkg");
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

fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.job.text.clone()),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
        _ => {}
    }
}

fn render_texts(app: &mut StrataAppState) -> String {
    let ctx = egui::Context::default();
    let mut out = egui::FullOutput::default();
    // egui::Window measures its layout on frame 0 and paints text shapes on subsequent frames.
    for step in 0..3 {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 900.0))),
            time: Some(f64::from(step) * 0.1),
            ..RawInput::default()
        };
        out = ctx.run_pass(raw, |ctx| render_active_modal_dialogs(app, ctx)); out.textures_delta.clear();
    }
    let mut texts = Vec::new();
    for cs in &out.shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    texts.join("\n")
}

fn run_place_and_wait(app: &mut StrataAppState) {
    let ctx = egui::Context::default();
    place_trenches_in_area(app);
    let started = std::time::Instant::now();
    while app.trench_place_job.is_some() && started.elapsed() < std::time::Duration::from_secs(30) {
        super::poll_trench_place(app, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

fn trench_rings(app: &StrataAppState) -> Vec<Vec<[f64; 2]>> {
    let Some(t) = app.survey_tables.iter().find(|t| t.table == "trial_trench") else {
        return Vec::new();
    };
    t.layer
        .features
        .iter()
        .filter_map(|f| {
            let parts = strata_storage::gpkg_wkt::wkt_to_parts(&f.wkt_geom).ok()?;
            match parts.into_iter().next()? {
                WkbGeometry::Polygon(mut rings) => Some(rings.remove(0)),
                _ => None,
            }
        })
        .collect()
}

/// D2-B01: L-shape 10% auto-placement creates 7-point L-shaped polygons in `trial_trench` and survives save/reopen.
#[test]
fn trench_lshape_place() {
    let (mut app, path, _dir) = opened_with_square(X0, Y0, 200.0);
    app.modals.trench_shape = TrenchShapeKind::LShapeNe;
    run_place_and_wait(&mut app);
    let rings = trench_rings(&app);
    assert!(!rings.is_empty(), "expected L-shaped trenches, got msg: {:?}", app.home_map.draw_guide_message);
    assert!(rings.iter().all(|r| r.len() == 7), "each L-trench must have 7 closed ring vertices");
    assert!(app.is_dirty);
    assert!(app.save_survey_project());
    let mut reopened = StrataAppState::new_startup();
    assert!(reopened.open_survey_gpkg(&path));
    assert_eq!(trench_rings(&reopened).len(), rings.len());
}

/// D2-B02: coordinate grid snap places L-trench outer corners on grid nodes and includes shape/prefix/grid_snap in stamp.
#[test]
fn trench_grid_snap_ui() {
    let (mut app, _path, _dir) = opened_with_square(219_700.3, 450_000.7, 200.0);
    app.modals.trench_shape = TrenchShapeKind::LShapeSw;
    let s0 = place_stamp(&app);
    app.modals.trench_shape = TrenchShapeKind::LShapeNe;
    assert_ne!(s0, place_stamp(&app), "stamp must reflect trench_shape");
    app.modals.trench_shape = TrenchShapeKind::LShapeSw;
    let s1 = place_stamp(&app);
    app.modals.trench_prefix = "Custom-".to_owned();
    assert_ne!(s1, place_stamp(&app), "stamp must reflect trench_prefix");
    app.modals.trench_prefix = "Tr-".to_owned();
    let s2 = place_stamp(&app);
    app.modals.trench_grid_snap = true;
    assert_ne!(s2, place_stamp(&app), "stamp must reflect trench_grid_snap");

    app.home_map.grid_enabled = true;
    run_place_and_wait(&mut app);
    let rings = trench_rings(&app);
    assert!(!rings.is_empty(), "grid-snapped L plan failed: {:?}", app.home_map.draw_guide_message);
    for ring in &rings {
        assert_eq!(ring.len(), 7);
        let corner = ring[0];
        assert!(
            (corner[0] / 20.0 - (corner[0] / 20.0).round()).abs() < 1e-6
                && (corner[1] / 20.0 - (corner[1] / 20.0).round()).abs() < 1e-6,
            "outer corner {corner:?} must sit on 20 m grid node"
        );
    }
}

/// D2-B05: no fake "135° · 4.2%" literal; real DEM upslope aspect is shown; manual summary uses real cell area.
#[test]
fn trench_terrain_and_summary() {
    let (mut app, _path, _dir) = opened_with_square(X0, Y0, 100.0);
    app.modals.trench_slope_align = true;
    let no_dem = render_texts(&mut app);
    assert!(!no_dem.contains("오르막 135°"), "fake 135° literal must not appear: {no_dem}");
    assert!(!no_dem.contains("4.2%"), "fake 4.2% literal must not appear: {no_dem}");
    assert!(no_dem.contains("지형 자료가 없어 남북으로 깝니다"), "{no_dem}");

    // Manual summary area for 2×3 = 6 trenches:
    // M10 straight: 2*10 = 20 m2 -> 120 m2 (not 6 * 40 = 240 m2)
    app.modals.trench_auto_place = false;
    app.modals.trench_rows = 2;
    app.modals.trench_cols = 3;
    app.modals.trench_shape = TrenchShapeKind::Straight;
    app.modals.trench_length = TrenchStandardLength::M10;
    let m10_txt = render_texts(&mut app);
    assert!(m10_txt.contains("120㎡"), "expected 120㎡ for 6 × 2×10m: {m10_txt}");

    // L-shape: 56 m2 × 6 = 336 m2
    app.modals.trench_shape = TrenchShapeKind::LShapeSw;
    let l_txt = render_texts(&mut app);
    assert!(l_txt.contains("336㎡"), "expected 336㎡ for 6 × L(56m2): {l_txt}");

    // Synthetic DEM sloping upward to the east (dz/dx = +0.10 => azimuth 90°, slope 10.0%).
    let tf = GridTransform { origin_x: X0 - 10.0, origin_y: Y0 + 110.0, cell_size: 10.0, width: 12, height: 12 };
    let mut heights = Vec::with_capacity(144);
    for r in 0..12 {
        for c in 0..12 {
            let [wx, _wy] = tf.pixel_to_world(r, c);
            heights.push(100.0 + 0.10 * (wx - X0));
        }
    }
    app.home_map.dem_grid = Some((tf, heights));
    app.modals.trench_auto_place = true;
    app.modals.trench_slope_align = true;
    let with_dem = render_texts(&mut app);
    assert!(with_dem.contains("오르막 90°") && with_dem.contains("10.0%"), "expected real DEM slope: {with_dem}");
}

/// D2-B06: unsaved hand edits refuse overwrite; saved hand adjustments prompt before replacing.
#[test]
fn trench_protect_hand_edits() {
    let (mut app, _path, _dir) = opened_with_square(X0, Y0, 80.0);
    app.modals.trench_shape = TrenchShapeKind::Straight;
    run_place_and_wait(&mut app);
    let initial = trench_rings(&app);
    assert!(!initial.is_empty());

    // Hand-edit first trench without saving: overwrite must be refused.
    let shifted_wkt = {
        let t = app.survey_tables.iter_mut().find(|t| t.table == "trial_trench").expect("trench");
        let fid = t.layer.features[0].fid;
        let moved = format!(
            "POLYGON (({} {}, {} {}, {} {}, {} {}, {} {}))",
            X0 + 1.0, Y0 + 1.0, X0 + 3.0, Y0 + 1.0, X0 + 3.0, Y0 + 21.0, X0 + 1.0, Y0 + 21.0, X0 + 1.0, Y0 + 1.0
        );
        assert!(t.layer.change_geometry(fid, moved.clone()));
        moved
    };
    app.modals.trench_azimuth_deg = 15.0;
    run_place_and_wait(&mut app);
    let msg = app.home_map.draw_guide_message.as_deref().unwrap_or("");
    assert!(msg.contains("저장하지 않은 편집"), "unsaved hand edits must block overwrite: {msg}");
    let t = app.survey_tables.iter().find(|t| t.table == "trial_trench").expect("trench");
    assert_eq!(t.layer.features[0].wkt_geom, shifted_wkt);

    // After saving the hand-edited grid, re-placing must ask for confirmation instead of silently overwriting.
    assert!(app.save_survey_project());
    let saved_wkt = app
        .survey_tables
        .iter()
        .find(|t| t.table == "trial_trench")
        .expect("trench")
        .layer
        .features[0]
        .wkt_geom
        .clone();
    app.modals.trench_azimuth_deg = 30.0;
    run_place_and_wait(&mut app);
    assert!(app.home_map.real_survey.trench_replace_ask.is_some(), "saved hand edits must queue confirmation");
    let modal_txt = render_texts(&mut app);
    assert!(
        modal_txt.contains("이미 깔린 시굴격자를 새 격자로 바꿀까요?"),
        "saved hand edits must show confirm modal: {modal_txt}"
    );
    let t = app.survey_tables.iter().find(|t| t.table == "trial_trench").expect("trench");
    assert_eq!(t.layer.features[0].wkt_geom, saved_wkt, "must not overwrite before approval");
}
