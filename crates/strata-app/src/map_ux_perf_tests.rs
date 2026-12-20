//! Regression tests for PERF-15(1) drag cancel on focus loss / Escape,
//! PERF-17 right-click context/vertex menu screen-bounds clamping, and
//! PERF-16(1) feature bbox pre-filtering for pick and box selection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};
use strata_canvas2d::map_tools::MapToolKind;
use strata_storage::gpkg_wkt::wkt_to_parts;

use crate::app_state::vertex_edit_geom::vertices;
use crate::app_state::{MainTab, StrataAppState};

const SCREEN_W: f32 = 1680.0;
const SCREEN_H: f32 = 960.0;

struct UxBench {
    app: StrataAppState,
    ctx: egui::Context,
    time: f64,
    focused: bool,
    _dir: tempfile::TempDir,
}

impl UxBench {
    fn new_survey() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("새조사.gpkg");
        let crs = strata_types::crs::WorkCrs::Epsg5187;
        strata_storage::gpkg::GpkgRepository::create_new_survey(&path, crs).unwrap();
        let mut app = StrataAppState::new_startup();
        app.start_new_survey_project_with_path("새조사", &path, crs);
        app.active_tab = MainTab::Map;
        app.home_map.real_survey.layer_visible.insert("위성지도 (VWorld)".to_owned(), false);
        app.left_layers.ensure_domain_layer(strata_types::schema::DomainLayerKey::FeaturePoly);
        let mut bench = Self { app, ctx: egui::Context::default(), time: 0.0, focused: true, _dir: dir };
        bench.frame(vec![]);
        bench.app.active_tool = MapToolKind::Select;
        bench
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.3;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SCREEN_W, SCREEN_H))),
            time: Some(self.time),
            focused: self.focused,
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        self.ctx.run_pass(raw, |ctx| {
            let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
        }).textures_delta.clear();
    }

    fn ground(&mut self, at: Pos2) -> [f64; 2] {
        self.frame(vec![Event::PointerMoved(at)]);
        self.app.home_map.cursor_world_xy
    }

    fn add_square(&mut self, a: Pos2, b: Pos2) -> i64 {
        let ([x0, y0], [x1, y1]) = (self.ground(a), self.ground(b));
        let wkt = format!("POLYGON (({x0} {y0}, {x1} {y0}, {x1} {y1}, {x0} {y1}, {x0} {y0}))");
        self.app
            .survey_tables
            .iter_mut()
            .find(|t| t.table == "feature_poly")
            .unwrap()
            .layer
            .add_unsaved_feature(wkt, BTreeMap::new())
    }

    fn button(&mut self, at: Pos2, button: PointerButton, pressed: bool) {
        self.frame(vec![Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::default() }]);
    }

    fn points_of(&self, table: &str, fid: i64) -> Vec<[f64; 2]> {
        let t = self.app.survey_tables.iter().find(|t| t.table == table).unwrap();
        let f = t.layer.features.iter().find(|f| f.fid == fid).unwrap();
        vertices(&wkt_to_parts(&f.wkt_geom).unwrap())
    }
}

/// PERF-15(1): Losing window focus (Alt+Tab) or pressing Escape during a vertex drag must cancel
/// without committing the dragged vertex position.
#[test]
fn vertex_drag_cancels_without_committing_on_focus_loss_and_escape() {
    let mut b = UxBench::new_survey();
    let corners = [pos2(700.0, 500.0), pos2(820.0, 500.0), pos2(840.0, 400.0), pos2(720.0, 380.0)];
    let ground: Vec<[f64; 2]> = corners.iter().map(|p| b.ground(*p)).collect();
    let ring: Vec<String> = ground.iter().chain(ground.first()).map(|p| format!("{} {}", p[0], p[1])).collect();
    let fid = b
        .app
        .survey_tables
        .iter_mut()
        .find(|t| t.table == "feature_poly")
        .unwrap()
        .layer
        .add_unsaved_feature(format!("POLYGON (({}))", ring.join(", ")), BTreeMap::new());
    b.app.home_map.selected_shape = Some(("feature_poly".to_owned(), fid));
    let before = b.points_of("feature_poly", fid);
    let undo_before = b.app.undo_tables.len();

    // Case A: focus loss (Alt+Tab) mid-drag cancels cleanly without committing.
    b.frame(vec![Event::PointerMoved(corners[1])]);
    b.button(corners[1], PointerButton::Primary, true);
    b.frame(vec![Event::PointerMoved(pos2(910.0, 560.0))]);
    assert!(b.app.home_map.held_vertex.is_some());
    b.focused = false;
    b.frame(vec![
        Event::WindowFocused(false),
        Event::PointerButton { pos: pos2(910.0, 560.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::default() },
    ]);
    assert!(b.app.home_map.held_vertex.is_none(), "focus loss clears held_vertex");
    assert_eq!(b.points_of("feature_poly", fid), before, "focus loss must not commit vertex move");
    assert_eq!(b.app.undo_tables.len(), undo_before);

    // Case B: Escape mid-drag cancels cleanly without committing and keeps Select tool.
    b.focused = true;
    b.frame(vec![Event::WindowFocused(true), Event::PointerMoved(corners[1])]);
    b.button(corners[1], PointerButton::Primary, true);
    b.frame(vec![Event::PointerMoved(pos2(920.0, 570.0))]);
    assert!(b.app.home_map.held_vertex.is_some());
    b.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::default() }]);
    assert!(b.app.home_map.held_vertex.is_none(), "Escape clears held_vertex");
    b.button(pos2(920.0, 570.0), PointerButton::Primary, false);
    assert_eq!(b.points_of("feature_poly", fid), before, "Escape must not commit vertex move");
    assert_eq!(b.app.undo_tables.len(), undo_before);
    assert_eq!(b.app.active_tool, MapToolKind::Select);
}

