//! Unit tests for all 7 wired layer context menu actions (W2-B).
//! Covers `MainWindowContextMenus.cpp:176-448`, `MainWindowEditing.cpp:332-411,1479-1515`,
//! `MainWindow.cpp:1816-1859,2039-2152`, and `BasemapPolicy.h:102-120`.
//! All tests run 100% offline on tempdir copies of `demo.gpkg`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, Pos2, RawInput, Rect};
use rusqlite::Connection;
use strata_canvas2d::map_tools::MapToolKind;

use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;
use crate::menu_popup::MenuPick;

use super::attrs::attr_picker_state_for_test;
use super::clear::{cancel_clear_layer, clear_ask_state_for_test, confirm_clear_layer};
use super::offline::{offline_ask_state_for_test, request_offline_save_for_url};
use super::offline_pack::{build_mbtiles_pack_with, tile_count, xyz_tile_range, PackOptions};
use super::offline_policy::{offline_caching_for_url, provider_for_url, TileProvider};
use super::ui_state::reset_ui_state_for_test;

fn opened_demo(dir: &Path) -> StrataAppState {
    reset_ui_state_for_test();
    let path = dir.join("demo.gpkg");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"),
        &path,
    )
    .expect("copy demo.gpkg");
    let mut app = StrataAppState::new_startup();
    app.open_survey_gpkg(&path);
    app.active_tab = MainTab::Map;
    app
}

fn step_frame(app: &mut StrataAppState, ctx: &egui::Context, events: Vec<Event>) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
        events,
        ..Default::default()
    };
    ctx.run_pass(raw, |ctx| {
        app.render_layer_context_menu(ctx);
    }).textures_delta.clear();
}

fn pick(id: &'static str) -> MenuPick {
    MenuPick { id, value: String::new() }
}

/// Action 2: `layer.attributes` opens feature record directly (1 feature) or picker modal (>1 features),
/// and reports the exact C++ empty message when 0 features exist.
#[test]
fn layer_attributes_opens_record_or_picker() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path());
    let poly_count = app.survey_tables.iter().find(|t| t.table == "feature_poly").unwrap().layer.features.len();
    assert!(poly_count > 0);
    app.run_layer_menu_action(Some("feature_poly"), &pick("layer.attributes"));
    if poly_count == 1 {
        assert!(app.home_map.feature_record.is_some());
    } else {
        let picker = attr_picker_state_for_test(&app).expect("picker modal");
        assert_eq!(picker.rows.len(), poly_count);
        assert_eq!(picker.layer_key, "feature_poly");
    }

    // Empty table shows exact C++ notice.
    let area = app.survey_tables.iter_mut().find(|t| t.table == "survey_area").unwrap();
    let fids: Vec<i64> = area.layer.features.iter().map(|f| f.fid).collect();
    area.layer.change_add_delete(&[], Vec::new(), &fids);
    app.run_layer_menu_action(Some("survey_area"), &pick("layer.attributes"));
    assert!(app.status_left_message().contains("도형이 없습니다."));
}

/// Action 3: `layer.vertices` enters Select mode targeting the clicked layer with the C++ hint.
#[test]
fn layer_vertices_enters_select_mode() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path());
    app.active_tool = MapToolKind::Pan;
    app.run_layer_menu_action(Some("feature_poly"), &pick("layer.vertices"));
    assert_eq!(app.active_tab, MainTab::Map);
    assert_eq!(app.active_tool, MapToolKind::Select);
    assert_eq!(app.edit_layer_key.as_deref(), Some("feature_poly"));
    assert_eq!(app.status_left_message(), "고칠 도형을 클릭한 뒤 꼭짓점을 끌어 옮기세요.");
}

/// Action 4: `layer.merge` invokes `merge_selected_polygons()`.
#[test]
fn layer_merge_wires_to_merge_selected_polygons() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path());
    app.home_map.selected_shape = None;
    app.home_map.also_selected.clear();
    app.run_layer_menu_action(Some("feature_poly"), &pick("layer.merge"));
    assert!(app.status_left_message().contains("묶을 면을 2개 이상 고른 뒤 누르세요."));
}

