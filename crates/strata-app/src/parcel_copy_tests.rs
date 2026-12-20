//! WU-13d (DP-04) TDD regression tests: cadastral parcel Ctrl+C / Ctrl+V copy & paste
//! Ported from `target/cpp-ref/tests/test_parcel_copy.cpp` and `test_parcel_copy_keys.cpp`
//! (`target/cpp-ref/src/app/KaParcelCopyKeys.cpp:18-63`, `src/core/ParcelClipboard.cpp:14-137`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};
use strata_canvas2d::map_tools::MapToolKind;
use strata_canvas2d::viewport::ViewportTransform;
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::WorkCrs;
use strata_types::schema::{DomainLayerKey, LegendGroup};

use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;
use crate::gui_tab_map::w2s;

const COPY_TITLE: &str = "지적도 · 복사한 필지";
const COPY_KEY: &str = "cadastral_copied";

struct ParcelHarness {
    app: StrataAppState,
    ctx: egui::Context,
    time: f64,
    canvas_rect: Rect,
    survey_path: std::path::PathBuf,
    dir: tempfile::TempDir,
}

impl ParcelHarness {
    fn new(work_crs: WorkCrs) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let survey_path = dir.path().join("parcel_copy.gpkg");
        strata_storage::gpkg::GpkgRepository::create_new_survey(&survey_path, work_crs).expect("create");
        let mut app = StrataAppState::new_startup();
        app.start_new_survey_project_with_path("parcel_copy", &survey_path, work_crs);
        app.active_tab = MainTab::Map;
        for e in app.left_layers.entries.clone() {
            if !matches!(e.group, LegendGroup::SurveyData) {
                app.home_map.real_survey.layer_visible.insert(e.label_ko, false);
            }
        }
        app.home_map.korea_view_pending = false;
        app.home_map.survey_view_pending = false;
        app.home_map.viewport = ViewportTransform::new([200_010.0, 450_005.0], 0.1, [1060.0, 680.0]);
        app.active_tool = MapToolKind::Select;
        let mut h = Self {
            app,
            ctx: egui::Context::default(),
            time: 0.0,
            canvas_rect: Rect::NOTHING,
            survey_path,
            dir,
        };
        h.frame(vec![], Modifiers::default());
        h.calibrate_canvas();
        h
    }

    fn add_received_cadastral(&mut self, name: &str, epsg: u32, polygons: Vec<Vec<Vec<[f64; 2]>>>, pnu: &str, jibun: &str) {
        use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
        let file = self.dir.path().join(format!("{name}.gpkg"));
        let layout = TableLayout {
            table: "cadastral",
            epsg,
            kind: ShapeKind::Polygons,
            columns: &[("PNU", ColumnKind::Text), ("JIBUN", ColumnKind::Text)],
        };
        let row = Row {
            shapes: Shapes::Polygons(polygons),
            cells: vec![Cell::Text(pnu.to_owned()), Cell::Text(jibun.to_owned())],
        };
        write_new_table(&file, &layout, &mut vec![row].into_iter()).expect("write cadastral");
        self.app.ref_vectors.run_at_once();
        self.app.show_cadastral_layer(file, None);
        for _ in 0..3 {
            self.frame(vec![], Modifiers::default());
        }
    }

    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) -> egui::FullOutput {
        self.time += 0.05;
        let mut evs = vec![Event::ModifiersChanged(modifiers)];
        evs.extend(events);
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
            time: Some(self.time),
            events: evs,
            ..Default::default()
        };
        let app = &mut self.app;
        { let mut out = self.ctx.run_ui(raw, |ui| {
            let _ = app.render_workspace_egui(ui);
        }); out.textures_delta.clear(); out }
    }

    fn calibrate_canvas(&mut self) {
        let probe = Pos2::new(840.0, 500.0);
        self.frame(vec![Event::PointerMoved(probe)], Modifiers::default());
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

    fn click_world(&mut self, world_xy: [f64; 2]) {
        self.time += 0.5;
        let pos = w2s(self.canvas_rect, &self.app.home_map.viewport, world_xy);
        self.frame(vec![Event::PointerMoved(pos)], Modifiers::default());
        self.frame(
            vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() }],
            Modifiers::default(),
        );
        self.frame(
            vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::default() }],
            Modifiers::default(),
        );
    }

    fn press_ctrl(&mut self, key: Key) {
        let ctrl = Modifiers::CTRL;
        self.frame(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: ctrl }], ctrl);
        self.frame(vec![Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: ctrl }], ctrl);
    }

    fn copy_count(&self) -> usize {
        self.app.survey_tables.iter().find(|t| t.table == COPY_KEY).map_or(0, |t| t.layer.features.len())
    }
}

