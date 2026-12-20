//! WU-17b TDD regression tests: live drawing capture snapping & snap hit marker
//! (`target/cpp-ref/src/app/KaCaptureMapTool.cpp:120-190,260-314`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Color32, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use strata_canvas2d::viewport::ViewportTransform;
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;

use crate::app_state::{MainTab, StrataAppState};
use crate::gui_tab_map::w2s;

struct SnapHarness {
    app: StrataAppState,
    ctx: egui::Context,
    time: f64,
    canvas_rect: Rect,
    _dir: tempfile::TempDir,
}

impl SnapHarness {
    fn new(work_crs: WorkCrs) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("snap_test.gpkg");
        strata_storage::gpkg::GpkgRepository::create_new_survey(&path, work_crs).expect("create");
        let mut app = StrataAppState::new_startup();
        app.start_new_survey_project_with_path("snap_test", &path, work_crs);
        app.active_tab = MainTab::Map;
        for e in app.left_layers.entries.clone() {
            if !matches!(e.group, strata_types::schema::LegendGroup::SurveyData) {
                app.home_map.real_survey.layer_visible.insert(e.label_ko, false);
            }
        }
        app.home_map.korea_view_pending = false;
        app.home_map.survey_view_pending = false;
        app.home_map.viewport = ViewportTransform::new([200_020.0, 450_010.0], 0.1, [1060.0, 680.0]);
        let mut h = Self {
            app,
            ctx: egui::Context::default(),
            time: 0.0,
            canvas_rect: Rect::NOTHING,
            _dir: dir,
        };
        h.frame(vec![]);
        h
    }

    fn add_survey_poly(&mut self, table: &str, srs_id: i32, wkt: &str) {
        if let Some(t) = self.app.survey_tables.iter_mut().find(|t| t.table == table) {
            t.srs_id = srs_id;
            t.layer.add_unsaved_feature(wkt.to_owned(), Default::default());
        }
        if let Some(key) = DomainLayerKey::from_id(table) {
            self.app.left_layers.ensure_domain_layer(key);
            self.app.home_map.real_survey.layer_visible.insert(key.name_ko().to_owned(), true);
        }
    }

    fn add_cadastral_parcel(&mut self, ring: Vec<[f64; 2]>) {
        use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
        let file = self._dir.path().join("cadastral_snap.gpkg");
        let layout = TableLayout {
            table: "cadastral",
            epsg: 5187,
            kind: ShapeKind::Polygons,
            columns: &[("PNU", ColumnKind::Text), ("JIBUN", ColumnKind::Text)],
        };
        let row = Row {
            shapes: Shapes::Polygons(vec![vec![ring]]),
            cells: vec![Cell::Text("4713010100100010000".to_owned()), Cell::Text("1-1".to_owned())],
        };
        write_new_table(&file, &layout, &mut vec![row].into_iter()).expect("write cadastral");
        self.app.ref_vectors.run_at_once();
        self.app.show_cadastral_layer(file, None);
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.05;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        { let mut out = self.ctx.run_pass(raw, |ctx| {
            let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
        }); out.textures_delta.clear(); out }
    }

    /// Screen position on canvas corresponding to `world_xy`.
    fn screen_of(&self, world_xy: [f64; 2]) -> Pos2 {
        w2s(self.canvas_rect, &self.app.home_map.viewport, world_xy)
    }

    /// Calibrate exact canvas rect by hovering a point and comparing `cursor_world_xy` with `s2w`.
    fn calibrate_canvas(&mut self) {
        let probe = Pos2::new(840.0, 500.0);
        self.frame(vec![Event::PointerMoved(probe)]);
        let w = self.app.home_map.cursor_world_xy;
        let vp = &self.app.home_map.viewport;
        let cx = probe.x as f64 - (w[0] - vp.center_xy[0]) / vp.meters_per_pixel;
        let cy = probe.y as f64 + (w[1] - vp.center_xy[1]) / vp.meters_per_pixel;
        let half_w = vp.screen_size_px[0] * 0.5;
        let half_h = vp.screen_size_px[1] * 0.5;
        self.canvas_rect = Rect::from_min_max(
            Pos2::new((cx - half_w) as f32, (cy - half_h) as f32),
            Pos2::new((cx + half_w) as f32, (cy + half_h) as f32),
        );
    }

    fn hover_world(&mut self, world_xy: [f64; 2]) -> egui::FullOutput {
        let pos = self.screen_of(world_xy);
        self.frame(vec![Event::PointerMoved(pos)])
    }

    fn press_world(&mut self, world_xy: [f64; 2]) {
        self.time += 0.5;
        let pos = self.screen_of(world_xy);
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::default(),
        }]);
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::default(),
        }]);
    }

    fn key(&mut self, key: Key) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        }]);
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::default(),
        }]);
    }
}

