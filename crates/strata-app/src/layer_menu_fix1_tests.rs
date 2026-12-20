//! Regression tests for W2-B-FIX1 (P1-1..P1-5, P2-1..P2-4).
//! Runs 100% offline on tempdir copies of `demo.gpkg`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, Pos2, RawInput, Rect};

use crate::app_state::{MainTab, StrataAppState};
use crate::menu_popup::MenuPick;

use super::clear::clear_ask_state_for_test;
use super::offline::{
    offline_ask_state_for_test, poll_and_render_offline, request_offline_save,
    request_offline_save_for_url, spawn_offline_pack_with,
};
use super::offline_pack::{build_mbtiles_pack_with, offline_tile_curl, PackOptions};
use super::offline_policy::{format_data_size, host_of, offline_caching_for_url, referer_for_url};
use super::trench::apply_trench_ratio;
use super::ui_state::{reset_ui_state_for_test, with_ui_state};

fn opened_demo(dir: &Path, name: &str) -> StrataAppState {
    reset_ui_state_for_test();
    let path = dir.join(name);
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

fn workspace_frame(app: &mut StrataAppState, ctx: &egui::Context, events: Vec<Event>) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
        events,
        ..Default::default()
    };
    ctx.run_pass(raw, |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }).textures_delta.clear();
}

/// P1-1: layer menu modals (`clear_ask`, `attr_picker`, `offline_ask`) set `modal_window_open()`
/// and block background shortcuts (`Delete`, `Escape`) inside `render_workspace_egui`.
#[test]
fn p1_1_modals_block_workspace_escape_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo.gpkg");
    let ctx = egui::Context::default();
    let first_fid = app
        .survey_tables
        .iter()
        .find(|t| t.table == "feature_poly")
        .unwrap()
        .layer
        .features[0]
        .fid;
    let count_before = app
        .survey_tables
        .iter()
        .find(|t| t.table == "feature_poly")
        .unwrap()
        .layer
        .features
        .len();
    app.home_map.selected_shape = Some(("feature_poly".to_owned(), first_fid));
    app.run_layer_menu_action(Some("feature_poly"), &MenuPick { id: "layer.clear", value: String::new() });
    assert!(app.modal_window_open());
    workspace_frame(&mut app, &ctx, vec![]);

    // Delete behind modal must NOT delete the selected shape.
    workspace_frame(
        &mut app,
        &ctx,
        vec![Event::Key {
            key: Key::Delete,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    let count_after_del = app
        .survey_tables
        .iter()
        .find(|t| t.table == "feature_poly")
        .unwrap()
        .layer
        .features
        .len();
    assert_eq!(count_after_del, count_before);

    // Escape closes the modal without clearing features.
    workspace_frame(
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
    assert!(!app.modal_window_open());
    assert_eq!(
        app.survey_tables
            .iter()
            .find(|t| t.table == "feature_poly")
            .unwrap()
            .layer
            .features
            .len(),
        count_before
    );
}

/// P1-2: VWorld receives `Referer: https://localhost`; Daedongyeojido / NASA GIBS / OpenTopoMap do NOT.
#[test]
fn p1_2_referer_only_sent_to_vworld() {
    let vworld = "https://api.vworld.kr/req/wmts/1.0.0/FAKE/Satellite/10/1/2.jpeg";
    let ngii = "https://map.ngii.go.kr/spcemapserver/korea_old_map/ows?SERVICE=WMS";
    let nasa = "https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/10/1/2.png";
    let otm = "https://tile.opentopomap.org/10/1/2.png";
    assert_eq!(referer_for_url(vworld), "https://localhost");
    assert_eq!(referer_for_url(ngii), "");
    assert_eq!(referer_for_url(nasa), "");
    assert_eq!(referer_for_url(otm), "");

    let dest = Path::new("tile.png");
    let has_referer = |url: &str| {
        offline_tile_curl(url, dest)
            .get_args()
            .any(|a| a.to_string_lossy().to_ascii_lowercase().contains("referer:"))
    };
    assert!(has_referer(vworld));
    assert!(!has_referer(ngii));
    assert!(!has_referer(nasa));
    assert!(!has_referer(otm));
}

/// P1-3: Non-WebMercator tile layers (`ref_history_1919`, EPSG:5179) are rejected cleanly.
#[test]
fn p1_3_rejects_non_web_mercator_grid() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo.gpkg");
    assert!(!request_offline_save(&mut app, "ref_history_1919"));
    assert!(offline_ask_state_for_test(&app).is_none());
    assert!(app.status_left_message().contains("EPSG:3857"));
}

/// P1-4: Refuses save without survey folder (no temp_dir fallback), blocks concurrent second job,
/// and cancels/ignores stale job on survey switch.
#[test]
fn p1_4_offline_job_lifecycle_and_no_temp_fallback() {
    let mut no_survey = StrataAppState::new_startup();
    reset_ui_state_for_test();
    assert!(!request_offline_save_for_url(
        &mut no_survey,
        "vworld_satellite",
        "위성지도",
        "https://api.vworld.kr/req/wmts/1.0.0/FAKE/Satellite/10/1/2.jpeg"
    ));
    assert!(no_survey.status_left_message().contains("먼저 조사 파일을 열거나 저장"));

    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo1.gpkg");
    app.home_map.viewport.meters_per_pixel = 10.0;
    app.home_map.viewport.screen_size_px = [256.0, 256.0];
    assert!(request_offline_save(&mut app, "vworld_satellite"));
    let ask = offline_ask_state_for_test(&app).expect("ask");
    let out = dir.path().join("slow.mbtiles");
    let release = Arc::new(AtomicBool::new(false));
    let release_worker = Arc::clone(&release);
    assert!(spawn_offline_pack_with(&mut app, ask, out, move |z, x, y| {
        let start = Instant::now();
        while !release_worker.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        Some(format!("T-{z}-{x}-{y}").into_bytes())
    }));

    // Second job refused while first is active.
    assert!(!request_offline_save(&mut app, "vworld_satellite"));
    assert!(app.status_left_message().contains("이미 오프라인 지도를 저장하고 있습니다"));

    // Switching survey cancels the in-flight job and clears it.
    let cancel_flag = with_ui_state(&app, |st| Arc::clone(&st.offline_job.as_ref().unwrap().cancel));
    app.survey_path = Some(dir.path().join("demo2.gpkg"));
    let ctx = egui::Context::default();
    poll_and_render_offline(&mut app, &ctx);
    assert!(cancel_flag.load(Ordering::Relaxed));
    assert!(with_ui_state(&app, |st| st.offline_job.is_none()));
    release.store(true, Ordering::Relaxed);
}

/// P1-5: Existing MBTiles file survives intact when a rebuild fails or is cancelled mid-way.
#[test]
fn p1_5_existing_file_survives_failed_replace() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("existing.mbtiles");
    let original = b"KEEP-EXISTING-MBTILES-DATA".to_vec();
    std::fs::write(&out, &original).unwrap();

    let opt = PackOptions {
        name: "위성".to_owned(),
        bbox_3857: [14_135_000.0, 4_515_000.0, 14_138_000.0, 4_518_000.0],
        min_zoom: 12,
        max_zoom: 12,
        jpeg: true,
    };
    let cancel = AtomicBool::new(false);
    let err = build_mbtiles_pack_with(&opt, &out, &cancel, |_, _, _| None).unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(std::fs::read(&out).unwrap(), original);
    // No leftover .tmp or .bak files in parent dir.
    let names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["existing.mbtiles".to_owned()]);
}