fn square(x: f64, y: f64, s: f64) -> Vec<[f64; 2]> {
    vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s], [x, y]]
}

#[test]
fn select_and_ctrl_c_v_pastes_received_cadastral_parcel_with_attributes() {
    let mut h = ParcelHarness::new(WorkCrs::Epsg5187);
    h.add_received_cadastral("recv1", 5187, vec![vec![square(200_000.0, 450_000.0, 10.0)]], "4713010100100010001", "1-1");
    h.click_world([200_005.0, 450_005.0]);
    assert!(h.app.home_map.selected_shape.is_some(), "cadastral parcel must be selectable in Select mode");

    h.press_ctrl(Key::C);
    assert_eq!(h.app.status_left_message(), "지적 필지 1개를 복사했습니다. Ctrl+V 하면 같은 자리에 붙습니다.");
    h.press_ctrl(Key::V);
    assert_eq!(h.app.status_left_message(), "필지 1개를 같은 자리에 붙였습니다. 「지적도 · 복사한 필지」 줄에 있습니다.");
    assert_eq!(h.copy_count(), 1);

    let row = h.app.left_layers.entries.iter().find(|e| e.layer_key == COPY_KEY).expect("copy legend row");
    assert_eq!(row.label_ko, COPY_TITLE);
    assert_eq!(row.group, LegendGroup::Cadastral);
    assert!(row.read_only && row.snap_enabled);

    let table = h.app.survey_tables.iter().find(|t| t.table == COPY_KEY).expect("copy table");
    let feat = &table.layer.features[0];
    assert_eq!(feat.attributes.get("PNU").map(String::as_str), Some("4713010100100010001"));
    assert_eq!(feat.attributes.get("JIBUN").map(String::as_str), Some("1-1"));
    let parts = wkt_to_parts(&feat.wkt_geom).expect("wkt");
    assert!(matches!(parts.as_slice(), [WkbGeometry::Polygon(_)]));
}

#[test]
fn second_paste_appends_and_multipart_splits_into_single_polygons() {
    let mut h = ParcelHarness::new(WorkCrs::Epsg5187);
    h.add_received_cadastral(
        "multi",
        5187,
        vec![vec![square(200_000.0, 450_000.0, 10.0)], vec![square(200_020.0, 450_000.0, 10.0)]],
        "4713010100100010002",
        "2-2",
    );
    h.click_world([200_005.0, 450_005.0]);
    h.press_ctrl(Key::C);
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 2, "multipart parcel splits into one feature per part");
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 4, "second paste appends into the same copy layer");
    assert_eq!(h.app.left_layers.entries.iter().filter(|e| e.layer_key == COPY_KEY).count(), 1);
}

#[test]
fn paste_undo_and_redo_are_atomic_and_source_removal_preserves_copy() {
    let mut h = ParcelHarness::new(WorkCrs::Epsg5187);
    h.add_received_cadastral(
        "undo_src",
        5187,
        vec![vec![square(200_000.0, 450_000.0, 10.0)], vec![square(200_020.0, 450_000.0, 10.0)]],
        "4713010100100010003",
        "3-1",
    );
    h.click_world([200_005.0, 450_005.0]);
    h.press_ctrl(Key::C);
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 2);

    // Single Ctrl+Z removes all parts from the paste atomically; Ctrl+Y restores them
    h.press_ctrl(Key::Z);
    assert_eq!(h.copy_count(), 0);
    h.press_ctrl(Key::Y);
    assert_eq!(h.copy_count(), 2);

    // Removing the received cadastral layer keeps the copied layer intact
    h.app.remove_layers(&[crate::ref_vector::cadastral::CADASTRAL_KEY.to_owned()]);
    assert_eq!(h.copy_count(), 2);
}

