//! TDD regression tests for Item #18 cross-review findings P1-1, P1-2, P1-3, and P2-6.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
use strata_canvas2d::map_tools::MapToolKind;
use strata_canvas2d::painter_scene::WorldPolygonItem;
use strata_canvas2d::viewport::ViewportTransform;
use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer};
use strata_types::crs::WorkCrs;
use strata_types::schema::{DomainLayerKey, LegendGroup};

use crate::app_state::{MainTab, StrataAppState};
use crate::gui_tab_map::w2s;
use crate::real_survey::{RealCadastralParcel, RealHeritagePoly, RealTrenchPoly};

use super::MapSnapKind;

struct ResolveSnapHarness {
    app: StrataAppState,
    ctx: egui::Context,
    time: f64,
    canvas_rect: Rect,
    dir: tempfile::TempDir,
}

impl ResolveSnapHarness {
    fn new(work_crs: WorkCrs) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("resolve_snap.gpkg");
        strata_storage::gpkg::GpkgRepository::create_new_survey(&path, work_crs).expect("create");
        let mut app = StrataAppState::new_startup();
        app.start_new_survey_project_with_path("resolve_snap", &path, work_crs);
        app.active_tab = MainTab::Map;
        for e in app.left_layers.entries.clone() {
            if !matches!(e.group, LegendGroup::SurveyData) {
                app.home_map.real_survey.layer_visible.insert(e.label_ko, false);
            }
        }
        app.home_map.korea_view_pending = false;
        app.home_map.survey_view_pending = false;
        app.home_map.viewport = ViewportTransform::new([200_020.0, 450_010.0], 0.1, [1060.0, 680.0]);
        let mut h = Self { app, ctx: egui::Context::default(), time: 0.0, canvas_rect: Rect::NOTHING, dir };
        h.frame(vec![]);
        h.calibrate_canvas();
        h
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.2;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        self.ctx.run_pass(raw, |ctx| {
            let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
        }).textures_delta.clear();
    }

    fn calibrate_canvas(&mut self) {
        let probe = Pos2::new(840.0, 500.0);
        self.frame(vec![Event::PointerMoved(probe)]);
        let w = self.app.home_map.cursor_world_xy;
        let vp = &self.app.home_map.viewport;
        let cx = probe.x as f64 - (w[0] - vp.center_xy[0]) / vp.meters_per_pixel;
        let cy = probe.y as f64 + (w[1] - vp.center_xy[1]) / vp.meters_per_pixel;
        let hw = vp.screen_size_px[0] * 0.5;
        let hh = vp.screen_size_px[1] * 0.5;
        self.canvas_rect = Rect::from_min_max(
            Pos2::new((cx - hw) as f32, (cy - hh) as f32),
            Pos2::new((cx + hw) as f32, (cy + hh) as f32),
        );
    }
}

fn sq(x: f64, y: f64, s: f64) -> Vec<[f64; 2]> {
    vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s], [x, y]]
}

