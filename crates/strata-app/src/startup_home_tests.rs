//! Regression tests confirming startup opens directly on `MainTab::Home` with no splash gate
//! (owner directive 2026-12-20) and keeps an opaque, decorated root OpenGL viewport on Windows.

use eframe::egui::{self, epaint::Shape};

use crate::app_state::{MainTab, StrataAppState};

fn collect_painted_texts(shape: &Shape, out: &mut Vec<String>) {
    match shape {
        Shape::Text(text) => out.push(text.galley.text().to_owned()),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_painted_texts(s, out)),
        _ => {}
    }
}

#[test]
fn startup_opens_directly_on_home_frame_one() {
    let mut app = StrataAppState::new_startup();
    assert_eq!(app.active_tab, MainTab::Home);
    let clear = eframe::App::clear_color(&app, &egui::Visuals::light());
    assert!(
        (clear[3] - 1.0).abs() < 1e-6,
        "root window clear_color must be opaque (alpha=1.0), got {clear:?}"
    );

    let ctx = egui::Context::default();
    let input = egui::RawInput {
        time: Some(0.0),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))),
        ..Default::default()
    };
    let mut workspace_rect = egui::Rect::NOTHING;
    let mut out = ctx.run_pass(input, |ctx| {
        workspace_rect = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out.textures_delta.clear();

    assert_eq!(app.active_tab, MainTab::Home);
    assert!(
        workspace_rect.width() > 0.0 && workspace_rect.height() > 0.0,
        "frame 1 must render the Home workspace directly"
    );
    assert_eq!(app.last_window_title, "Strata");

    let mut texts = Vec::new();
    out.shapes.iter().for_each(|clipped| collect_painted_texts(&clipped.shape, &mut texts));
    for expected in ["파일함", "새 조사", "조사 열기"] {
        assert!(
            texts.iter().any(|t| t.contains(expected)),
            "frame 1 must paint Home label {expected:?}; painted texts: {texts:?}"
        );
    }
    for forbidden in ["앱을 준비하고 있습니다", "잠시 후 홈 화면이 열립니다"] {
        assert!(
            !texts.iter().any(|t| t.contains(forbidden)),
            "frame 1 must not paint splash text {forbidden:?}; painted texts: {texts:?}"
        );
    }
    let emitted_transparent = out
        .viewport_output
        .values()
        .flat_map(|v| v.commands.iter())
        .any(|cmd| matches!(cmd, egui::ViewportCommand::Transparent(true)));
    assert!(!emitted_transparent, "frame 1 must not emit ViewportCommand::Transparent(true)");
}

#[test]
fn main_window_viewport_is_opaque_and_decorated() {
    let icon = std::sync::Arc::new(egui::IconData { rgba: vec![0; 4], width: 1, height: 1 });
    let viewport = crate::main_window_viewport(icon, true);
    assert_eq!(
        viewport.transparent,
        Some(false),
        "root OpenGL window must explicitly set transparent=false on Windows"
    );
    assert_ne!(
        viewport.decorations,
        Some(false),
        "root window must keep native decorations"
    );
    assert_eq!(viewport.maximized, Some(true));
}
