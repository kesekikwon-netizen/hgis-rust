//! UI polish regressions for uniform text draw buttons and floating borderless icons.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use strata_canvas2d::map_tools::MapToolKind;

use super::gui_ribbon_context_card::{context_tool_id, CONTROL_HEIGHT};
use crate::app_state::StrataAppState;

/// Counts non-empty rectangular frames (filled or stroked) intersecting `area`.
fn count_frame_rects(shapes: &[egui::epaint::ClippedShape], area: Rect) -> usize {
    let mut count = 0usize;
    for clipped in shapes {
        count += count_in_shape(&clipped.shape, area);
    }
    count
}

fn count_in_shape(shape: &egui::Shape, area: Rect) -> usize {
    match shape {
        egui::Shape::Rect(r) => {
            let visible = r.fill != Color32::TRANSPARENT
                || (r.stroke.width > 0.0 && r.stroke.color != Color32::TRANSPARENT);
            usize::from(visible && r.rect.intersects(area) && r.rect.width() >= 20.0 && r.rect.height() >= 20.0)
        }
        egui::Shape::Vec(v) => v.iter().map(|s| count_in_shape(s, area)).sum(),
        _ => 0,
    }
}

/// Every draw sub-toolbar action button must be a Korean text button with uniform width & height.
#[test]
fn draw_sub_toolbar_buttons_are_uniform_text_buttons() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = crate::app_state::MainTab::Map;
    app.active_tool = MapToolKind::DrawLine;
    app.edit_layer_key = Some("feature_line".to_owned());
    app.draw_sketch.points = vec![[100.0, 200.0]];

    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 400.0))),
        ..Default::default()
    };
    let mut out = egui::FullOutput::default();
    for _ in 0..2 {
        out = ctx.run_pass(input.clone(), |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    app.paint_draw_sub_toolbar(ctx, ui);
                });
            }));
        }); out.textures_delta.clear();
    }

    let expected = [
        ("select", "도형 선택"),
        ("easy_draw", "쉽게그리기"),
        ("draw_area", "조사구역"),
        ("draw_poly", "유구 면"),
        ("draw_line", "유구 선"),
        ("artifact", "유물 점"),
        ("check", "완료"),
        ("undo", "점 취소"),
        ("stop", "취소"),
        ("연속 그리기", "연속 그리기"),
        ("폴리곤 묶기", "폴리곤 묶기"),
        ("폴리곤 나누기", "폴리곤 나누기"),
        ("구간 분리", "구간 분리"),
        ("겹친 곳 지우기", "겹친 곳 지우기"),
        ("닫기", "닫기"),
    ];

    let mut sizes = Vec::new();
    for (id_key, label) in expected {
        let resp = ctx
            .read_response(context_tool_id(id_key))
            .unwrap_or_else(|| panic!("missing draw button {id_key} ({label})"));
        sizes.push((id_key, resp.rect.size()));
    }
    let first_size = sizes[0].1;
    assert!(
        first_size.x >= 90.0 && (first_size.y - CONTROL_HEIGHT).abs() < 0.5,
        "expected uniform text button width >= 90 and height {CONTROL_HEIGHT}, got {first_size:?}"
    );
    for (id_key, size) in &sizes {
        assert!(
            (size.x - first_size.x).abs() < 0.5 && (size.y - first_size.y).abs() < 0.5,
            "button {id_key} size {size:?} differs from uniform {first_size:?}"
        );
    }

    // Verify AccessKit labels exist as Korean text (not empty icon-only buttons).
    let update = out
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("accesskit tree");
    let labels: Vec<String> = update
        .nodes
        .iter()
        .filter_map(|(_, node)| node.label().map(str::to_owned))
        .collect();
    for (_, label) in expected {
        assert!(
            labels.iter().any(|l| l == label),
            "expected text label '{label}' in draw toolbar, saw: {labels:?}"
        );
    }
}

/// Ribbon chips have no rectangular border/box when idle, and reveal a rounded frame on hover.
#[test]
fn ribbon_chip_is_borderless_when_idle_and_framed_on_hover() {
    let app = StrataAppState::new_startup();
    let chip_rect = Rect::from_min_size(Pos2::new(40.0, 20.0), Vec2::new(62.0, 68.0));

    let run_with_pointer = |pos: Option<Pos2>| {
        let ctx = egui::Context::default();
        let mut out = egui::FullOutput::default();
        for step in 0..3 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0))),
                time: Some(f64::from(step) * 0.2),
                ..Default::default()
            };
            if let Some(p) = pos {
                input.events.push(egui::Event::PointerMoved(p));
            }
            out = ctx.run_pass(input, |ctx| {
                ctx.root_ui(|root_ui| egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(root_ui, |ui| {
                        ui.scope_builder(egui::UiBuilder::new().max_rect(chip_rect), |ui| {
                            let _ = app.draw_ribbon_chip(ui, "열기", false, false, false, false);
                        });
                    }));
            }); out.textures_delta.clear();
        }
        count_frame_rects(&out.shapes, chip_rect)
    };

    let idle_frames = run_with_pointer(None);
    assert_eq!(idle_frames, 0, "idle ribbon chip must have no rectangular box/border");

    let hover_frames = run_with_pointer(Some(chip_rect.center()));
    assert!(hover_frames >= 1, "hovered ribbon chip must show a rounded frame");
}

/// Map undo/redo icons are borderless when idle and reveal a rounded frame on hover.
#[test]
fn undo_pill_is_borderless_when_idle_and_framed_on_hover() {
    let undo_min = Pos2::new(20.0, 20.0);
    let undo_area = Rect::from_min_size(undo_min, Vec2::new(68.0, 34.0));
    let run_undo = |pos: Option<Pos2>| {
        let mut app = StrataAppState::new_startup();
        let ctx = egui::Context::default();
        let mut out = egui::FullOutput::default();
        for step in 0..3 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 200.0))),
                time: Some(f64::from(step) * 0.2),
                ..Default::default()
            };
            if let Some(p) = pos {
                input.events.push(egui::Event::PointerMoved(p));
            }
            out = ctx.run_pass(input, |ctx| {
                ctx.root_ui(|root_ui| egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(root_ui, |ui| {
                        let painter = ui.painter().clone();
                        app.paint_undo_redo_pill(ui, &painter, undo_min);
                    }));
            }); out.textures_delta.clear();
        }
        count_frame_rects(&out.shapes, undo_area)
    };
    assert_eq!(run_undo(None), 0, "idle undo/redo icons must have no rectangular box");
    assert!(
        run_undo(Some(Pos2::new(undo_min.x + 16.0, undo_min.y + 17.0))) >= 1,
        "hovered undo icon must show a frame"
    );
}
