//! Split pane and source interaction (raster pixels Y-down & vector/CAD cartesian Y-up).
//! C++ `target/cpp-ref/src/app/MainWindowAlign.cpp:219-328,379-487`.
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Stroke, TextureHandle, TextureOptions, Vec2};

use super::gui_ribbon_align::active_ui_mut;
use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::ref_vector::data::{LoadSpec, RefVectorData};
use crate::ref_vector::raster::{render as render_vector, Raster, RasterView};

#[derive(Default)]
struct LoadSlot(Option<Receiver<Result<RefVectorData, String>>>);

#[derive(Default)]
struct RenderSlot(Option<(RasterView, Receiver<Option<Raster>>)>);

/// Cartesian Y-up source viewer for vector/CAD alignment (`MainWindowAlign.cpp:255-282,404-420`).
/// Geometry loading and rasterization both run off the UI thread with single-slot coalescing.
pub(crate) struct VectorView {
    data: Option<Arc<RefVectorData>>,
    loading: LoadSlot,
    render: RenderSlot,
    shown: Option<(RasterView, TextureHandle)>,
    failed: Option<RasterView>,
    bbox: [f64; 4],
    pub(crate) centre: [f64; 2],
    pub(crate) zoom: f64,
    pub(crate) error: Option<String>,
    reported_error: Option<String>,
}

impl std::fmt::Debug for VectorView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VectorView").field("bbox", &self.bbox).field("zoom", &self.zoom).finish()
    }
}

impl Clone for VectorView {
    fn clone(&self) -> Self {
        Self { data: self.data.clone(), loading: LoadSlot::default(), render: RenderSlot::default(), shown: None, failed: None, bbox: self.bbox, centre: self.centre, zoom: self.zoom, error: self.error.clone(), reported_error: self.reported_error.clone() }
    }
}

impl VectorView {
    pub(crate) fn new(spec: LoadSpec, ready: Option<Arc<RefVectorData>>) -> Self {
        let mut view = Self { data: None, loading: LoadSlot::default(), render: RenderSlot::default(), shown: None, failed: None, bbox: [0.0, 0.0, 1.0, 1.0], centre: [0.5, 0.5], zoom: 1.0, error: None, reported_error: None };
        if let Some(d) = ready {
            view.install_data(d);
        } else {
            let (send, recv) = mpsc::channel();
            std::thread::spawn(move || drop(send.send(crate::ref_vector::data::load(&spec))));
            view.loading.0 = Some(recv);
        }
        view
    }
    #[cfg(test)]
    pub(crate) fn empty_for_test() -> Self {
        Self { data: None, loading: LoadSlot::default(), render: RenderSlot::default(), shown: None, failed: None, bbox: [0.0, 0.0, 1.0, 1.0], centre: [0.5, 0.5], zoom: 1.0, error: None, reported_error: None }
    }

    pub(crate) fn is_ready(&self) -> bool { self.data.is_some() }
    pub(crate) fn take_unreported_error(&mut self) -> Option<String> {
        if self.error != self.reported_error {
            self.reported_error.clone_from(&self.error);
            return self.error.clone();
        }
        None
    }

    fn install_data(&mut self, data: Arc<RefVectorData>) {
        if data.items.is_empty() || data.bbox.iter().any(|v| !v.is_finite()) {
            self.error = Some("도면에 도형이 없습니다".to_owned());
            return;
        }
        self.bbox = data.bbox;
        self.data = Some(data);
        self.fit_view();
    }

    pub(crate) fn fit_view(&mut self) {
        self.zoom = 1.0;
        self.centre = [(self.bbox[0] + self.bbox[2]) * 0.5, (self.bbox[1] + self.bbox[3]) * 0.5];
        self.failed = None;
        self.error = None;
    }

    pub(crate) fn scale(&self, rect: Rect) -> f64 {
        let w = (self.bbox[2] - self.bbox[0]).max(1e-3);
        let h = (self.bbox[3] - self.bbox[1]).max(1e-3);
        let s = (f64::from(rect.width()) / w).min(f64::from(rect.height()) / h) * self.zoom;
        if s.is_finite() && s > 0.0 { s } else { 1.0 }
    }

    pub(crate) fn screen(&self, rect: Rect, pt: [f64; 2]) -> Pos2 {
        let s = self.scale(rect);
        Pos2::new(rect.center().x + ((pt[0] - self.centre[0]) * s) as f32, rect.center().y - ((pt[1] - self.centre[1]) * s) as f32)
    }

    pub(crate) fn world(&self, rect: Rect, at: Pos2) -> [f64; 2] {
        let s = self.scale(rect);
        [self.centre[0] + f64::from(at.x - rect.center().x) / s, self.centre[1] - f64::from(at.y - rect.center().y) / s]
    }