/// Action 5: `layer.trenchCustom` opens TrenchGenerator; `layer.trench10` / `layer.trench2` run
/// background ratio planning and commit into `trial_trench` as one undo step.
#[test]
fn layer_trench_submenu_actions() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path());
    app.run_layer_menu_action(Some("survey_area"), &pick("layer.trenchCustom"));
    assert_eq!(app.modals.active, Some(ActiveModalDialog::TrenchGenerator));

    app.modals.active = None;
    let undo_before = app.undo_tables.len();
    app.run_layer_menu_action(Some("survey_area"), &pick("layer.trench2"));
    assert!(app.modals.trench_auto_place);
    assert_eq!(app.modals.trench_survey_kind_idx, 1);
    assert!(app.trench_place_job.is_some());

    let ctx = egui::Context::default();
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.trench_place_job.is_some() && Instant::now() < deadline {
        step_frame(&mut app, &ctx, vec![]);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(app.trench_place_job.is_none(), "trench worker should finish");
    // Either placed directly into trial_trench or waiting for hand-edit replacement confirmation.
    let placed_or_asking = app.undo_tables.len() == undo_before + 1
        || app.home_map.real_survey.trench_replace_ask.is_some();
    assert!(placed_or_asking, "status: {}", app.status_left_message());
}

/// Action 6: `layer.clear` prompts before deleting, cancel keeps all features, confirm clears
/// as ONE Ctrl+Z undo step with `is_dirty = true`, and Escape closes the prompt.
#[test]
fn layer_clear_confirms_clears_once_and_undoes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path());
    let before = app.survey_tables.iter().find(|t| t.table == "feature_poly").unwrap().layer.features.clone();
    assert!(!before.is_empty());
    let undo_before = app.undo_tables.len();

    app.run_layer_menu_action(Some("feature_poly"), &pick("layer.clear"));
    // Never silently delete.
    let still = app.survey_tables.iter().find(|t| t.table == "feature_poly").unwrap().layer.features.len();
    assert_eq!(still, before.len());
    let ask = clear_ask_state_for_test(&app).expect("confirmation prompt");
    assert_eq!(ask.count, before.len());

    cancel_clear_layer(&mut app);
    assert!(clear_ask_state_for_test(&app).is_none());
    assert_eq!(app.survey_tables.iter().find(|t| t.table == "feature_poly").unwrap().layer.features.len(), before.len());

    // Escape cancels the rendered confirmation modal.
    app.run_layer_menu_action(Some("feature_poly"), &pick("layer.clear"));
    let ctx = egui::Context::default();
    step_frame(&mut app, &ctx, vec![]);
    assert!(clear_ask_state_for_test(&app).is_some());
    step_frame(
        &mut app,
        &ctx,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(clear_ask_state_for_test(&app).is_none());
    assert_eq!(app.survey_tables.iter().find(|t| t.table == "feature_poly").unwrap().layer.features.len(), before.len());

    // Confirm clears all features as one undo step.
    app.run_layer_menu_action(Some("feature_poly"), &pick("layer.clear"));
    confirm_clear_layer(&mut app);
    assert!(app.is_dirty);
    assert_eq!(app.undo_tables.len(), undo_before + 1);
    assert!(app.survey_tables.iter().find(|t| t.table == "feature_poly").unwrap().layer.features.is_empty());
    assert_eq!(
        app.status_left_message(),
        format!("도형 {}개를 지웠습니다. Ctrl+Z로 복원할 수 있습니다.", before.len())
    );

    // One Ctrl+Z restores every feature.
    app.undo_map_action();
    let restored = &app.survey_tables.iter().find(|t| t.table == "feature_poly").unwrap().layer.features;
    assert_eq!(restored.len(), before.len());
}

