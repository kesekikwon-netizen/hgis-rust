//! Regression tests for `region_map_labels` (all dense downtown dongs shown with zero drops,
//! clickable displaced callout pills) and fullscreen `지역` popup button visibility across viewports.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Pos2, RawInput, Rect, Vec2};
use strata_net::vworld_client::AdminBoundaryFeature;

use super::*;
use crate::app_state::StrataAppState;

fn square_feature(name: &str, cx: f64, cy: f64, half_deg: f64, code: &str) -> AdminBoundaryFeature {
    let ring = vec![
        [cx - half_deg, cy - half_deg],
        [cx + half_deg, cy - half_deg],
        [cx + half_deg, cy + half_deg],
        [cx - half_deg, cy + half_deg],
        [cx - half_deg, cy - half_deg],
    ];
    AdminBoundaryFeature {
        name: name.to_owned(),
        short_name: name.to_owned(),
        full_name: format!("경상북도 안동시 {name}"),
        code: code.to_owned(),
        bbox_wgs84: [cx - half_deg, cy - half_deg, cx + half_deg, cy + half_deg],
        polygons: vec![vec![ring]],
    }
}

#[test]
fn dense_downtown_dongs_all_receive_non_overlapping_labels_and_displaced_pills_hit_test() {
    // 10 large surrounding myeons + 25 tiny clustered downtown dongs (mirroring Andong-si).
    let mut features = Vec::new();
    for i in 0..10 {
        let ang = i as f64 * std::f64::consts::TAU / 10.0;
        let cx = 128.72 + 0.18 * ang.cos();
        let cy = 36.57 + 0.14 * ang.sin();
        features.push(square_feature(&format!("외곽면{i}"), cx, cy, 0.045, &format!("47170{i:03}")));
    }
    for i in 0..25 {
        let row = (i / 5) as f64 - 2.0;
        let col = (i % 5) as f64 - 2.0;
        let cx = 128.72 + col * 0.004;
        let cy = 36.57 + row * 0.003;
        features.push(square_feature(&format!("시내동{i}"), cx, cy, 0.0018, &format!("471701{i:02}")));
    }
    let layer = ProjectedAdminLayer::build(&features, false, false).expect("projected layer");
    let rect = Rect::from_min_size(Pos2::new(20.0, 50.0), Vec2::new(1100.0, 760.0));
    let controls = Rect::from_min_size(Pos2::new(rect.right() - 98.0, rect.top() + 6.0), Vec2::new(92.0, 22.0));
    let vp = RegionMapViewport::fit(layer.bounds_5179, rect.size());

    let planned = plan_region_labels(&layer, &vp, rect, controls, false);
    assert_eq!(planned.len(), 35, "every single outer myeon and tiny downtown dong must receive a label");
    for (i, a) in planned.iter().enumerate() {
        assert!(!a.rect.intersects(controls), "label {} overlaps zoom controls", layer.features[a.feat_idx].feature.name);
        for b in &planned[i + 1..] {
            assert!(
                !a.rect.intersects(b.rect),
                "labels {} and {} must not overlap: {:?} vs {:?}",
                layer.features[a.feat_idx].feature.name,
                layer.features[b.feat_idx].feature.name,
                a.rect,
                b.rect
            );
        }
    }
    // At least several tiny downtown dongs must displace cleanly with leader pills that hit-test back to themselves.
    let displaced = planned.iter().find(|p| p.displaced).expect("clustered tiny dongs displace cleanly");
    assert_eq!(hit_test_planned_label(&planned, displaced.rect.center()), Some(displaced.feat_idx));
}

#[test]
fn fullscreen_region_popup_fills_window_and_keeps_action_buttons_inside_screen() {
    for (w, h) in [(1920.0_f32, 1080.0_f32), (1280.0, 720.0), (640.0, 480.0), (480.0, 320.0)] {
        let mut app = StrataAppState::new_startup();
        app.ribbon.app_bar.region_popup_open = true;
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
        // Two passes mirror real desktop execution (pass 1 sizes new egui::Area; pass 2 paints visible).
        let mut out = ctx.run_pass(RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
            app.render_region_locator_popup(ctx);
        });
        out.textures_delta.clear();
        let mut out = ctx.run_pass(RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
            app.render_region_locator_popup(ctx);
        });
        out.textures_delta.clear();
        fn walk(shape: &egui::epaint::Shape, needle: &str) -> Option<Rect> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == needle => Some(Rect::from_min_size(t.pos, t.galley.size())),
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| walk(s, needle)),
                _ => None,
            }
        }
        let find_rect = |needle: &str| out.shapes.iter().find_map(|c| walk(&c.shape, needle));
        let move_r = find_rect("선택 지역으로 이동").expect("primary action button text");
        let close_r = find_rect("닫기").expect("close button text");
        assert!(screen.contains_rect(move_r), "{w}x{h}: action button clipped outside screen: {move_r:?}");
        assert!(screen.contains_rect(close_r), "{w}x{h}: close button clipped outside screen: {close_r:?}");
        let max_x = out.shapes.iter().map(|c| c.clip_rect.right()).fold(0.0_f32, f32::max);
        assert!(max_x >= w - 24.0, "{w}x{h}: fullscreen popup must span screen width (max_x={max_x})");
    }
}