fn has_blue_snap_circle(out: &egui::FullOutput) -> bool {
    let snap_blue = Color32::from_rgb(30, 103, 198);
    out.shapes.iter().any(|cs| match &cs.shape {
        Shape::Circle(c) => c.stroke.color == snap_blue && (c.radius - 7.0).abs() <= 1.5,
        Shape::Vec(v) => v.iter().any(|s| matches!(s, Shape::Circle(c) if c.stroke.color == snap_blue && (c.radius - 7.0).abs() <= 1.5)),
        _ => false,
    })
}

#[test]
fn capture_press_snaps_to_survey_and_cadastral_vertices() {
    let mut h = SnapHarness::new(WorkCrs::Epsg5187);
    h.add_survey_poly(
        "survey_area",
        5187,
        "POLYGON ((200000 450000, 200020 450000, 200020 450020, 200000 450020, 200000 450000))",
    );
    h.add_cadastral_parcel(vec![
        [200_030.0, 450_000.0],
        [200_050.0, 450_000.0],
        [200_050.0, 450_020.0],
        [200_030.0, 450_020.0],
        [200_030.0, 450_000.0],
    ]);
    h.app.home_map.cad.snap_enabled = true;
    h.app.home_map.cad.snap_tolerance_px = 12.0; // 1.2 m at 0.1 m/px
    h.app.start_edit_feature_line();
    h.calibrate_canvas();

    // Click 0.4 m away from survey_area corner (200020, 450000) and cadastral corner (200030, 450000)
    h.press_world([200_020.4, 450_000.2]);
    h.press_world([200_030.3, 450_000.3]);
    h.key(Key::Enter);

    let t = h.app.survey_tables.iter().find(|t| t.table == "feature_line").expect("feature_line");
    let last = t.layer.features.last().expect("committed line");
    let parts = wkt_to_parts(&last.wkt_geom).expect("wkt");
    let WkbGeometry::LineString(pts) = &parts[0] else { panic!("linestring") };
    assert_eq!(pts.len(), 2);
    assert!((pts[0][0] - 200_020.0).abs() < 1e-2 && (pts[0][1] - 450_000.0).abs() < 1e-2, "survey snap failed: {:?}", pts[0]);
    assert!((pts[1][0] - 200_030.0).abs() < 1e-2 && (pts[1][1] - 450_000.0).abs() < 1e-2, "cadastral snap failed: {:?}", pts[1]);
}

#[test]
fn capture_snap_disabled_keeps_raw_world_coordinates() {
    let mut h = SnapHarness::new(WorkCrs::Epsg5187);
    h.add_survey_poly(
        "survey_area",
        5187,
        "POLYGON ((200000 450000, 200020 450000, 200020 450020, 200000 450020, 200000 450000))",
    );
    h.app.home_map.cad.snap_enabled = false;
    h.app.start_edit_feature_line();
    h.calibrate_canvas();

    h.press_world([200_020.4, 450_000.3]);
    assert_eq!(h.app.draw_sketch.points.len(), 1);
    let pt = h.app.draw_sketch.points[0];
    assert!((pt[0] - 200_020.4).abs() < 0.15 && (pt[1] - 450_000.3).abs() < 0.15, "unexpected snap when disabled: {pt:?}");
    assert!(h.app.home_map.scene.snap_marker_world.is_none());
}