/// PERF-15(1): Losing window focus or pressing Escape during selection-box drag must cancel
/// without executing `select_in_box`.
#[test]
fn select_box_drag_cancels_without_selecting_on_focus_loss_and_escape() {
    let mut b = UxBench::new_survey();
    let _sq = b.add_square(pos2(700.0, 500.0), pos2(760.0, 440.0));
    assert!(b.app.all_selected().is_empty());

    // Case A: focus loss mid-box-drag.
    b.frame(vec![Event::PointerMoved(pos2(680.0, 540.0))]);
    b.button(pos2(680.0, 540.0), PointerButton::Primary, true);
    b.frame(vec![Event::PointerMoved(pos2(790.0, 420.0))]);
    assert!(b.app.home_map.select_box.is_some());
    b.focused = false;
    b.frame(vec![
        Event::WindowFocused(false),
        Event::PointerButton { pos: pos2(790.0, 420.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::default() },
    ]);
    assert!(b.app.home_map.select_box.is_none(), "focus loss clears select_box");
    assert!(b.app.all_selected().is_empty(), "focus loss must not commit box selection");

    // Case B: Escape mid-box-drag.
    b.focused = true;
    b.frame(vec![Event::WindowFocused(true), Event::PointerMoved(pos2(680.0, 540.0))]);
    b.button(pos2(680.0, 540.0), PointerButton::Primary, true);
    b.frame(vec![Event::PointerMoved(pos2(790.0, 420.0))]);
    assert!(b.app.home_map.select_box.is_some());
    let view_before = b.app.home_map.viewport.center_xy;
    b.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::default() }]);
    assert!(b.app.home_map.select_box.is_none(), "Escape clears select_box");
    // Moving while primary button is still physically held after Escape must not pan the map.
    b.frame(vec![Event::PointerMoved(pos2(830.0, 400.0))]);
    b.button(pos2(830.0, 400.0), PointerButton::Primary, false);
    assert!(b.app.all_selected().is_empty(), "Escape must not commit box selection");
    assert_eq!(b.app.home_map.viewport.center_xy, view_before, "post-cancel motion must not pan");
    assert_eq!(b.app.active_tool, MapToolKind::Select);
}

/// PERF-17: Map context menu and its submenu stay inside `screen_rect.shrink(4.0)` near bottom-right,
/// and the submenu flips left of the main menu when right space is insufficient.
#[test]
fn map_context_menu_and_submenu_stay_inside_screen_bounds_at_bottom_right() {
    let mut b = UxBench::new_survey();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(SCREEN_W, SCREEN_H)).shrink(4.0);
    b.app.map_context_menu_open = true;
    b.app.map_context_menu_pos = [SCREEN_W - 12.0, SCREEN_H - 12.0];
    b.frame(vec![]);
    b.frame(vec![]);
    let main_rect = b.ctx.memory(|m| m.area_rect(egui::Id::unique("ka_map_context_menu"))).expect("main menu rect");
    assert!(
        main_rect.left() >= bounds.left() - 0.5
            && main_rect.top() >= bounds.top() - 0.5
            && main_rect.right() <= bounds.right() + 0.5
            && main_rect.bottom() <= bounds.bottom() + 0.5,
        "main menu clipped outside bounds: rect={main_rect:?}, bounds={bounds:?}"
    );

    b.app.map_menu_sub_open = true;
    b.frame(vec![]);
    b.frame(vec![]);
    let sub_rect = b.ctx.memory(|m| m.area_rect(egui::Id::unique("ka_map_context_submenu"))).expect("submenu rect");
    assert!(
        sub_rect.left() >= bounds.left() - 0.5
            && sub_rect.top() >= bounds.top() - 0.5
            && sub_rect.right() <= bounds.right() + 0.5
            && sub_rect.bottom() <= bounds.bottom() + 0.5,
        "submenu clipped outside bounds: rect={sub_rect:?}, bounds={bounds:?}"
    );
    assert!(
        sub_rect.right() <= main_rect.left() + 4.0,
        "submenu should flip to left of main menu when right edge lacks space: sub={sub_rect:?}, main={main_rect:?}"
    );
}