/// P2-1: Multi-byte UTF-8 Korean strings never panic in `host_of` / `offline_caching_for_url`.
#[test]
fn p2_1_utf8_korean_urls_do_not_panic() {
    assert_eq!(host_of("위성지도"), "");
    assert_eq!(host_of("지도=가나다&설명=테스트"), "");
    assert_eq!(host_of("한글https://api.vworld.kr/{z}/{x}/{y}.png"), "api.vworld.kr");
    assert!(offline_caching_for_url("위성지도").ask_first);
}

/// P2-3: Data size formatting uses KB / MB / GB cleanly.
#[test]
fn p2_3_formats_data_size_units() {
    assert_eq!(format_data_size(512), "512 B");
    assert_eq!(format_data_size(20 * 1024), "20 KB");
    assert_eq!(format_data_size(5 * 1024 * 1024), "5 MB");
    assert_eq!(format_data_size(2 * 1024 * 1024 * 1024), "2 GB");
}

/// P2-4: `apply_trench_ratio` validates only the clicked `area_key` (not fallback `survey_area`).
#[test]
fn p2_4_trench_ratio_checks_only_clicked_area_key() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo.gpkg");
    assert!(app.survey_tables.iter().any(|t| t.table == "survey_area" && !t.layer.features.is_empty()));
    app.trench_place_job = None;
    apply_trench_ratio(&mut app, "survey_area_2", 10.0);
    assert!(app.trench_place_job.is_none());
    assert!(app.status_left_message().contains("먼저 조사구역을 그린 뒤"));
}
