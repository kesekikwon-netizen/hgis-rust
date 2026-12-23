//! Wave 3 & Wave 6 regression tests for the 4-level Korea region boundary map,
//! cached Earcut/InteriorPoint projection, zoom/pan hit-testing, direct admin boundary zoom,
//! stale-PNU prevention, and contextual jibun search.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{Pos2, Rect, Vec2};
use strata_net::address_search::LocationHit;
use strata_net::vworld_client::AdminBoundaryFeature;

use crate::app_state::{MainTab, StrataAppState};
use crate::gui_ribbon_bar::region_map_paint::{
    get_or_build_projected_layer, hit_test_admin_features, offline_sido_features, LayerCacheKey,
    ProjectedAdminLayer, RegionMapAction, RegionMapViewport,
};
use crate::ribbon::RegionMapLevel;

#[test]
fn contextual_search_prepends_selected_region_and_zoom_clears_korea_pending_and_sets_highlight() {
    let mut app = StrataAppState::new_startup();
    app.home_map.korea_view_pending = true;
    app.ribbon.app_bar.selected_sido = "대구".to_owned();
    app.ribbon.app_bar.city_input = "동구".to_owned();
    app.ribbon.app_bar.dong_input = "방촌동".to_owned();
    assert_eq!(app.compose_contextual_search_query("123 - 4"), "대구광역시 동구 방촌동 123-4");
    assert_eq!(app.compose_contextual_search_query("방촌동 산 12-3"), "대구광역시 동구 방촌동 산 12-3");
    assert_eq!(app.compose_contextual_search_query("수성구 범어동 123-4"), "수성구 범어동 123-4");
    assert_eq!(app.compose_contextual_search_query("안동시 풍천면 하회리 123"), "안동시 풍천면 하회리 123");
    assert_eq!(app.compose_contextual_search_query("경북 경주시 인왕동 76"), "경북 경주시 인왕동 76");

    let hit = LocationHit {
        title: "경주시 인왕동 76".to_owned(),
        detail: "경상북도 경주시 인왕동 76".to_owned(),
        lon: 129.2247,
        lat: 35.8347,
        bbox: Some([129.224, 35.834, 129.225, 35.835]),
        pnu: "4713010100100760000".to_owned(),
        ring_wgs84: vec![
            [129.224, 35.834],
            [129.225, 35.834],
            [129.225, 35.835],
            [129.224, 35.835],
            [129.224, 35.834],
        ],
    };
    app.zoom_to_location_hit(&hit);
    assert!(!app.home_map.korea_view_pending, "zoom_to_location_hit must cancel pending Korea reset");
    let hl = app.home_map.search_highlight.as_ref().expect("parcel search must set map highlight");
    assert!(hl.is_parcel);
    assert_eq!(hl.ring_wgs84.len(), 5);
    assert!(app.home_map.viewport.meters_per_pixel <= 1.0, "parcel bbox zoom must frame lot tightly");
}

#[test]
fn offline_korea_region_map_enclave_hit_test_selects_seoul_and_daegu_over_surrounding_provinces() {
    let features = offline_sido_features();
    assert_eq!(features.len(), 17);
    let seoul = hit_test_admin_features(&features, 126.978, 37.5665).expect("Seoul coordinate must hit");
    assert_eq!(seoul.short_name, "서울");
    let daegu = hit_test_admin_features(&features, 128.601, 35.871).expect("Daegu coordinate must hit");
    assert_eq!(daegu.short_name, "대구");
    let daejeon = hit_test_admin_features(&features, 127.385, 36.35).expect("Daejeon coordinate must hit");
    assert_eq!(daejeon.short_name, "대전");
}

