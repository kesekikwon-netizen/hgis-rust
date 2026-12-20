//! Regression tests for window title viewport command deduplication.
//!
//! Calling `ViewportCommand::Title` every frame triggers Win32 `SetWindowTextW` / `WM_NCPAINT`
//! on every repaint (`winit-0.30.13/src/platform_impl/windows/window.rs:114-119`), which flickers
//! the non-client frame during tile loading and download gauge ticks. C++ `refreshWindowTitle`
//! (`target/cpp-ref/src/app/MainWindowSession.cpp:1327-1335`) updates the title only on change.

use eframe::egui;

use crate::app_state::StrataAppState;

fn title_commands(out: &egui::FullOutput) -> Vec<String> {
    out.viewport_output
        .values()
        .flat_map(|v| v.commands.iter())
        .filter_map(|cmd| match cmd {
            egui::ViewportCommand::Title(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn viewport_title_command_is_emitted_only_when_title_changes() {
    let mut app = StrataAppState::new_startup();
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        ..Default::default()
    };

    let mut out1 = ctx.run_pass(input.clone(), |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out1.textures_delta.clear();
    assert_eq!(title_commands(&out1), vec!["Strata".to_owned()]);

    let mut out2 = ctx.run_pass(input.clone(), |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out2.textures_delta.clear();
    assert!(
        title_commands(&out2).is_empty(),
        "unchanged frame must not emit SetWindowTextW title command"
    );

    app.is_dirty = true;
    let mut out3 = ctx.run_pass(input.clone(), |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out3.textures_delta.clear();
    assert_eq!(title_commands(&out3), vec!["Strata *".to_owned()]);

    let mut out4 = ctx.run_pass(input, |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out4.textures_delta.clear();
    assert!(
        title_commands(&out4).is_empty(),
        "subsequent dirty frame with same title must not resend title command"
    );
}
