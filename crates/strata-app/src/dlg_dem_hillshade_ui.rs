//! Modal UI rendering for D3-12 DEM hillshade (`MainWindow.cpp:1707-1774`).

use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, Vec2};
use strata_engine::HillshadeMode;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::{
    primary_cta_button, render_strata_modal_header, secondary_modal_button, ActiveModalDialog,
};
use crate::gui_theme_fonts::ui_colors;

pub(crate) fn render_dem_hillshade(app: &mut StrataAppState, ctx: &egui::Context, open: &mut bool) {
    let running = app.poll_dem_hillshade_job();
    if app.modals.active != Some(ActiveModalDialog::DemHillshade) {
        *open = false;
        return;
    }
    let mut start_clicked = false;
    let mut cancel_clicked = false;
    let size = [460.0_f32.min(ctx.content_rect().width() - 32.0), 270.0];
    egui::Modal::new(egui::Id::unique("ka_modal_dem_hillshade"))
        .backdrop_color(Color32::from_black_alpha(70))
        .frame(ui_colors::active_window_frame(&ctx.global_style()))
        .show(ctx, |ui| {
            ui.set_width(size[0]);
            render_strata_modal_header(ui, "지형분석 — DEM 음영기복 만들기", open);
            ui.label(
                egui::RichText::new(format!("DEM: {}", app.modals.dem_hillshade.dem_path.display()))
                    .size(11.5)
                    .color(ui_colors::ink_muted()),
            );
            ui.add_space(6.0);
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal(|ui| {
                    ui.label("방식:");
                    ui.radio_value(&mut app.modals.dem_hillshade.mode, HillshadeMode::Multi, "다중광원");
                    ui.radio_value(&mut app.modals.dem_hillshade.mode, HillshadeMode::Single, "단방향");
                });
                let single = app.modals.dem_hillshade.mode == HillshadeMode::Single;
                ui.add_enabled_ui(single, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("방위각 (0~360°):");
                        ui.add(
                            egui::DragValue::new(&mut app.modals.dem_hillshade.azimuth_deg)
                                .range(0.0..=360.0)
                                .speed(1.0),
                        );
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("고도각 (1~90°):");
                    ui.add(
                        egui::DragValue::new(&mut app.modals.dem_hillshade.altitude_deg)
                            .range(1.0..=90.0)
                            .speed(1.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Z 계수 (0.01~50):");
                    ui.add(
                        egui::DragValue::new(&mut app.modals.dem_hillshade.z_factor)
                            .range(0.01..=50.0)
                            .speed(0.1),
                    );
                });
            });
            if !app.modals.dem_hillshade.status.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(&app.modals.dem_hillshade.status)
                        .size(11.5)
                        .color(ui_colors::ink_muted()),
                );
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close_lbl = if running { "취소" } else { "닫기" };
                let close_btn = secondary_modal_button(egui::RichText::new(close_lbl))
                    .min_size(Vec2::new(64.0, 28.0));
                cancel_clicked = ui.add(close_btn).clicked();
                let run_btn = primary_cta_button(egui::RichText::new("음영 만들기"))
                    .min_size(Vec2::new(110.0, 28.0));
                start_clicked = ui.add_enabled(!running, run_btn).clicked();
            });
        });
    cancel_clicked |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if start_clicked {
        app.start_dem_hillshade_job();
    }
    if cancel_clicked || !*open {
        if app.modals.dem_hillshade.running {
            *open = true;
            app.modals.dem_hillshade.cancel.store(true, Ordering::Release);
            app.modals.dem_hillshade.status = "음영기복 생성을 취소하는 중…".to_owned();
        } else {
            *open = false;
        }
    }
    if app.modals.dem_hillshade.running {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}