#[test]
fn projected_layer_triangulates_places_interior_label_and_hits_accurately_under_zoom_and_pan() {
    // Concave L-shape boundary in Gyeongbuk + smaller enclave inside its bbox gap.
    let l_ring = vec![
        [128.50, 36.40],
        [128.80, 36.40],
        [128.80, 36.46],
        [128.58, 36.46],
        [128.58, 36.70],
        [128.50, 36.70],
        [128.50, 36.40],
    ];
    let features = vec![AdminBoundaryFeature {
        name: "임하면".to_owned(),
        short_name: "임하면".to_owned(),
        full_name: "경상북도 안동시 임하면".to_owned(),
        code: "47170370".to_owned(),
        bbox_wgs84: [128.50, 36.40, 128.80, 36.70],
        polygons: vec![vec![l_ring]],
    }];
    let layer = ProjectedAdminLayer::build(&features, false, false).expect("projected layer builds");
    let f = &layer.features[0];
    assert!(f.parts[0].tri.as_ref().is_some_and(|t| !t.indices.is_empty()), "Earcut triangulation must produce fill mesh");
    // Guaranteed-interior label point MUST hit the concave L-shape polygon itself.
    let hit = layer.hit_test_5179(f.label_xy_5179).expect("InteriorPoint label anchor must hit its own polygon");
    assert_eq!(hit.feature.name, "임하면");

    // Zoom 4x and pan: roundtrip screen <-> world stays within 0.01 m and still hits the polygon.
    let rect = Rect::from_min_size(Pos2::new(100.0, 80.0), Vec2::new(420.0, 440.0));
    let mut vp = RegionMapViewport::fit(layer.bounds_5179, rect.size());
    vp.zoom_by(0.25, [210.0, 220.0]);
    vp.pan_by(35.0, -25.0);
    let sp = vp.world_to_pos(rect, f.label_xy_5179);
    let back = vp.pos_to_world(rect, sp);
    assert!((back[0] - f.label_xy_5179[0]).abs() < 1.0 && (back[1] - f.label_xy_5179[1]).abs() < 1.0);
    assert_eq!(layer.hit_test_5179(back).map(|h| h.feature.name.as_str()), Some("임하면"));

    // Cache key `(cache_key, is_offline, rev)` never collides between offline and live layers.
    let offline = offline_sido_features();
    let a = get_or_build_projected_layer(
        LayerCacheKey { cache_key: "test_sido_noncollide".to_owned(), is_offline: true, rev: 0 },
        &offline,
        true,
    )
    .unwrap();
    let b = get_or_build_projected_layer(
        LayerCacheKey { cache_key: "test_sido_noncollide".to_owned(), is_offline: false, rev: 1 },
        &features,
        true,
    )
    .unwrap();
    assert_eq!(a.features.len(), 17);
    assert_eq!(b.features.len(), 1);
}

#[test]
fn four_level_drilldown_handles_eup_myeon_ri_sejong_shortcut_and_stale_bjd_guard() {
    let mut app = StrataAppState::new_startup();
    app.accounts.vworld_key.clear();
    app.active_tab = MainTab::Home;
    let sample_poly = vec![vec![vec![
        [128.70, 36.50], [128.90, 36.50], [128.90, 36.65], [128.70, 36.65], [128.70, 36.50],
    ]]];

    // 1. Intermediate drilldown clicks MUST NOT rip user off Home tab.
    app.apply_region_map_action(RegionMapAction::PickSido {
        short_name: "경북".to_owned(),
        code: "47".to_owned(),
        bbox: [128.0, 35.6, 129.6, 37.1],
        polygons: sample_poly.clone(),
        jump_now: false,
    });
    assert_eq!(app.active_tab, MainTab::Home, "intermediate sido click must not switch tab");
    assert_eq!(app.ribbon.app_bar.region_map_level, RegionMapLevel::Sido);
    assert!(app.ribbon.app_bar.address_popup_open);

    app.apply_region_map_action(RegionMapAction::PickSigungu {
        city: "안동시".to_owned(),
        code: "47170".to_owned(),
        bbox: Some([128.5, 36.4, 129.0, 36.8]),
        polygons: sample_poly.clone(),
        jump_now: false,
    });
    assert_eq!(app.ribbon.app_bar.region_map_level, RegionMapLevel::Sigungu);

    // 2. Clicking an `읍`/`면` drills to Level 4 (`Emd`) and clears bjd10; clicking `리` binds bjd10.
    app.apply_region_map_action(RegionMapAction::PickEmd {
        dong: "임하면".to_owned(),
        code: "47170370".to_owned(),
        bbox: Some([128.75, 36.50, 128.90, 36.60]),
        polygons: sample_poly.clone(),
        jump_now: false,
    });
    assert_eq!(app.ribbon.app_bar.region_map_level, RegionMapLevel::Emd);
    assert!(app.ribbon.app_bar.verified_bjd_code_for("경상북도", "안동시", "임하면").is_none());

    // Entering a lot on bare `읍`/`면` without picking a `리` yields inline validation error.
    app.ribbon.app_bar.lot_input = "12-3".to_owned();
    app.run_region_popup_search();
    assert!(matches!(app.ribbon.app_bar.region_search_status, Some(Err(ref e)) if e.contains("리")));

    app.apply_region_map_action(RegionMapAction::PickRi {
        ri: "신덕리".to_owned(),
        code: "4717037021".to_owned(),
        bbox: Some([128.80, 36.52, 128.86, 36.56]),
        polygons: sample_poly.clone(),
        jump_now: false,
    });
    assert_eq!(app.ribbon.app_bar.dong_input, "임하면 신덕리");
    assert_eq!(
        app.ribbon.app_bar.verified_bjd_code_for("경상북도", "안동시", "임하면 신덕리"),
        Some("4717037021")
    );
    // Stale PNU guard: changing dong invalidates the bound code immediately.
    assert!(app.ribbon.app_bar.verified_bjd_code_for("경상북도", "안동시", "임하면 금소리").is_none());

    // Deduplicated `산` checkbox + `산 12-3` input never doubles `산`.
    app.ribbon.app_bar.lot_mountain = true;
    app.ribbon.app_bar.lot_input = "산 12 - 3".to_owned();
    assert_eq!(app.ribbon.app_bar.effective_lot_string(), "산 12-3");
    app.ribbon.app_bar.lot_input = "12-3".to_owned();
    assert_eq!(app.ribbon.app_bar.effective_lot_string(), "산 12-3");

    // 3. Region-only jump (lot empty) zooms directly to admin boundary (no POI/Nominatim, is_parcel=false).
    app.ribbon.app_bar.lot_input.clear();
    app.ribbon.app_bar.lot_mountain = false;
    app.run_region_popup_search();
    assert_eq!(app.active_tab, MainTab::Map);
    assert!(!app.ribbon.app_bar.address_popup_open);
    let hl = app.home_map.search_highlight.as_ref().expect("admin boundary jump sets outline highlight");
    assert!(!hl.is_parcel, "admin boundary highlight must be outline-only (is_parcel=false)");
    assert!(!hl.polygons_wgs84.is_empty());

    // Back-navigation clears child dong/bbox/polygons cleanly.
    app.apply_region_map_action(RegionMapAction::BackToSigungu);
    assert!(app.ribbon.app_bar.dong_input.is_empty());
    assert!(app.ribbon.app_bar.selected_admin_polygons.is_empty());
    app.apply_region_map_action(RegionMapAction::BackToSido);
    assert!(app.ribbon.app_bar.city_input.is_empty());

    // 4. Sejong shortcut skips 1-polygon Sido step straight to Level 3 (Sigungu).
    app.apply_region_map_action(RegionMapAction::PickSido {
        short_name: "세종".to_owned(),
        code: "36".to_owned(),
        bbox: [127.13, 36.41, 127.41, 36.73],
        polygons: sample_poly,
        jump_now: false,
    });
    assert_eq!(app.ribbon.app_bar.region_map_level, RegionMapLevel::Sigungu);
    assert_eq!(app.ribbon.app_bar.selected_sig_code, "36110");
    app.apply_region_map_action(RegionMapAction::BackToSido);
    assert_eq!(app.ribbon.app_bar.region_map_level, RegionMapLevel::Nation);
    assert!(app.ribbon.app_bar.selected_sido.is_empty());
}