/// P1-1a: `preview_rings` must only clone/collect rings whose bbox actually overlaps the query bbox.
#[test]
fn preview_rings_skips_non_overlapping_geometries() {
    let mut h = ResolveSnapHarness::new(WorkCrs::Epsg5187);
    let rs = &mut h.app.home_map.real_survey;
    rs.layer_visible.insert("지적도 · 조사 주변 5km".to_owned(), true);
    rs.layer_visible.insert("참조 지도".to_owned(), true);
    rs.layer_visible.insert("지정유산".to_owned(), true);
    rs.layer_visible.insert("국가지정유산".to_owned(), true);
    rs.layer_visible.insert("조사구역".to_owned(), true);
    rs.layer_visible.insert("시굴격자".to_owned(), true);

    rs.cadastral_parcels.push(RealCadastralParcel { jibun: "1".to_owned(), ring: sq(200_000.0, 450_000.0, 10.0), center: [200_005.0, 450_005.0] });
    rs.heritage_polys.push(RealHeritagePoly { site_name: "near".to_owned(), layer_name: "국가지정유산".to_owned(), is_green: false, ring: sq(200_000.0, 450_000.0, 10.0), center: [200_005.0, 450_005.0] });
    rs.survey_rings.push(sq(200_000.0, 450_000.0, 10.0));
    rs.trenches.push(RealTrenchPoly { name: "T1".to_owned(), ring: sq(200_000.0, 450_000.0, 10.0), area_m2: 100.0, center: [200_005.0, 450_005.0] });
    for i in 1..=20 {
        let fx = 250_000.0 + f64::from(i) * 100.0;
        rs.cadastral_parcels.push(RealCadastralParcel { jibun: format!("far{i}"), ring: sq(fx, 450_000.0, 10.0), center: [fx + 5.0, 450_005.0] });
        rs.heritage_polys.push(RealHeritagePoly { site_name: format!("h{i}"), layer_name: "국가지정유산".to_owned(), is_green: false, ring: sq(fx, 450_000.0, 10.0), center: [fx + 5.0, 450_005.0] });
        rs.survey_rings.push(sq(fx, 450_000.0, 10.0));
        rs.trenches.push(RealTrenchPoly { name: format!("Tf{i}"), ring: sq(fx, 450_000.0, 10.0), area_m2: 100.0, center: [fx + 5.0, 450_005.0] });
    }
    h.app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    h.app.home_map.scene.polygons.push(WorldPolygonItem {
        layer_key: "survey_area".to_owned(),
        world_pts: sq(200_000.0, 450_000.0, 10.0),
        fill_rgba: [0; 4],
        stroke_rgba: [0; 4],
    });
    for i in 1..=20 {
        let fx = 260_000.0 + f64::from(i) * 100.0;
        h.app.home_map.scene.polygons.push(WorldPolygonItem {
            layer_key: "survey_area".to_owned(),
            world_pts: sq(fx, 450_000.0, 10.0),
            fill_rgba: [0; 4],
            stroke_rgba: [0; 4],
        });
    }

    let bbox = [199_998.0, 449_998.0, 200_012.0, 450_012.0];
    let (mut verts, mut segs, mut rings) = (Vec::new(), Vec::new(), Vec::new());
    h.app.collect_snap_geometry(bbox, &mut verts, &mut segs, Some(&mut rings));
    assert_eq!(rings.len(), 5, "only the 5 overlapping rings should be cloned into preview_rings, got {}", rings.len());
}

/// P1-1b: `scene.polygons` must respect layer visibility and `snap_enabled` (when `!current_only`).
#[test]
fn scene_polygons_respect_visibility_and_snap_enabled() {
    let mut h = ResolveSnapHarness::new(WorkCrs::Epsg5187);
    h.app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    h.app.home_map.real_survey.layer_visible.insert("조사구역".to_owned(), true);
    h.app.home_map.cad.snap_enabled = true;
    h.app.home_map.cad.snap_target_current_only = false;
    h.app.home_map.scene.polygons.push(WorldPolygonItem {
        layer_key: "survey_area".to_owned(),
        world_pts: sq(200_000.0, 450_000.0, 10.0),
        fill_rgba: [0; 4],
        stroke_rgba: [0; 4],
    });

    // Visible + snap_enabled=true -> snaps
    assert!(h.app.resolve_map_snap([200_000.3, 450_000.2]).is_some());

    // Hidden layer -> must NOT snap
    h.app.home_map.real_survey.layer_visible.insert("조사구역".to_owned(), false);
    assert!(h.app.resolve_map_snap([200_000.3, 450_000.2]).is_none(), "hidden scene.polygons layer must not snap");

    // Visible again, but snap_enabled=false -> must NOT snap when !current_only
    h.app.home_map.real_survey.layer_visible.insert("조사구역".to_owned(), true);
    if let Some(row) = h.app.left_layers.entries.iter_mut().find(|e| e.layer_key == "survey_area") {
        row.snap_enabled = false;
    }
    assert!(h.app.resolve_map_snap([200_000.3, 450_000.2]).is_none(), "snap_enabled=false scene.polygons layer must not snap");
}