/// PERF-17: Vertex context menu stays inside `screen_rect.shrink(4.0)` near bottom-right.
#[test]
fn vertex_menu_stays_inside_screen_bounds_at_bottom_right() {
    let mut b = UxBench::new_survey();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(SCREEN_W, SCREEN_H)).shrink(4.0);
    let fid = b.add_square(pos2(700.0, 500.0), pos2(760.0, 440.0));
    b.app.home_map.selected_shape = Some(("feature_poly".to_owned(), fid));
    let corner = b.points_of("feature_poly", fid)[0];
    let items = b.app.build_select_context_menu(corner);
    assert!(!items.is_empty());
    b.app.store_select_context_menu(&b.ctx, [SCREEN_W - 8.0, SCREEN_H - 8.0], items);
    b.frame(vec![]);
    b.frame(vec![]);
    let menu_rect = b.ctx.memory(|m| m.area_rect(egui::Id::unique("ka_select_context_menu"))).expect("select context menu rect");
    assert!(
        menu_rect.left() >= bounds.left() - 0.5
            && menu_rect.top() >= bounds.top() - 0.5
            && menu_rect.right() <= bounds.right() + 0.5
            && menu_rect.bottom() <= bounds.bottom() + 0.5,
        "vertex menu clipped outside bounds: rect={menu_rect:?}, bounds={bounds:?}"
    );
}

/// PERF-16(1): Feature bbox pre-filter narrows large tables to intersecting candidates, matches
/// exact GEOS pick and box selection (including holes and edits/undo), and invalidates on edits.
#[test]
fn bbox_prefilter_narrows_candidates_and_matches_exact_pick_and_box_select_across_edits() {
    let mut b = UxBench::new_survey();
    b.app.home_map.viewport.meters_per_pixel = 0.2;
    let tbl = b.app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap();
    for i in 0..400 {
        let ox = 250_000.0 + f64::from(i) * 50.0;
        let oy = 400_000.0;
        let wkt = format!("POLYGON (({ox} {oy}, {} {oy}, {} {}, {ox} {}, {ox} {oy}))", ox + 10.0, ox + 10.0, oy + 10.0, oy + 10.0);
        tbl.layer.add_unsaved_feature(wkt, BTreeMap::new());
    }
    let target_wkt = "POLYGON ((200000 350000, 200020 350000, 200020 350020, 200000 350020, 200000 350000), (200005 350005, 200015 350005, 200015 350015, 200005 350015, 200005 350005))".to_owned();
    let target_fid = tbl.layer.add_unsaved_feature(target_wkt, BTreeMap::new());

    let tbl_ref = b.app.survey_tables.iter().find(|t| t.table == "feature_poly").unwrap();
    let cands = b.app.feature_bbox_cache.candidate_indices(tbl_ref, [199_998.0, 349_998.0], [200_022.0, 350_022.0]);
    assert_eq!(cands.len(), 1, "bbox pre-filter must skip 400 distant features and keep only the target");

    // Pick inside outer ring (not hole) hits target; inside hole center (> 2m from hole edge) misses.
    assert_eq!(b.app.pick_at_work_xy([200_002.0, 350_002.0]), vec![("feature_poly".to_owned(), target_fid)]);
    assert!(b.app.pick_at_work_xy([200_010.0, 350_010.0]).is_empty());

    // Box select over target selects only target.
    b.app.select_in_box([199_999.0, 349_999.0], [200_003.0, 350_003.0], false);
    assert_eq!(b.app.all_selected(), vec![("feature_poly".to_owned(), target_fid)]);

    // Geometry edit + undo automatically invalidate the bbox cache.
    let moved_wkt = "POLYGON ((210000 360000, 210020 360000, 210020 360020, 210000 360020, 210000 360000))".to_owned();
    let tbl_mut = b.app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap();
    assert!(tbl_mut.layer.change_geometry(target_fid, moved_wkt));
    assert!(b.app.pick_at_work_xy([200_002.0, 350_002.0]).is_empty());
    assert_eq!(b.app.pick_at_work_xy([210_010.0, 360_010.0]), vec![("feature_poly".to_owned(), target_fid)]);

    let tbl_mut = b.app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap();
    assert!(tbl_mut.layer.undo());
    assert_eq!(b.app.pick_at_work_xy([200_002.0, 350_002.0]), vec![("feature_poly".to_owned(), target_fid)]);
}