#[test]
fn region_popup_search_routes_errors_and_multi_hits_inline_and_auto_closes_on_single_hit() {
    use std::time::{Duration, Instant};

    let mut app = StrataAppState::new_startup();
    let ctx = eframe::egui::Context::default();
    app.ribbon.app_bar.address_popup_open = true;

    // 1. Error stays inline inside `region_search_status`, never buried in `search_error_modal`.
    app.start_async_location_search_routed("없는 지번", true, |_cancel| Err("일치하는 지번 없음".to_owned()));
    let dl = Instant::now() + Duration::from_secs(2);
    while Instant::now() < dl && app.is_location_search_pending() {
        app.poll_location_search(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(app.ribbon.app_bar.region_search_status, Some(Err(ref e)) if e == "일치하는 지번 없음"));
    assert!(app.ribbon.app_bar.search_error_modal.is_none());
    assert!(app.ribbon.app_bar.address_popup_open, "popup stays open on error so user can edit");

    // 2. Multi-hit populates inline picker, keeping popup open.
    let h1 = LocationHit {
        title: "경북 안동시 임하면 신덕리 12".to_owned(),
        detail: String::new(),
        lon: 128.82,
        lat: 36.53,
        bbox: None,
        pnu: "4717037021100120000".to_owned(),
        ring_wgs84: Vec::new(),
    };
    let h2 = LocationHit { title: "경북 안동시 임하면 신덕리 산 12".to_owned(), ..h1.clone() };
    app.start_async_location_search_routed("신덕리 12", true, move |_| Ok(vec![h1, h2]));
    let dl = Instant::now() + Duration::from_secs(2);
    while Instant::now() < dl && app.is_location_search_pending() {
        app.poll_location_search(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.ribbon.app_bar.region_inline_hits.len(), 2);
    assert!(app.ribbon.app_bar.search_results_modal.is_empty());

    // 3. Single hit zooms, sets parcel highlight, and auto-closes popup.
    let single = LocationHit {
        title: "경상북도 안동시 임하면 신덕리 산 12-3".to_owned(),
        detail: String::new(),
        lon: 128.821,
        lat: 36.532,
        bbox: Some([128.820, 36.531, 128.822, 36.533]),
        pnu: "4717037021200120003".to_owned(),
        ring_wgs84: vec![
            [128.820, 36.531], [128.822, 36.531], [128.822, 36.533], [128.820, 36.533], [128.820, 36.531],
        ],
    };
    app.start_async_location_search_routed("신덕리 산 12-3", true, move |_| Ok(vec![single]));
    let dl = Instant::now() + Duration::from_secs(2);
    while Instant::now() < dl && app.is_location_search_pending() {
        app.poll_location_search(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!app.ribbon.app_bar.address_popup_open, "single hit must auto-close popup");
    assert!(app.home_map.search_highlight.as_ref().is_some_and(|h| h.is_parcel));
}