#[test]
fn survey_shapes_are_not_copied_and_keep_existing_clipboard() {
    let mut h = ParcelHarness::new(WorkCrs::Epsg5187);
    h.add_received_cadastral("keep_cb", 5187, vec![vec![square(200_000.0, 450_000.0, 10.0)]], "4713010100100010004", "4-1");
    h.click_world([200_005.0, 450_005.0]);
    h.press_ctrl(Key::C);

    // Add and select a survey polygon, then press Ctrl+C -> rejected, old clipboard preserved
    if let Some(t) = h.app.survey_tables.iter_mut().find(|t| t.table == "feature_poly") {
        t.layer.add_unsaved_feature("POLYGON ((200025 450000, 200035 450000, 200035 450010, 200025 450010, 200025 450000))".to_owned(), Default::default());
    }
    h.app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    h.app.home_map.real_survey.layer_visible.insert("유구 (면)".to_owned(), true);
    h.click_world([200_030.0, 450_005.0]);
    h.press_ctrl(Key::C);
    assert_eq!(h.app.status_left_message(), "지적 필지를 도형선택으로 고른 뒤 Ctrl+C 하세요.");

    // Ctrl+V still pastes the previously copied cadastral parcel
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 1);
}

#[test]
fn holding_ctrl_v_pastes_once_and_non_select_or_focus_blocks_keys() {
    let mut h = ParcelHarness::new(WorkCrs::Epsg5187);
    h.add_received_cadastral("repeat_src", 5187, vec![vec![square(200_000.0, 450_000.0, 10.0)]], "4713010100100010005", "5-1");
    h.click_world([200_005.0, 450_005.0]);
    h.press_ctrl(Key::C);

    let ctrl = Modifiers::CTRL;
    h.frame(vec![Event::Key { key: Key::V, physical_key: None, pressed: true, repeat: false, modifiers: ctrl }], ctrl);
    for _ in 0..5 {
        h.frame(vec![Event::Key { key: Key::V, physical_key: None, pressed: true, repeat: true, modifiers: ctrl }], ctrl);
    }
    h.frame(vec![Event::Key { key: Key::V, physical_key: None, pressed: false, repeat: false, modifiers: ctrl }], ctrl);
    assert_eq!(h.copy_count(), 1, "auto-repeat must not paste multiple times");

    // Outside Select tool (Pan): Ctrl+V does nothing
    h.app.active_tool = MapToolKind::Pan;
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 1);

    // Modal open: Ctrl+V blocked even in Select tool
    h.app.active_tool = MapToolKind::Select;
    h.app.modals.active = Some(ActiveModalDialog::About);
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 1);
    h.app.modals.active = None;

    // Popup open: Ctrl+V blocked
    h.app.map_context_menu_open = true;
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 1);
    h.app.map_context_menu_open = false;

    // Text input focused (search bar via Ctrl+F): Ctrl+V blocked
    h.press_ctrl(Key::F);
    h.frame(vec![], Modifiers::default());
    assert!(h.ctx.egui_wants_keyboard_input(), "search field must hold keyboard focus");
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 1, "focused text field must block parcel paste");
}

#[test]
fn copy_survives_save_and_reopen_gpkg() {
    let mut h = ParcelHarness::new(WorkCrs::Epsg5187);
    h.add_received_cadastral("persist_src", 5187, vec![vec![square(200_000.0, 450_000.0, 10.0)]], "4713010100100010006", "6-1");
    h.click_world([200_005.0, 450_005.0]);
    h.press_ctrl(Key::C);
    h.press_ctrl(Key::V);
    assert_eq!(h.copy_count(), 1);

    assert!(h.app.save_survey_project(), "saving survey with copied parcels must succeed");
    let mut reopened = StrataAppState::new_startup();
    assert!(reopened.open_survey_gpkg(&h.survey_path), "reopening saved survey must succeed");
    let row = reopened.left_layers.entries.iter().find(|e| e.layer_key == COPY_KEY).expect("reopened copy row");
    assert_eq!(row.label_ko, COPY_TITLE);
    assert_eq!(row.group, LegendGroup::Cadastral);
    assert!(row.read_only && row.snap_enabled);
    let table = reopened.survey_tables.iter().find(|t| t.table == COPY_KEY).expect("reopened copy table");
    assert_eq!(table.layer.features.len(), 1);
    assert_eq!(table.layer.features[0].attributes.get("JIBUN").map(String::as_str), Some("6-1"));
}