    pub(crate) fn paint(&mut self, ctx: &egui::Context, p: &egui::Painter, rect: Rect) {
        if let Some(recv) = self.loading.0.take() {
            match recv.try_recv() {
                Ok(Ok(data)) => self.install_data(Arc::new(data)),
                Ok(Err(why)) => self.error = Some(why),
                Err(TryRecvError::Disconnected) => self.error = Some("도면을 읽지 못했습니다".to_owned()),
                Err(TryRecvError::Empty) => {
                    self.loading.0 = Some(recv);
                    ctx.request_repaint_after(Duration::from_millis(30));
                }
            }
        }
        if let Some((view, recv)) = self.render.0.take() {
            match recv.try_recv() {
                Ok(Some(raster)) => {
                    let img = ColorImage::from_rgba_premultiplied([raster.view.width as usize, raster.view.height as usize], &raster.rgba);
                    let tex = ctx.load_texture("align_vector_source", img, TextureOptions::LINEAR);
                    self.shown = Some((raster.view, tex));
                    self.failed = None;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => self.failed = Some(view),
                Err(TryRecvError::Empty) => {
                    self.render.0 = Some((view, recv));
                    ctx.request_repaint_after(Duration::from_millis(30));
                }
            }
        }
        if let Some(data) = &self.data {
            let ppp = f64::from(ctx.pixels_per_point().max(1.0));
            let cap = f64::from(ctx.input(|i| i.max_texture_side).clamp(1, 4096) as u32);
            let (rw, rh) = (f64::from(rect.width()).max(1.0) * ppp, f64::from(rect.height()).max(1.0) * ppp);
            let shrink = (cap / rw.max(rh)).min(1.0);
            let (pw, ph) = ((rw * shrink).round().max(1.0) as u32, (rh * shrink).round().max(1.0) as u32);
            let [left, top] = self.world(rect, rect.left_top());
            let [right, _] = self.world(rect, rect.right_bottom());
            let mpp = ((right - left) / f64::from(pw)).abs();
            let wanted = RasterView { left, top, metres_per_pixel: mpp, width: pw, height: ph, pixels_per_mm: ((ppp * shrink * 96.0 / 25.4) as f32).max(1.0) };
            let stale = self.shown.as_ref().is_none_or(|(v, _)| !v.same_as(&wanted)) && self.failed.as_ref().is_none_or(|v| !v.same_as(&wanted));
            if mpp.is_finite() && mpp > 0.0 && self.render.0.is_none() && stale {
                let (send, recv) = mpsc::channel();
                let (owned, wake) = (Arc::clone(data), ctx.clone());
                std::thread::spawn(move || {
                    drop(send.send(render_vector(&owned, wanted)));
                    wake.request_repaint();
                });
                self.render.0 = Some((wanted, recv));
            }
        }
        if let Some((sv, tex)) = &self.shown {
            let w = sv.world();
            let target = Rect::from_min_max(self.screen(rect, [w[0], w[3]]), self.screen(rect, [w[2], w[1]]));
            p.with_clip_rect(rect).image(tex.id(), target, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
    }
}

pub(crate) fn mark(p: &egui::Painter, at: Pos2, index: usize, pending: bool) {
    let ink = if pending { Color32::from_rgb(234, 179, 8) } else { Color32::from_rgb(220, 38, 38) };
    p.line_segment([at - Vec2::new(13.0, 0.0), at + Vec2::new(13.0, 0.0)], Stroke::new(2.0, ink));
    p.line_segment([at - Vec2::new(0.0, 13.0), at + Vec2::new(0.0, 13.0)], Stroke::new(2.0, ink));
    p.circle(at, 9.0, Color32::from_white_alpha(240), Stroke::new(2.4, ink));
    p.text(at + Vec2::new(0.0, -15.0), egui::Align2::CENTER_BOTTOM, (index + 1).to_string(), egui::FontId::proportional(12.0), Color32::from_rgb(15, 23, 42));
}

impl StrataAppState {
    pub(crate) fn align_split_shown(&self) -> bool { self.align.is_active() && !self.align.applied }

    pub(crate) fn render_align_source(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_width();
        let is_vector = self.align.vector.is_some();
        let mut source_error = None;
        egui::Panel::left("align_source_pane").default_size(available * 0.5).size_range(150.0..=(available - 150.0).max(150.0)).show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.strong(if is_vector { "왼쪽 · CAD — 여기를 먼저 찍기" } else { "왼쪽 · 그림 — 여기를 먼저 찍기" });
            ui.horizontal_wrapped(|ui| {
                if ui.button("화면 맞춤").clicked() {
                    if let Some(session) = &mut self.align.raster {
                        session.view.zoom = 1.0;
                        if let Some(layer) = self.pictures.layers.iter().find(|l| l.key == session.original.key) {
                            session.view.centre = [layer.size[0] as f64 * 0.5, layer.size[1] as f64 * 0.5];
                        }
                        session.view.error = None;
                    } else if let Some(session) = &mut self.align.vector {
                        session.view.fit_view();
                    }
                }
                if self.align.ui_ref().is_some_and(|u| u.busy) {
                    ui.spinner();
                    ui.label("도면을 정리하는 중…");
                }
            });
            egui::Panel::bottom("align_pairs").max_size((ui.available_height() * 0.35).min(150.0)).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("align_pair_list").auto_shrink([false, false]).show(ui, |ui| {
                    let report = self.align.report();
                    for index in 0..self.align.pairs.len() {
                        let selected = self.align.ui_ref().is_some_and(|u| u.selected == Some(index));
                        if ui.selectable_label(selected, strata_geo::align_fit::row_text(&report, index)).clicked() {
                            if let Some(s) = active_ui_mut(&mut self.align.raster, &mut self.align.vector) {
                                *s.selected = Some(index);
                            }
                        }
                    }
                    if self.align.pending_source.is_some() {
                        ui.label(format!("{}번  왼쪽만 — 오른쪽 모서리를 찍으세요", self.align.pairs.len() + 1));
                    }
                    for note in strata_geo::align_fit::notes(&report) {
                        ui.label(note);
                    }
                });
            });
            let (rect, response) = ui.allocate_exact_size(ui.available_size().max(Vec2::splat(1.0)), egui::Sense::click_and_drag());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 4.0, if is_vector { Color32::WHITE } else { ui_colors::abyss() });
            let rect = rect.shrink(20.0_f32.min(rect.width().min(rect.height()).max(0.0) * 0.25));
            let Some(mut s) = active_ui_mut(&mut self.align.raster, &mut self.align.vector) else { return };
            *s.source_rect = Some(rect);
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                let wheel: f32 = ui.input(|i| i.events.iter().filter_map(|e| match e { egui::Event::MouseWheel { delta, .. } => Some(delta.y), _ => None }).sum());
                if let Some(at) = response.hover_pos().filter(|_| wheel != 0.0) {
                    s.view.zoom_at(rect, at, wheel);
                }
            }
            if response.dragged_by(egui::PointerButton::Middle) {
                s.view.pan_by(rect, response.drag_delta());
            }
            let mut action = None;
            if !s.busy && s.view.is_ready() {
                if response.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(at) = ui.input(|i| i.pointer.press_origin()) {
                        *s.drag = self.align.pairs.iter().enumerate().find(|(_, pair)| s.view.screen(rect, pair.src).distance(at) <= 10.0).map(|(index, _)| (true, index));
                    }
                }
                if response.drag_stopped_by(egui::PointerButton::Primary) {
                    if let (Some((true, index)), Some(at)) = (s.drag.take(), response.interact_pointer_pos()) {
                        if rect.contains(at) {
                            action = Some((Some(index), s.view.to_source(rect, at)));
                        }
                    }
                } else if response.clicked() {
                    if let Some(at) = response.interact_pointer_pos().filter(|at| rect.contains(*at)) {
                        action = Some((None, s.view.to_source(rect, at)));
                    }
                }
            }
            source_error = s.view.paint(ui.ctx(), &p, rect);
            if let Some((moved, pt)) = action {
                match moved {
                    Some(index) => self.align.move_pair(index, true, pt),
                    None => self.align.set_source(pt),
                }
                self.status_bar_hint = self.align.status_text();
            }
            for (index, pair) in self.align.pairs.iter().enumerate() {
                if let Some(at) = self.align.source_screen(rect, pair.src) {
                    mark(&p, at, index, false);
                }
            }
            if let Some(point) = self.align.pending_source {
                if let Some(at) = self.align.source_screen(rect, point) {
                    mark(&p, at, self.align.pairs.len(), true);
                }
            }
        });
        if let Some(why) = source_error {
            let lead = if is_vector { "왼쪽에 도면을 띄우지 못했습니다" } else { "왼쪽에 그림을 띄우지 못했습니다" };
            self.show_status_message(format!("{lead}: {why}"));
        }
    }

    pub(crate) fn delete_selected_align_point(&mut self) {
        if self.align.ui_ref().is_some_and(|u| u.busy) { return; }
        let was_applied = self.align.applied;
        let selected = self.align.ui_ref().and_then(|u| u.selected);
        if let Some(index) = selected.filter(|i| *i < self.align.pairs.len()) { self.align.remove_pair_at(index); } else { self.align.remove_last_pair(); }
        if let Some(s) = active_ui_mut(&mut self.align.raster, &mut self.align.vector) { *s.selected = None; }
        if was_applied && !self.align.applied && self.align.vector.is_some() { self.restore_vector_layer(false); }
        self.status_bar_hint = self.align.status_text();
    }
}
