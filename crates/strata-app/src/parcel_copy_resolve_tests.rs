//! TDD regression tests for Item #18 cross-review findings P2-1, P2-2, P2-3, and P2-4.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
use strata_canvas2d::map_tools::MapToolKind;
use strata_canvas2d::viewport::ViewportTransform;
use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::WorkCrs;
use strata_types::schema::{DomainLayerKey, LegendGroup};

use crate::app_state::{MainTab, StrataAppState};
use crate::gui_tab_map::w2s;
use crate::left_layer_panel::LayerTreeEntry;
use crate::app_state::parcel_copy_keys::{detect_parcel_copy_action, ParcelKeyAction};
use crate::ref_vector::cadastral::CADASTRAL_KEY;

use super::{CopiedParcel, CADASTRAL_COPY_KEY, CADASTRAL_COPY_TITLE};

struct ResolveParcelHarness {
    app: StrataAppState,
    ctx: egui::Context,
    time: f64,
    canvas_rect: Rect,
    dir: tempfile::TempDir,
}

impl ResolveParcelHarness {
    fn new(work_crs: WorkCrs) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("resolve_parcel.gpkg");
        strata_storage::gpkg::GpkgRepository::create_new_survey(&path, work_crs).expect("create");
        let mut app = StrataAppState::new_startup();
        app.start_new_survey_project_with_path("resolve_parcel", &path, work_crs);
        app.active_tab = MainTab::Map;
        for e in app.left_layers.entries.clone() {
            if !matches!(e.group, LegendGroup::SurveyData) {
                app.home_map.real_survey.layer_visible.insert(e.label_ko, false);
            }
        }
        app.home_map.korea_view_pending = false;
        app.home_map.survey_view_pending = false;
        app.home_map.viewport = ViewportTransform::new([200_015.0, 450_005.0], 0.1, [1060.0, 680.0]);
        app.active_tool = MapToolKind::Select;
        let mut h = Self { app, ctx: egui::Context::default(), time: 0.0, canvas_rect: Rect::NOTHING, dir };
        h.frame(vec![], Modifiers::default());
        h.calibrate_canvas();
        h
    }

    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        self.time += 0.2;
        let mut evs = vec![Event::ModifiersChanged(modifiers)];
        evs.extend(events);
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
            time: Some(self.time),
            events: evs,
            ..Default::default()
        };
        let app = &mut self.app;
        self.ctx.run_ui(raw, |ui| {
            let _ = app.render_workspace_egui(ui);
        }).textures_delta.clear();
    }

    fn calibrate_canvas(&mut self) {
        let probe = Pos2::new(840.0, 500.0);
        self.frame(vec![Event::PointerMoved(probe)], Modifiers::default());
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

/// P2-1: Same-frame Ctrl release + repeat `Event::Paste` must not double-paste,
/// and `Event::Copy`/`Paste` with Alt or Shift modifiers must be ignored.
#[test]
fn detect_parcel_copy_blocks_same_frame_ctrl_release_repeat_and_alt_shift() {
    let (mut copy_h, mut paste_h) = (false, false);

    assert_eq!(
        detect_parcel_copy_action(&[Event::Paste("1-1".to_owned())], Modifiers::CTRL, &mut copy_h, &mut paste_h),
        Some(ParcelKeyAction::Paste)
    );
    assert!(paste_h);

    // Same frame: OS emits repeat Event::Paste while Ctrl is released before frame end (ctrl_now=false).
    assert_eq!(
        detect_parcel_copy_action(&[Event::Paste("1-1".to_owned())], Modifiers::NONE, &mut copy_h, &mut paste_h),
        None,
        "repeat Event::Paste on same frame as Ctrl release must not trigger a second paste"
    );

    // Next idle frame with Ctrl still up clears paste_held so a fresh Ctrl+V works.
    assert_eq!(detect_parcel_copy_action(&[], Modifiers::NONE, &mut copy_h, &mut paste_h), None);
    assert!(!paste_h);
    assert_eq!(
        detect_parcel_copy_action(&[Event::Paste("1-1".to_owned())], Modifiers::CTRL, &mut copy_h, &mut paste_h),
        Some(ParcelKeyAction::Paste)
    );

    // Reset and verify Alt / Shift modifiers block Event::Copy and Event::Paste.
    (copy_h, paste_h) = (false, false);
    assert_eq!(detect_parcel_copy_action(&[Event::Copy], Modifiers::CTRL | Modifiers::SHIFT, &mut copy_h, &mut paste_h), None);
    assert_eq!(detect_parcel_copy_action(&[Event::Copy], Modifiers::CTRL | Modifiers::ALT, &mut copy_h, &mut paste_h), None);
    assert_eq!(detect_parcel_copy_action(&[Event::Paste("x".to_owned())], Modifiers::CTRL | Modifiers::SHIFT, &mut copy_h, &mut paste_h), None);
    assert_eq!(detect_parcel_copy_action(&[Event::Paste("x".to_owned())], Modifiers::CTRL | Modifiers::ALT, &mut copy_h, &mut paste_h), None);
}

/// P2-2: `parcel_copy_keys_allowed` must return false when map rendering is paused,
/// vertex menu is open, vertex drag is active, or select box drag is active.
#[test]
fn parcel_copy_keys_blocked_when_paused_or_vertex_menu_or_drag_active() {
    let mut h = ResolveParcelHarness::new(WorkCrs::Epsg5187);
    assert!(h.app.parcel_copy_keys_allowed(&h.ctx));

    // Paused map rendering
    h.app.map_rendering_enabled = false;
    assert!(!h.app.parcel_copy_keys_allowed(&h.ctx), "paused rendering must block parcel keys");
    h.app.map_rendering_enabled = true;

    // Open vertex menu
    h.app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    let fid = h
        .app
        .survey_tables
        .iter_mut()
        .find(|t| t.table == "feature_poly")
        .unwrap()
        .layer
        .add_unsaved_feature(
            "POLYGON ((200010 450000, 200020 450000, 200020 450010, 200010 450010, 200010 450000))".to_owned(),
            BTreeMap::new(),
        );
    h.app.home_map.selected_shape = Some(("feature_poly".to_owned(), fid));
    let corner = [200_010.0, 450_000.0];
    let corner_px = w2s(h.canvas_rect, &h.app.home_map.viewport, corner);
    let items = h.app.build_select_context_menu(corner);
    assert!(!items.is_empty());
    h.app.store_select_context_menu(&h.ctx, [corner_px.x, corner_px.y], items);
    assert!(!h.app.parcel_copy_keys_allowed(&h.ctx), "open select menu must block parcel keys");
    h.app.home_map.select_menu_open = false;

    // Active vertex drag (`held_vertex`)
    h.frame(vec![Event::PointerMoved(corner_px)], Modifiers::default());
    h.frame(vec![Event::PointerButton { pos: corner_px, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() }], Modifiers::default());
    assert!(h.app.home_map.held_vertex.is_some());
    assert!(!h.app.parcel_copy_keys_allowed(&h.ctx), "held_vertex must block parcel keys");
    h.app.home_map.held_vertex = None;
    h.frame(vec![Event::PointerButton { pos: corner_px, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::default() }], Modifiers::default());

    // Active selection box drag (`select_box`)
    h.app.home_map.selected_shape = None;
    let bare = Pos2::new(h.canvas_rect.left() + 120.0, h.canvas_rect.top() + 120.0);
    h.frame(vec![Event::PointerMoved(bare)], Modifiers::default());
    h.frame(vec![Event::PointerButton { pos: bare, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() }], Modifiers::default());
    h.frame(vec![Event::PointerMoved(Pos2::new(bare.x + 40.0, bare.y + 40.0))], Modifiers::default());
    assert!(h.app.home_map.select_box.is_some());
    assert!(!h.app.parcel_copy_keys_allowed(&h.ctx), "select_box must block parcel keys");
}

/// P2-3a & P2-3b: Deduplicates repeated `CADASTRAL_KEY` selections and falls back per-item
/// when only some selected parcels match in the backing GPKG file.
#[test]
fn copy_selected_parcels_deduplicates_cadastral_and_falls_back_per_item() {
    let mut h = ResolveParcelHarness::new(WorkCrs::Epsg5187);
    // P2-3a: duplicate fid=1 in also_selected + selected_shape must copy only once
    // (exercise in-memory cadastral_parcels fallback where ref_vectors has no spec).
    h.app.home_map.real_survey.cadastral_parcels.push(crate::real_survey::RealCadastralParcel {
        jibun: "10-1".to_owned(),
        ring: sq(200_000.0, 450_000.0, 10.0),
        center: [200_005.0, 450_005.0],
    });
    h.app.home_map.selected_shape = Some((CADASTRAL_KEY.to_owned(), 1));
    h.app.home_map.also_selected = vec![(CADASTRAL_KEY.to_owned(), 1)];
    assert_eq!(h.app.copy_selected_parcels(), 1, "duplicate CADASTRAL_KEY fid must be deduplicated");

    // P2-3b: load two parcels via ref_vectors, then replace file keeping only parcel 1 ->
    // parcel 1 matches file with attributes, parcel 2 must fall back instead of disappearing.
    let file = h.dir.path().join("two_parcels.gpkg");
    let layout = TableLayout {
        table: "cadastral",
        epsg: 5187,
        kind: ShapeKind::Polygons,
        columns: &[("PNU", ColumnKind::Text), ("JIBUN", ColumnKind::Text)],
    };
    let rows = vec![
        Row { shapes: Shapes::Polygons(vec![vec![sq(200_000.0, 450_000.0, 10.0)]]), cells: vec![Cell::Text("1".to_owned()), Cell::Text("1-1".to_owned())] },
        Row { shapes: Shapes::Polygons(vec![vec![sq(200_020.0, 450_000.0, 10.0)]]), cells: vec![Cell::Text("2".to_owned()), Cell::Text("2-2".to_owned())] },
    ];
    write_new_table(&file, &layout, &mut rows.into_iter()).expect("write two");
    h.app.ref_vectors.run_at_once();
    h.app.show_cadastral_layer(file.clone(), None);
    for _ in 0..3 {
        h.frame(vec![], Modifiers::default());
    }
    std::fs::remove_file(&file).expect("remove old file");
    let one_row = vec![Row {
        shapes: Shapes::Polygons(vec![vec![sq(200_000.0, 450_000.0, 10.0)]]),
        cells: vec![Cell::Text("1".to_owned()), Cell::Text("1-1".to_owned())],
    }];
    write_new_table(&file, &layout, &mut one_row.into_iter()).expect("overwrite one");
    h.app.home_map.selected_shape = Some((CADASTRAL_KEY.to_owned(), 2));
    h.app.home_map.also_selected = vec![(CADASTRAL_KEY.to_owned(), 1)];
    let n = h.app.copy_selected_parcels();
    assert_eq!(n, 2, "unmatched second parcel must fall back to in-memory ring");
    assert_eq!(h.app.home_map.parcel_clipboard[0].attributes.get("JIBUN").map(String::as_str), Some("1-1"));
    assert!(h.app.home_map.parcel_clipboard[1].attributes.is_empty());
}

/// P2-3c: Copying from a cadastral `survey_tables` layer uses that layer's own label visibility.
#[test]
fn copy_survey_table_cadastral_uses_own_layer_label_visibility() {
    let mut h = ResolveParcelHarness::new(WorkCrs::Epsg5187);
    let mut layer = LayerEditBuffer::default();
    let fid = layer.add_unsaved_feature(
        "POLYGON ((200000 450000, 200010 450000, 200010 450010, 200000 450010, 200000 450000))".to_owned(),
        BTreeMap::from([("JIBUN".to_owned(), "9-9".to_owned())]),
    );
    h.app.survey_tables.push(SurveyFileTable {
        table: "ext_cadastral".to_owned(),
        srs_id: 5187,
        geometry_type: "POLYGON".to_owned(),
        columns: vec![("JIBUN".to_owned(), "TEXT".to_owned())],
        layer,
        baseline: Vec::new(),
    });
    h.app.left_layers.entries.push(LayerTreeEntry {
        layer_key: "ext_cadastral".to_owned(),
        label_ko: "외부 지적도".to_owned(),
        group: LegendGroup::Cadastral,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: true,
        snap_enabled: true,
        feature_count: 1,
    });
    h.app.home_map.real_survey.label_visible.insert(CADASTRAL_COPY_TITLE.to_owned(), true);
    h.app.home_map.real_survey.label_visible.insert("외부 지적도".to_owned(), false);
    h.app.home_map.selected_shape = Some(("ext_cadastral".to_owned(), fid));

    assert_eq!(h.app.copy_selected_parcels(), 1);
    assert!(!h.app.home_map.parcel_clipboard[0].labels, "must reflect source layer's label visibility, not CADASTRAL_COPY_TITLE");
}

/// P2-4: `paste_copied_parcels` rejects polygons containing a degenerate hole ring (`len < 4`)
/// while preserving valid polygons with valid holes (`len >= 4`).
#[test]
fn paste_rejects_degenerate_hole_ring_and_keeps_valid_hole() {
    let mut h = ResolveParcelHarness::new(WorkCrs::Epsg5187);
    let outer = sq(200_000.0, 450_000.0, 20.0);
    let bad_hole = vec![[200_005.0, 450_005.0], [200_010.0, 450_005.0], [200_005.0, 450_005.0]];
    h.app.home_map.parcel_clipboard = vec![CopiedParcel {
        polygons: vec![vec![outer.clone(), bad_hole]],
        crs_epsg: 5187,
        columns: vec![("JIBUN".to_owned(), "TEXT".to_owned())],
        attributes: BTreeMap::new(),
        color: [0, 0, 0],
        labels: true,
    }];
    assert_eq!(h.app.paste_copied_parcels(), 0, "degenerate <4-point hole ring must be rejected");

    let valid_hole = sq(200_005.0, 450_005.0, 5.0);
    h.app.home_map.parcel_clipboard = vec![CopiedParcel {
        polygons: vec![vec![outer, valid_hole]],
        crs_epsg: 5187,
        columns: vec![("JIBUN".to_owned(), "TEXT".to_owned())],
        attributes: BTreeMap::new(),
        color: [0, 0, 0],
        labels: true,
    }];
    assert_eq!(h.app.paste_copied_parcels(), 1, "valid outer + valid hole must paste");
    let tbl = h.app.survey_tables.iter().find(|t| t.table == CADASTRAL_COPY_KEY).expect("copy table");
    let parts = wkt_to_parts(&tbl.layer.features[0].wkt_geom).expect("valid wkt");
    let WkbGeometry::Polygon(rings) = &parts[0] else { panic!("polygon") };
    assert_eq!(rings.len(), 2, "outer ring and valid hole ring must both be preserved");
}
