//! WU-17 (DP-16) TDD regression tests:
//! - Unified measure tool snap candidates & snap marker only on actual hit
//!   (`target/cpp-ref/src/app/KaMeasureMapTool.cpp:192-239`)
//! - Status bar `자석 켬` / `자석 끔` toggle chip
//!   (`target/cpp-ref/src/app/KaStatusBar.cpp:48-52,144-150`)
//! - Status bar `지도갱신 켜짐` / `지도갱신 멈춤` connected to map canvas rendering
//!   (`target/cpp-ref/src/app/KaStatusBar.cpp:121-134`, `MainWindow.cpp:717-721`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Color32, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use strata_canvas2d::map_tools::MapToolKind;
use strata_canvas2d::viewport::ViewportTransform;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;

use crate::app_state::{MainTab, StrataAppState};
use crate::gui_tab_map::w2s;

struct StatusMapHarness {
    app: StrataAppState,
    ctx: egui::Context,
    time: f64,
    canvas_rect: Rect,
    _dir: tempfile::TempDir,
}

impl StatusMapHarness {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("wu17.gpkg");
        strata_storage::gpkg::GpkgRepository::create_new_survey(&path, WorkCrs::Epsg5187).expect("create");
        let mut app = StrataAppState::new_startup();
        app.start_new_survey_project_with_path("wu17", &path, WorkCrs::Epsg5187);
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
        h.calibrate_canvas();
        h
    }

    fn add_survey_area(&mut self, wkt: &str) {
        if let Some(t) = self.app.survey_tables.iter_mut().find(|t| t.table == "survey_area") {
            t.layer.add_unsaved_feature(wkt.to_owned(), Default::default());
        }
        self.app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
        self.app.home_map.real_survey.layer_visible.insert("조사구역".to_owned(), true);
    }

    fn add_cadastral_parcel(&mut self, ring: Vec<[f64; 2]>) {
        use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
        let file = self._dir.path().join("cadastral_m.gpkg");
        let layout = TableLayout {
            table: "cadastral",
            epsg: 5187,
            kind: ShapeKind::Polygons,
            columns: &[("PNU", ColumnKind::Text), ("JIBUN", ColumnKind::Text)],
        };
        let row = Row {
            shapes: Shapes::Polygons(vec![vec![ring]]),
            cells: vec![Cell::Text("4713010100100010000".to_owned()), Cell::Text("2-1".to_owned())],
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

    fn click_pos(&mut self, pos: Pos2) -> egui::FullOutput {
        self.time += 0.5;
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
        }])
    }

    fn click_world(&mut self, world_xy: [f64; 2]) -> egui::FullOutput {
        let pos = w2s(self.canvas_rect, &self.app.home_map.viewport, world_xy);
        self.click_pos(pos)
    }

    fn hover_world(&mut self, world_xy: [f64; 2]) -> egui::FullOutput {
        let pos = w2s(self.canvas_rect, &self.app.home_map.viewport, world_xy);
        self.frame(vec![Event::PointerMoved(pos)])
    }
}

fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    fn visit(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(t) => out.push(t.galley.text().to_owned()),
            Shape::Vec(v) => v.iter().for_each(|s| visit(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

fn has_survey_area_stroke(shapes: &[egui::epaint::ClippedShape]) -> bool {
    let area_brown = Color32::from_rgb(146, 64, 14);
    fn visit(shape: &Shape, col: Color32) -> bool {
        match shape {
            Shape::Path(p) => p.stroke.color == eframe::epaint::ColorMode::Solid(col),
            Shape::LineSegment { stroke, .. } => stroke.color == col,
            Shape::Vec(v) => v.iter().any(|s| visit(s, col)),
            _ => false,
        }
    }
    shapes.iter().any(|cs| visit(&cs.shape, area_brown))
}

#[test]
fn measure_tool_uses_unified_snap_candidates_and_hides_marker_on_miss() {
    let mut h = StatusMapHarness::new();
    h.add_survey_area("POLYGON ((200000 450000, 200020 450000, 200020 450020, 200000 450020, 200000 450000))");
    h.add_cadastral_parcel(vec![
        [200_030.0, 450_000.0],
        [200_050.0, 450_000.0],
        [200_050.0, 450_020.0],
        [200_030.0, 450_020.0],
        [200_030.0, 450_000.0],
    ]);
    h.app.active_tool = MapToolKind::Measure;
    h.app.home_map.cad.snap_enabled = true;
    h.app.home_map.cad.snap_tolerance_px = 12.0;

    // Click near survey_area vertex (200020, 450000) and cadastral vertex (200030, 450000)
    h.click_world([200_020.4, 450_000.2]);
    h.click_world([200_030.3, 450_000.3]);

    let pts = &h.app.home_map.scene.active_rubberband;
    assert_eq!(pts.len(), 2);
    assert!((pts[0][0] - 200_020.0).abs() < 1e-2 && (pts[0][1] - 450_000.0).abs() < 1e-2, "measure did not snap to survey_tables: {:?}", pts[0]);
    assert!((pts[1][0] - 200_030.0).abs() < 1e-2 && (pts[1][1] - 450_000.0).abs() < 1e-2, "measure did not snap to ref_vectors: {:?}", pts[1]);

    // Hover and click in empty space -> snap_marker_world must be None (no false marker on miss)
    h.hover_world([200_045.0, 450_035.0]);
    assert_eq!(h.app.home_map.scene.snap_marker_world, None, "miss hover must not keep snap marker");
    h.click_world([200_045.0, 450_035.0]);
    assert_eq!(h.app.home_map.scene.snap_marker_world, None, "miss click must not set snap marker");
}

#[test]
fn status_bar_snap_chip_toggles_snap_enabled_and_clears_marker() {
    let mut h = StatusMapHarness::new();
    h.add_survey_area("POLYGON ((200000 450000, 200020 450000, 200020 450020, 200000 450020, 200000 450000))");
    h.app.active_tool = MapToolKind::Measure;
    h.app.home_map.cad.snap_enabled = true;
    h.hover_world([200_020.2, 450_000.1]);

    let out_on = h.frame(vec![]);
    let texts_on = collect_texts(&out_on.shapes);
    assert!(texts_on.iter().any(|t| t == "자석 켬"), "status bar must show 자석 켬 chip: {texts_on:?}");

    let chip_rect = h.ctx.read_response(egui::Id::unique("ka_status_snap_chip")).expect("snap chip id").rect;
    let _ = h.click_pos(chip_rect.center());
    assert!(!h.app.home_map.cad.snap_enabled, "clicking chip must turn snap off");
    assert_eq!(h.app.home_map.scene.snap_marker_world, None, "turning snap off must clear marker");
    let out_off = h.frame(vec![]);
    let texts_off = collect_texts(&out_off.shapes);
    assert!(texts_off.iter().any(|t| t == "자석 끔"), "status bar must show 자석 끔 after toggle: {texts_off:?}");

    // Toggle back on
    let _ = h.click_pos(chip_rect.center());
    assert!(h.app.home_map.cad.snap_enabled, "second click must turn snap back on");
    let out_back = h.frame(vec![]);
    let texts_back = collect_texts(&out_back.shapes);
    assert!(texts_back.iter().any(|t| t == "자석 켬"));
}

#[test]
fn map_rendering_paused_skips_canvas_layer_painting_and_resumes_on_toggle() {
    let mut h = StatusMapHarness::new();
    h.add_survey_area("POLYGON ((200000 450000, 200020 450000, 200020 450020, 200000 450020, 200000 450000))");

    let running_out = h.frame(vec![]);
    assert!(h.app.map_rendering_enabled);
    assert!(has_survey_area_stroke(&running_out.shapes), "survey_area must paint when rendering is enabled");

    let toggle_rect = h.ctx.read_response(egui::Id::unique("ka_status_render_toggle")).expect("render toggle id").rect;
    let paused_out = h.click_pos(toggle_rect.center());
    assert!(!h.app.map_rendering_enabled, "clicking 지도갱신 켜짐 must pause map rendering");
    assert!(!has_survey_area_stroke(&paused_out.shapes), "survey_area must NOT paint while rendering is paused");
    let paused_texts = collect_texts(&paused_out.shapes);
    assert!(paused_texts.iter().any(|t| t.contains("지도갱신 멈춤")), "paused notice must appear");

    let resumed_out = h.click_pos(toggle_rect.center());
    assert!(h.app.map_rendering_enabled, "clicking 지도갱신 멈춤 must resume map rendering");
    assert!(has_survey_area_stroke(&resumed_out.shapes), "survey_area must paint again once resumed");
}
