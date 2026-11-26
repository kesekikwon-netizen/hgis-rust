//! Async location search (mpsc + generation ID) and CRS reprojection tests (PERF-02 / D1-B06).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use eframe::egui;
use strata_engine::Transformer;
use strata_net::address_search::LocationHit;
use strata_types::crs::WorkCrs;

use crate::app_state::{MainTab, StrataAppState};

fn gyeongju_hit() -> LocationHit {
    LocationHit {
        title: "경주시 인왕동 76".to_owned(),
        detail: "경상북도 경주시 인왕동 76".to_owned(),
        lon: 129.2247,
        lat: 35.8347,
        bbox: None,
        pnu: "4713010100100760000".to_owned(),
    }
}

/// D1-B06: `zoom_to_location_hit` must reproject EPSG:4326 -> current `work_crs` via PROJ
/// (`strata_engine::Transformer`) for both EPSG:5187 and EPSG:5186 within 0.01 m.
#[test]
fn zoom_to_location_hit_reprojects_via_proj_for_5187_and_5186() {
    let hit = gyeongju_hit();
    for crs in [WorkCrs::Epsg5187, WorkCrs::Epsg5186] {
        let mut app = StrataAppState::new_startup();
        app.work_crs = crs;
        app.zoom_to_location_hit(&hit);

        let expected = Transformer::new(4326, crs.epsg_code())
            .unwrap()
            .transform([hit.lon, hit.lat])
            .unwrap();
        let got = app.home_map.viewport.center_xy;
        let dx = (got[0] - expected[0]).abs();
        let dy = (got[1] - expected[1]).abs();
        assert!(
            dx < 0.01 && dy < 0.01,
            "CRS {:?}: expected PROJ {:?}, got {:?} (err=({dx:.4}, {dy:.4}) m)",
            crs,
            expected,
            got
        );
        assert_eq!(app.active_tab, MainTab::Map);
    }
}

/// D1-B06: fallback tile center (`center_5187`) must be reprojected into EPSG:5186 when `work_crs` is 5186.
#[test]
fn region_locator_reprojects_tile_center_when_work_crs_is_5186() {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.ribbon.app_bar.selected_sido = "경북".to_owned();
    app.search_region_locator_address();

    let tile = crate::ribbon::PENINSULA_REGION_TILES
        .iter()
        .find(|t| t.name == "경북")
        .unwrap();
    let expected = Transformer::new(5187, 5186)
        .unwrap()
        .transform(tile.center_5187)
        .unwrap();
    let got = app.home_map.viewport.center_xy;
    assert!(
        (got[0] - expected[0]).abs() < 0.01 && (got[1] - expected[1]).abs() < 0.01,
        "expected 5186 {:?}, got {:?}",
        expected,
        got
    );
}

/// PERF-02: starting a location search returns immediately without blocking the UI thread,
/// and polling applies the result once the worker completes.
#[test]
fn async_location_search_does_not_block_ui_and_applies_on_poll() {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    let ctx = egui::Context::default();
    let gate = Arc::new(Barrier::new(2));
    let worker_gate = Arc::clone(&gate);

    let start = Instant::now();
    app.start_async_location_search_with("경주시 인왕동 76", move |_cancel| {
        worker_gate.wait();
        Ok(vec![gyeongju_hit()])
    });
    assert!(
        start.elapsed() < Duration::from_millis(200),
        "starting search must not block UI thread"
    );

    // Still running before barrier release.
    app.poll_location_search(&ctx);
    assert_eq!(
        app.home_map.draw_guide_message.as_deref(),
        Some("위치 검색 중: 경주시 인왕동 76")
    );

    gate.wait();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_location_search(&ctx);
        if app.home_map.draw_guide_message.as_deref() == Some("위치 이동: 경주시 인왕동 76") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        app.home_map.draw_guide_message.as_deref(),
        Some("위치 이동: 경주시 인왕동 76")
    );
}

/// PERF-02: a newer search bumps generation ID and discards stale responses from an earlier search.
#[test]
fn async_location_search_discards_stale_generation_response() {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    let ctx = egui::Context::default();

    let slow_release = Arc::new(Barrier::new(2));
    let slow_worker = Arc::clone(&slow_release);
    app.start_async_location_search_with("구검색", move |_cancel| {
        slow_worker.wait();
        Ok(vec![LocationHit {
            title: "오래된 결과".to_owned(),
            detail: String::new(),
            lon: 126.978,
            lat: 37.5665,
            bbox: None,
            pnu: String::new(),
        }])
    });

    // Second search supersedes the first immediately.
    let newest_hit = LocationHit {
        title: "최신 결과".to_owned(),
        detail: String::new(),
        lon: 129.2247,
        lat: 35.8347,
        bbox: None,
        pnu: String::new(),
    };
    app.start_async_location_search_with("신검색", move |_cancel| Ok(vec![newest_hit]));

    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_location_search(&ctx);
        if app.home_map.draw_guide_message.as_deref() == Some("위치 이동: 최신 결과") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        app.home_map.draw_guide_message.as_deref(),
        Some("위치 이동: 최신 결과")
    );
    let newest_center = app.home_map.viewport.center_xy;

    // Release the slow first worker and ensure polling never overwrites with stale result.
    slow_release.wait();
    std::thread::sleep(Duration::from_millis(40));
    app.poll_location_search(&ctx);
    assert_eq!(
        app.home_map.draw_guide_message.as_deref(),
        Some("위치 이동: 최신 결과")
    );
    assert_eq!(app.home_map.viewport.center_xy, newest_center);
}

/// PERF-02: if the worker panics / disconnects without sending, polling clears pending state
/// and shows an explicit error instead of waiting forever.
#[test]
fn async_location_search_handles_disconnected_worker_gracefully() {
    let mut app = StrataAppState::new_startup();
    let ctx = egui::Context::default();
    app.inject_disconnected_location_search_for_test();
    app.poll_location_search(&ctx);
    assert!(
        app.ribbon.app_bar.search_error_modal.is_some(),
        "disconnected worker must surface an error"
    );
    assert!(!app.is_location_search_pending());
}
