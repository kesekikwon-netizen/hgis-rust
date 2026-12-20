//! Wave 1 Track 1 regression tests: PERF-01, PERF-18.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use eframe::egui::{self, Pos2, RawInput, Rect, ViewportId};

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;

fn root_repaint_delay(out: &egui::FullOutput) -> Duration {
    out.viewport_output
        .get(&ViewportId::ROOT)
        .map_or(Duration::MAX, |v| v.repaint_delay)
}

fn raw_frame(time: f64) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        time: Some(time),
        ..Default::default()
    }
}

/// PERF-01: idle Home workspace must not request a 200ms (5Hz) debug repaint when
/// `KA_HGIS_DEBUG_REMOTE` is unset, while enabling it explicitly requests 200ms.
#[test]
fn idle_home_frame_requests_no_5hz_remote_debug_repaint() {
    assert!(!crate::debug_control::debug_remote_enabled());
    let mut app = StrataAppState::new_startup();
    app.home_map.facts_probed = true;
    let ctx = egui::Context::default();
    let mut out = ctx.run_pass(raw_frame(0.1), |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out.textures_delta.clear();
    for step in 2..=6 {
        out = ctx.run_pass(raw_frame(f64::from(step) * 0.1), |ctx| {
            let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
        }); out.textures_delta.clear();
    }
    assert!(
        root_repaint_delay(&out) > Duration::from_secs(1),
        "idle frame requested rapid repaint: {:?}",
        root_repaint_delay(&out)
    );

    let mut out_enabled = ctx.run_pass(raw_frame(0.8), |ctx| {
        app.poll_debug_remote_commands_when(ctx, true);
    }); out_enabled.textures_delta.clear();
    assert!(
        root_repaint_delay(&out_enabled) <= Duration::from_millis(250),
        "explicit remote debug must still schedule 200ms repaint, got {:?}",
        root_repaint_delay(&out_enabled)
    );
}

/// PERF-18: `PdfPreparing` modal must throttle repaint (~33ms) instead of spinning at 0ms.
#[test]
fn pdf_preparing_dialog_throttles_repaint_instead_of_zero_delay_spin() {
    let mut app = StrataAppState::new_startup();
    app.modals.active = Some(ActiveModalDialog::PdfPreparing);
    let ctx = egui::Context::default();
    let mut out = ctx.run_pass(raw_frame(0.1), |ctx| {
        crate::dialogs_modal::render_active_modal_dialogs(&mut app, ctx);
    }); out.textures_delta.clear();
    for step in 2..=6 {
        out = ctx.run_pass(raw_frame(f64::from(step) * 0.1), |ctx| {
            crate::dialogs_modal::render_active_modal_dialogs(&mut app, ctx);
        }); out.textures_delta.clear();
    }
    let delay = root_repaint_delay(&out);
    assert!(
        delay >= Duration::from_millis(10) && delay <= Duration::from_millis(100),
        "PdfPreparing must throttle repaint (~33ms, non-zero after 1-frame subtraction), got {delay:?}"
    );
}