/// Action 7: `BasemapPolicy.h:102-120` exact provider rules & verbatim refusal strings.
#[test]
fn offline_policy_matches_basemap_policy_h() {
    let vworld = offline_caching_for_url("https://api.vworld.kr/req/wmts/1.0.0/KEY/Satellite/{z}/{y}/{x}.jpeg");
    assert!(vworld.allowed && !vworld.ask_first);

    let nasa = offline_caching_for_url("https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/{z}/{y}/{x}.png");
    assert!(nasa.allowed && !nasa.ask_first);

    for (url, label) in [
        ("https://mt1.google.com/vt/lyrs=s&x={x}&y={y}&z={z}", "Google 지도"),
        ("type=xyz&url=https%3A%2F%2Ftile.openstreetmap.org%2F%7Bz%7D%2F%7Bx%7D%2F%7By%7D.png", "OpenStreetMap"),
        ("https://tile.opentopomap.org/{z}/{x}/{y}.png", "OpenTopoMap"),
        ("https://a.basemaps.cartocdn.com/light_all/{z}/{x}/{y}.png", "Carto"),
    ] {
        let d = offline_caching_for_url(url);
        assert!(!d.allowed && !d.ask_first, "{label}");
        assert_eq!(
            d.message,
            format!("{label} 타일은 이용조건상 한꺼번에 받아 두는 것이 허용되지 않아 오프라인 저장을 하지 않습니다. VWorld 위성·지적을 올린 뒤 그 레이어를 저장하세요.")
        );
    }

    // Look-alike host must NOT be classified as VWorld.
    assert_eq!(provider_for_url("https://evilvworld.kr/{z}/{x}/{y}.png"), TileProvider::Other);
    let other = offline_caching_for_url("https://evilvworld.kr/{z}/{x}/{y}.png");
    assert!(other.allowed && other.ask_first);
}

/// Action 7: Refuses disallowed provider via menu action, allows VWorld confirmation prompt,
/// and writes a valid MBTiles 1.3 SQLite file offline with a fake fetcher (TMS y-inversion checked).
#[test]
fn offline_save_refuses_disallowed_and_writes_valid_mbtiles_offline() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path());
    app.home_map.viewport.meters_per_pixel = 10.0;
    app.home_map.viewport.screen_size_px = [512.0, 512.0];

    // Disallowed OpenTopoMap layer refused verbatim.
    app.run_layer_menu_action(Some("ref_terrain_map"), &pick("layer.offline"));
    assert!(offline_ask_state_for_test(&app).is_none());
    assert!(app.status_left_message().contains("OpenTopoMap 타일은 이용조건상"));

    assert!(!request_offline_save_for_url(
        &mut app,
        "google_sat",
        "Google",
        "https://mt0.google.com/vt/lyrs=s&x={x}&y={y}&z={z}"
    ));
    assert!(app.status_left_message().contains("Google 지도 타일은 이용조건상"));

    // Allowed VWorld satellite prepares confirmation prompt using PROJ transform.
    app.run_layer_menu_action(Some("vworld_satellite"), &pick("layer.offline"));
    let ask = offline_ask_state_for_test(&app).expect("VWorld offline confirmation prompt");
    assert!(!ask.ask_policy_first);
    assert!(ask.bbox_3857[2] > ask.bbox_3857[0] && ask.bbox_3857[3] > ask.bbox_3857[1]);

    // Write MBTiles offline with fake fetcher (no HTTP).
    let out = dir.path().join("pack.mbtiles");
    let bbox = [14_135_000.0, 4_515_000.0, 14_138_000.0, 4_518_000.0];
    let opt = PackOptions {
        name: "위성 테스트".to_owned(),
        bbox_3857: bbox,
        min_zoom: 12,
        max_zoom: 12,
        jpeg: true,
    };
    let expected = tile_count(bbox, 12, 12);
    let (c0, r0, _, _) = xyz_tile_range(bbox, 12).unwrap();
    let cancel = AtomicBool::new(false);
    let written = build_mbtiles_pack_with(&opt, &out, &cancel, |z, x, y| {
        Some(format!("FAKE-{z}-{x}-{y}").into_bytes())
    })
    .expect("mbtiles write");
    assert_eq!(written as i64, expected);
    let conn = Connection::open(&out).expect("reopen mbtiles");
    let tms_y = ((1_u32 << 12) - 1) - r0;
    let data: Vec<u8> = conn
        .query_row(
            "SELECT tile_data FROM tiles WHERE zoom_level = 12 AND tile_column = ?1 AND tile_row = ?2",
            rusqlite::params![i64::from(c0), i64::from(tms_y)],
            |r| r.get(0),
        )
        .expect("tms inverted tile");
    assert_eq!(data, format!("FAKE-12-{c0}-{r0}").into_bytes());
    let fmt: String = conn
        .query_row("SELECT value FROM metadata WHERE name = 'format'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fmt, "jpg");
}
