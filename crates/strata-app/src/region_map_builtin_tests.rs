//! Tests for bundled real Korea administrative boundaries (`data/korea_admin_boundaries.json`)
//! and auto-closing the full-screen `지역 · 지번 검색` popup on terminal region selection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Pos2, RawInput, Rect, Vec2};

use crate::app_state::{MainTab, StrataAppState};
use crate::gui_ribbon_bar::region_map_paint::{
    builtin_sigungu_features, hit_test_admin_features, offline_sido_features,
    paint_region_map_pane, RegionMapAction,
};
use crate::ribbon::RegionMapLevel;

#[test]
fn bundled_sido_features_are_real_polygons_and_hit_all_enclaves() {
    let features = offline_sido_features();
    assert_eq!(features.len(), 17);
    for f in &features {
        assert!(f.code.is_empty(), "KOSTAT codes must never leak into VWorld queries: {}", f.name);
        assert!(
            f.polygons[0][0].len() > 8,
            "expected real simplified polygon for {}, got {} pts",
            f.name,
            f.polygons[0][0].len()
        );
    }
    let checks = [
        ("서울", 126.978, 37.5665),
        ("인천", 126.705, 37.456),
        ("대전", 127.385, 36.350),
        ("세종", 127.289, 36.480),
        ("대구", 128.601, 35.871),
        ("광주", 126.851, 35.159),
        ("부산", 129.075, 35.179),
        ("울산", 129.311, 35.539),
        ("제주", 126.531, 33.499),
    ];
    for (want, lon, lat) in checks {
        let hit = hit_test_admin_features(&features, lon, lat)
            .unwrap_or_else(|| panic!("{want} ({lon}, {lat}) must hit"));
        assert_eq!(hit.short_name, want, "coord ({lon}, {lat}) hit {}", hit.short_name);
    }
}

#[test]
fn bundled_sigungu_features_include_gunwi_in_daegu_and_merge_jeonnam_gwangju() {
    let gb = builtin_sigungu_features("경상북도");
    for name in ["안동시", "경주시", "포항시 남구", "울릉군"] {
        assert!(gb.iter().any(|f| f.name == name), "missing {name} in 경북");
    }
    assert!(!gb.iter().any(|f| f.name == "군위군"), "군위군 belongs to 대구");
    assert!(gb.iter().all(|f| f.code.is_empty()));

    let dg = builtin_sigungu_features("대구광역시");
    assert_eq!(dg.len(), 9, "Daegu must have 9 districts incl. 군위군");
    assert!(dg.iter().any(|f| f.name == "군위군"));

    let gj = builtin_sigungu_features("광주광역시").len();
    let jn = builtin_sigungu_features("전라남도").len();
    let merged = builtin_sigungu_features("전남광주통합특별시").len();
    assert_eq!(merged, gj + jn);
}

#[test]
fn terminal_emd_and_ri_picks_zoom_and_close_fullscreen_popup_even_without_child_bbox() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Home;
    app.ribbon.app_bar.region_popup_open = true;
    app.ribbon.app_bar.address_popup_open = true;
    app.ribbon.app_bar.selected_sido = "대구".to_owned();
    app.ribbon.app_bar.city_input = "동구".to_owned();
    app.ribbon.app_bar.selected_admin_bbox = Some([128.60, 35.85, 128.75, 35.98]);

    app.apply_region_map_action(RegionMapAction::PickEmd {
        dong: "방촌동".to_owned(),
        code: String::new(),
        bbox: None,
        polygons: Vec::new(),
        jump_now: true,
    });
    assert_eq!(app.active_tab, MainTab::Map);
    assert!(!app.ribbon.app_bar.region_popup_open);
    assert!(!app.ribbon.app_bar.address_popup_open);

    // Repeat for terminal `리` with `bbox: None` relying on parent bbox fallback.
    app.active_tab = MainTab::Home;
    app.ribbon.app_bar.region_popup_open = true;
    app.ribbon.app_bar.address_popup_open = true;
    app.ribbon.app_bar.selected_sido = "경북".to_owned();
    app.ribbon.app_bar.city_input = "안동시".to_owned();
    app.ribbon.app_bar.selected_emd_name = "임하면".to_owned();
    app.ribbon.app_bar.selected_admin_bbox = Some([128.70, 36.48, 128.92, 36.64]);
    app.apply_region_map_action(RegionMapAction::PickRi {
        ri: "신덕리".to_owned(),
        code: "4717037021".to_owned(),
        bbox: None,
        polygons: Vec::new(),
        jump_now: true,
    });
    assert_eq!(app.active_tab, MainTab::Map);
    assert!(!app.ribbon.app_bar.region_popup_open);
    assert!(!app.ribbon.app_bar.address_popup_open);
}

#[test]
fn region_map_pane_renders_bundled_sigungu_canvas_without_waiting_for_network() {
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1024.0, 720.0));
    let mut items_len = 0usize;
    let mut run_once = || {
        let mut out = ctx.run_pass(RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
            egui::Area::new(egui::Id::unique("test_builtin_sigungu_area"))
                .fixed_pos(Pos2::ZERO)
                .show(ctx, |ui| {
                    let pane = paint_region_map_pane(
                        ui,
                        RegionMapLevel::Sido,
                        "경북",
                        "",
                        "",
                        "",
                        None,
                        false,
                        true,
                        Vec2::new(720.0, 620.0),
                    );
                    items_len = pane.items.len();
                });
        });
        out.textures_delta.clear();
        out
    };
    let _ = run_once();
    let out = run_once();
    fn has_nonempty_mesh(shape: &egui::epaint::Shape) -> bool {
        match shape {
            egui::epaint::Shape::Mesh(m) => !m.indices.is_empty(),
            egui::epaint::Shape::Vec(v) => v.iter().any(has_nonempty_mesh),
            _ => false,
        }
    }
    assert!(items_len >= 22, "expected bundled 경북 Si-Gun-Gu polygons, got {items_len}");
    assert!(
        out.shapes.iter().any(|c| has_nonempty_mesh(&c.shape)),
        "expected filled map polygon meshes immediately with zero VWorld key"
    );
}