#[test]
fn capture_snap_respects_current_layer_scope() {
    let mut h = SnapHarness::new(WorkCrs::Epsg5187);
    h.add_survey_poly(
        "survey_area",
        5187,
        "POLYGON ((200000 450000, 200020 450000, 200020 450020, 200000 450020, 200000 450000))",
    );
    h.add_survey_poly("feature_line", 5187, "LINESTRING (200025 450010, 200035 450010)");
    h.app.home_map.cad.snap_enabled = true;
    h.app.home_map.cad.snap_target_current_only = true;
    h.app.start_edit_feature_line();
    h.calibrate_canvas();

    // Near survey_area (not current layer): must NOT snap
    h.press_world([200_020.4, 450_000.3]);
    let p0 = h.app.draw_sketch.points[0];
    assert!((p0[0] - 200_020.0).hypot(p0[1] - 450_000.0) > 0.25, "snapped to other layer in current-only mode: {p0:?}");

    // Near feature_line (current layer): MUST snap
    h.press_world([200_025.4, 450_010.3]);
    let p1 = h.app.draw_sketch.points[1];
    assert!((p1[0] - 200_025.0).abs() < 1e-2 && (p1[1] - 450_010.0).abs() < 1e-2, "did not snap to current layer: {p1:?}");
}

#[test]
fn capture_hover_renders_snap_marker_only_on_hit() {
    let mut h = SnapHarness::new(WorkCrs::Epsg5187);
    h.add_survey_poly(
        "survey_area",
        5187,
        "POLYGON ((200000 450000, 200020 450000, 200020 450020, 200000 450020, 200000 450000))",
    );
    h.app.home_map.cad.snap_enabled = true;
    h.app.start_edit_feature_poly();
    h.calibrate_canvas();

    // Hover near corner with 0 points placed -> snap marker must appear
    let hit_out = h.hover_world([200_020.3, 450_000.2]);
    assert_eq!(h.app.home_map.scene.snap_marker_world, Some([200_020.0, 450_000.0]));
    assert!(has_blue_snap_circle(&hit_out), "blue snap hit marker should be painted on hit");

    // Hover in empty space far from geometry -> snap marker must disappear
    let miss_out = h.hover_world([200_045.0, 450_025.0]);
    assert_eq!(h.app.home_map.scene.snap_marker_world, None);
    assert!(!has_blue_snap_circle(&miss_out), "no snap marker on empty hover");
}

#[test]
fn capture_snap_converts_different_crs_via_proj() {
    let mut h = SnapHarness::new(WorkCrs::Epsg5187);
    h.add_survey_poly(
        "survey_area",
        5186,
        "POLYGON ((200000 450000, 200020 450000, 200020 450020, 200000 450020, 200000 450000))",
    );
    let expected = strata_engine::Transformer::new(5186, 5187)
        .expect("proj")
        .transform([200_020.0, 450_000.0])
        .expect("transform");
    h.app.home_map.viewport.center_xy = expected;
    h.app.home_map.cad.snap_enabled = true;
    h.app.start_edit_feature_line();
    h.calibrate_canvas();

    h.press_world([expected[0] + 0.4, expected[1] + 0.3]);
    let pt = h.app.draw_sketch.points[0];
    // Tolerance 1e-6 m: well above 16 f64 ULPs at 450 km, verifying exact PROJ vertex match.
    assert!((pt[0] - expected[0]).abs() < 1e-6 && (pt[1] - expected[1]).abs() < 1e-6, "expected {expected:?}, got {pt:?}");
}