/// P1-2: `ref_vectors` loaded in a different CRS (`5186`) must still snap via PROJ when `work_crs` is `5187`.
#[test]
fn ref_vector_heterogeneous_crs_snaps_via_proj() {
    let mut h = ResolveSnapHarness::new(WorkCrs::Epsg5186);
    let file = h.dir.path().join("cadastral_5186.gpkg");
    let layout = TableLayout {
        table: "cadastral",
        epsg: 5186,
        kind: ShapeKind::Polygons,
        columns: &[("PNU", ColumnKind::Text), ("JIBUN", ColumnKind::Text)],
    };
    let row = Row {
        shapes: Shapes::Polygons(vec![vec![sq(200_000.0, 450_000.0, 20.0)]]),
        cells: vec![Cell::Text("4713010100100010000".to_owned()), Cell::Text("1-1".to_owned())],
    };
    write_new_table(&file, &layout, &mut vec![row].into_iter()).expect("write cadastral");
    h.app.ref_vectors.run_at_once();
    h.app.show_cadastral_layer(file, None);
    for _ in 0..3 {
        h.frame(vec![]);
    }

    // Switch work_crs to 5187 without reloading ref_vectors (mimics #19 switch_work_crs).
    h.app.work_crs = WorkCrs::Epsg5187;
    h.app.home_map.cad.snap_enabled = true;
    h.app.home_map.cad.snap_tolerance_px = 12.0; // 1.2 m at 0.1 m/px

    let expected = Transformer::new(5186, 5187).expect("proj").transform([200_020.0, 450_000.0]).expect("transform");
    let hit = h.app.resolve_map_snap([expected[0] + 0.3, expected[1] + 0.2]).expect("must snap across 5186 -> 5187");
    assert_eq!(hit.kind, MapSnapKind::Vertex);
    // Tolerance 1e-3 m accounts for RefVectorData f32 offset quantization (~1e-6 m at 20 m span) + PROJ transform.
    assert!(
        (hit.point[0] - expected[0]).hypot(hit.point[1] - expected[1]) < 1e-3,
        "expected {expected:?}, got {:?}",
        hit.point
    );
}

/// P1-3: `handle_polygon_capture_input` must return `false` and ignore clicks when
/// `modal_window_open()` is true (even when `modals.active` is `None`, e.g., `close_prompt_open`).
#[test]
fn capture_input_blocked_when_modal_window_open() {
    let mut h = ResolveSnapHarness::new(WorkCrs::Epsg5187);
    h.app.start_edit_feature_poly();
    assert!(h.app.capture_active());
    h.app.modals.active = None;
    h.app.close_prompt_open = true;
    assert!(h.app.modal_window_open());

    let click = Pos2::new(400.0, 300.0);
    let mut handled = false;
    let ctx = egui::Context::default();
    for events in [
        vec![Event::PointerMoved(click)],
        vec![Event::PointerButton { pos: click, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() }],
    ] {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let app = &mut h.app;
        ctx.run_pass(raw, |c| {
            c.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(800.0, 600.0), egui::Sense::click_and_drag());
                handled |= app.handle_polygon_capture_input(ui, &resp, rect);
            }));
        }).textures_delta.clear();
    }
    assert!(!handled, "handle_polygon_capture_input must return false while modal_window_open() is true");
    assert!(
        h.app.draw_sketch.points.is_empty(),
        "capture click must be ignored while modal_window_open() is true"
    );
}

/// P2-6: Entering paused map rendering or modal-blocked state clears open map context and vertex menus.
#[test]
fn paused_and_modal_clear_open_map_and_vertex_menus() {
    let mut h = ResolveSnapHarness::new(WorkCrs::Epsg5187);
    h.app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    let fid = h
        .app
        .survey_tables
        .iter_mut()
        .find(|t| t.table == "feature_poly")
        .unwrap()
        .layer
        .add_unsaved_feature(
            "POLYGON ((200010 450000, 200030 450000, 200030 450020, 200010 450020, 200010 450000))".to_owned(),
            Default::default(),
        );
    h.app.active_tool = MapToolKind::Select;
    h.app.home_map.selected_shape = Some(("feature_poly".to_owned(), fid));
    let corner = [200_010.0, 450_000.0];
    let corner_px = w2s(h.canvas_rect, &h.app.home_map.viewport, corner);

    // Pause clears both select_menu_open and map_context_menu_open
    let items = h.app.build_select_context_menu(corner);
    assert!(!items.is_empty());
    h.app.store_select_context_menu(&h.ctx, [corner_px.x, corner_px.y], items.clone());
    h.app.map_context_menu_open = true;
    h.app.map_menu_sub_open = true;
    h.app.map_rendering_enabled = false;
    h.frame(vec![]);
    assert!(!h.app.home_map.select_menu_open, "paused rendering must clear select_menu_open");
    assert!(!h.app.map_context_menu_open, "paused rendering must clear map_context_menu_open");
    assert!(!h.app.map_menu_sub_open, "paused rendering must clear map_menu_sub_open");

    // Modal window open clears both select_menu_open and map_context_menu_open
    h.app.map_rendering_enabled = true;
    h.app.store_select_context_menu(&h.ctx, [corner_px.x, corner_px.y], items);
    h.app.map_context_menu_open = true;
    h.app.close_prompt_open = true;
    h.frame(vec![]);
    assert!(!h.app.home_map.select_menu_open, "modal_window_open must clear select_menu_open");
    assert!(!h.app.map_context_menu_open, "modal_window_open must clear map_context_menu_open");
}
