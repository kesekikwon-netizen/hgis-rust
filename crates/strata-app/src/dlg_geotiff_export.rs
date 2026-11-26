//! Progress/cancel modal for R7 「GeoTIFF 내보내기」 (matching `dlg_pdf_preparing.rs` UI style).

use std::sync::atomic::Ordering;

use eframe::egui::{self, Color32, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::dialogs_modal::render_strata_modal_header;

pub(crate) fn render_geotiff_exporting(
    app: &mut StrataAppState,
    ctx: &egui::Context,
    open: &mut bool,
) {
    if !app.poll_geotiff_export_job() {
        *open = false;
        return;
    }
    let words = if app.modals.geotiff_export.words.is_empty() {
        "GeoTIFF 지도 영상을 생성하는 중…".to_owned()
    } else {
        app.modals.geotiff_export.words.clone()
    };
    let canceling = app.modals.geotiff_export.cancel.load(Ordering::Acquire);
    let mut cancel_clicked = false;
    let size = [
        440.0_f32.min(ctx.screen_rect().width() - 32.0),
        132.0_f32.min(ctx.screen_rect().height() - 32.0),
    ];
    egui::Modal::new(egui::Id::new("ka_modal_geotiff_export"))
        .backdrop_color(Color32::TRANSPARENT)
        .frame(egui::Frame::window(&ctx.style()))
        .show(ctx, |ui| {
            ui.set_width(size[0]);
            ui.set_min_height(size[1]);
            render_strata_modal_header(ui, "GeoTIFF 내보내기", open);
            ui.label(
                egui::RichText::new(if canceling {
                    "내보내기를 취소하는 중…"
                } else {
                    words.as_str()
                })
                .size(13.0),
            );
            ui.add_space(6.0);
            let (bar, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), egui::Sense::hover());
            let p = ui.painter_at(bar);
            p.rect_filled(bar, 3.0, Color32::from_rgb(232, 230, 222));
            let phase = (ctx.input(|i| i.time) * 0.8).fract() as f32;
            let swing = if phase < 0.5 { phase * 2.0 } else { 2.0 - phase * 2.0 };
            let block = Rect::from_min_size(
                bar.min + Vec2::new((bar.width() - 90.0).max(0.0) * swing, 0.0),
                Vec2::new(90.0_f32.min(bar.width()), bar.height()),
            );
            p.rect_filled(block, 3.0, Color32::from_rgb(181, 87, 58));
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = egui::Button::new("취소")
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(155, 152, 142)))
                    .corner_radius(5.0)
                    .min_size(Vec2::new(58.0, 28.0));
                cancel_clicked = ui.add_enabled(!canceling, btn).clicked();
            });
        });
    cancel_clicked |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if cancel_clicked || !*open {
        *open = true;
        app.modals.geotiff_export.cancel.store(true, Ordering::Release);
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}
