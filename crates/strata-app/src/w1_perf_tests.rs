//! Wave 1 Track 1 regression tests: PERF-01, PERF-13, PERF-14, PERF-18.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use eframe::egui::{self, Pos2, RawInput, Rect, ViewportId};

use crate::app_state::{MainTab, StrataAppState};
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
    let mut out = ctx.run(raw_frame(0.1), |ctx| {
        let _ = app.render_workspace_egui(ctx);
    });
    for step in 2..=6 {
        out = ctx.run(raw_frame(f64::from(step) * 0.1), |ctx| {
            let _ = app.render_workspace_egui(ctx);
        });
    }
    assert!(
        root_repaint_delay(&out) > Duration::from_secs(1),
        "idle frame requested rapid repaint: {:?}",
        root_repaint_delay(&out)
    );

    let out_enabled = ctx.run(raw_frame(0.8), |ctx| {
        app.poll_debug_remote_commands_when(ctx, true);
    });
    assert!(
        root_repaint_delay(&out_enabled) <= Duration::from_millis(250),
        "explicit remote debug must still schedule 200ms repaint, got {:?}",
        root_repaint_delay(&out_enabled)
    );
}

/// PERF-14: `new_startup()` must defer the 10km paleo sample pipeline until the Paleo tab is
/// first entered.
#[test]
fn startup_defers_paleo_sample_analysis_until_first_paleo_tab_visit() {
    let mut app = StrataAppState::new_startup();
    assert!(
        app.paleo_3d.last_paleo_output().is_none(),
        "startup must not run 10km paleo sample synchronously"
    );
    assert!(app.paleo_3d.imhof_slope_rgba.is_empty());

    app.open_studio_tab(MainTab::Paleo);
    assert!(app.paleo_3d.last_paleo_output().is_some());
    assert_eq!(app.paleo_3d.cross_section_rgba.len(), 320 * 120 * 4);
}

/// PERF-14: `gui_tab_paleo_map` must cache its `TextureHandle` across unchanged frames and only
/// re-upload when the Imhof overlay toggle or paleo output changes.
#[test]
fn paleo_map_preview_caches_texture_and_reuploads_on_imhof_toggle() {
    let mut app = StrataAppState::new_startup();
    app.open_studio_tab(MainTab::Paleo);
    let ctx = egui::Context::default();

    let out1 = ctx.run(raw_frame(0.1), |ctx| {
        let _ = app.render_workspace_egui(ctx);
    });
    assert!(
        !out1.textures_delta.set.is_empty(),
        "first Paleo frame must upload the preview texture"
    );

    let out2 = ctx.run(raw_frame(0.2), |ctx| {
        let _ = app.render_workspace_egui(ctx);
    });
    assert!(
        out2.textures_delta.set.is_empty() && out2.textures_delta.free.is_empty(),
        "unchanged Paleo frame must reuse cached texture without upload/free thrash: set={} free={}",
        out2.textures_delta.set.len(),
        out2.textures_delta.free.len()
    );

    app.paleo_3d.show_imhof_slope_overlay = !app.paleo_3d.show_imhof_slope_overlay;
    let out3 = ctx.run(raw_frame(0.3), |ctx| {
        let _ = app.render_workspace_egui(ctx);
    });
    assert!(
        !out3.textures_delta.set.is_empty(),
        "toggling Imhof overlay must refresh cached preview texture"
    );

    let out4 = ctx.run(raw_frame(0.4), |ctx| {
        let _ = app.render_workspace_egui(ctx);
    });
    assert!(
        out4.textures_delta.set.is_empty() && out4.textures_delta.free.is_empty(),
        "frame after Imhof toggle must settle back to zero texture uploads"
    );
}

/// PERF-18: `PdfPreparing` modal must throttle repaint (~33ms) instead of spinning at 0ms.
#[test]
fn pdf_preparing_dialog_throttles_repaint_instead_of_zero_delay_spin() {
    let mut app = StrataAppState::new_startup();
    app.modals.active = Some(ActiveModalDialog::PdfPreparing);
    let ctx = egui::Context::default();
    let mut out = ctx.run(raw_frame(0.1), |ctx| {
        crate::dialogs_modal::render_active_modal_dialogs(&mut app, ctx);
    });
    for step in 2..=6 {
        out = ctx.run(raw_frame(f64::from(step) * 0.1), |ctx| {
            crate::dialogs_modal::render_active_modal_dialogs(&mut app, ctx);
        });
    }
    let delay = root_repaint_delay(&out);
    assert!(
        delay >= Duration::from_millis(10) && delay <= Duration::from_millis(100),
        "PdfPreparing must throttle repaint (~33ms, non-zero after 1-frame subtraction), got {delay:?}"
    );
}
