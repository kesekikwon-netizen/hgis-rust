//! Checked picture rows on the map and Drawing Studio sheets, lowest row first (`picture_layers.rs`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape, TextureOptions};
use strata_canvas2d::viewport::ViewportTransform;
use strata_engine::Transformer;

use super::read::{decode_window, PictureFailure, ShownTex, DETAIL_DEBOUNCE};
use super::{place, PictureLayer, Wanted, MOST_SIDE, PICTURE_PREFIX};
use crate::app_state::StrataAppState;
use crate::gui_tab_map::{s2w, w2s};

/// True when `outer` completely covers `inner` in source-pixel coordinates.
fn window_covers(outer: [usize; 4], inner: [usize; 4]) -> bool {
    outer[0] <= inner[0]
        && outer[1] <= inner[1]
        && outer[0].saturating_add(outer[2]) >= inner[0].saturating_add(inner[2])
        && outer[1].saturating_add(outer[3]) >= inner[1].saturating_add(inner[3])
}

/// Whether `slot` belongs to `ctx`, matches `brightness`, covers `want`, and has >= 80% of its density.
fn serves_slot(slot: Option<&ShownTex>, want: &Wanted, brightness: i32, ctx: &egui::Context) -> bool {
    slot.is_some_and(|s| {
        if !s.matches_ctx(ctx) || s.brightness != brightness || !window_covers(s.want.window, want.window) {
            return false;
        }
        let fine = |w: &Wanted| w.size[0] as f64 / w.window[2].max(1) as f64;
        fine(&s.want) >= fine(want) * 0.8
    })
}

impl PictureLayer {
    /// Debounces full-detail pan/zoom reloads by 200 ms (`KaAlignImageDetail.cpp:16`).
    pub(crate) fn poll_detail_debounce(&mut self, want: Wanted, now: Instant, ctx: &egui::Context) -> bool {
        match self.cache.pending_detail {
            Some((prev, since)) if prev == want => {
                let elapsed = now.saturating_duration_since(since);
                if elapsed < DETAIL_DEBOUNCE {
                    ctx.request_repaint_after(DETAIL_DEBOUNCE - elapsed);
                    return false;
                }
                self.cache.pending_detail = None;
                true
            }
            _ => {
                self.cache.pending_detail = Some((want, now));
                ctx.request_repaint_after(DETAIL_DEBOUNCE);
                false
            }
        }
    }

    pub(super) fn clear_pending_detail(&mut self) {
        self.cache.pending_detail = None;
    }

    pub(super) fn serves(&self, want: &Wanted, ctx: &egui::Context) -> bool {
        serves_slot(self.cache.shown.as_ref(), want, self.brightness, ctx)
    }

    pub(super) fn has_live_texture_for(&self, ctx: &egui::Context, brightness: i32) -> bool {
        self.cache.shown.as_ref().is_some_and(|s| s.matches_ctx(ctx) && s.brightness == brightness)
            || self.cache.overview.as_ref().is_some_and(|o| o.matches_ctx(ctx) && o.brightness == brightness)
    }

    /// Chooses the single best texture (detail if it covers `visible`, else overview) to avoid double-blending.
    pub(super) fn display_texture(&self, ctx: &egui::Context, visible: Option<[usize; 4]>) -> Option<&ShownTex> {
        let shown = self.cache.shown.as_ref().filter(|s| s.matches_ctx(ctx));
        let overview = self.cache.overview.as_ref().filter(|o| o.matches_ctx(ctx));
        match (shown, overview, visible) {
            (Some(s), Some(o), Some(vis)) if !window_covers(s.want.window, vis) => Some(o),
            (Some(s), _, _) => Some(s),
            (None, Some(o), _) => Some(o),
            (None, None, _) => None,
        }
    }

    fn is_sheet_failed_for_current(&self) -> bool {
        self.cache.sheet_failed.as_ref().is_some_and(|f| f.key == self.key && f.file == self.file)
    }

    /// Synchronous offscreen read for `SheetScene` PDF/print passes (never touches live-screen cache).
    fn read_sheet_sync(&mut self, want: Wanted, ctx: &egui::Context) {
        match decode_window(&self.file, self.size, want, self.cache.paper_scan, false, self.brightness) {
            Ok(payload) => {
                let tex = ctx.load_texture(format!("{}#sheet@{:?}", self.key, want.window), payload.image, TextureOptions::LINEAR);
                self.cache.paper_scan = Some(payload.paper_scan);
                self.cache.sheet_failed = None;
                self.cache.sheet_shown = Some(ShownTex {
                    tex_mngr: Arc::downgrade(&ctx.tex_manager()),
                    want,
                    texture: tex,
                    brightness: self.brightness,
                });
            }
            Err(why) => {
                self.cache.sheet_failed = Some(PictureFailure { key: self.key.clone(), file: self.file.clone(), message: why });
            }
        }
    }
}

fn paint_picture_mesh(
    layer: &PictureLayer,
    shown: &ShownTex,
    p: &egui::Painter,
    rect: Rect,
    viewport: &ViewportTransform,
    work_epsg: u32,
    opacity: f32,
) {
    let carry = layer
        .source_epsg
        .filter(|epsg| *epsg != work_epsg)
        .and_then(|epsg| Transformer::new(epsg, work_epsg).ok());
    // Straight lines stay straight under the transform; another CRS bends them a little: a finer grid.
    let steps = if carry.is_some() { 8 } else { 1 };
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    let tint = Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha);
    let mut mesh = Mesh::with_texture(shown.texture.id());
    for j in 0..=steps {
        for i in 0..=steps {
            let (u, v) = (i as f32 / steps as f32, j as f32 / steps as f32);
            let col = shown.want.window[0] as f64 + f64::from(u) * shown.want.window[2] as f64;
            let row = shown.want.window[1] as f64 + f64::from(v) * shown.want.window[3] as f64;
            let mut xy = place(&layer.transform, col, row);
            if let Some(carry) = &carry {
                xy = carry.transform(xy).unwrap_or(xy);
            }
            let pos: Pos2 = w2s(rect, viewport, xy);
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: Pos2::new(u, v),
                color: tint,
            });
        }
    }
    let per_row = steps + 1;
    for j in 0..steps {
        for i in 0..steps {
            let a = j * per_row + i;
            mesh.add_triangle(a, a + 1, a + per_row + 1);
            mesh.add_triangle(a, a + per_row + 1, a + per_row);
        }
    }
    p.add(Shape::mesh(mesh));
}

impl StrataAppState {
    /// Paints the checked picture rows on the map or clipped Drawing sheet map frame, lowest row first.
    pub(crate) fn paint_picture_layers(&mut self, ctx: &egui::Context, p: &egui::Painter, rect: Rect) {
        if !rect.is_positive() {
            return;
        }
        let clipped = p.with_clip_rect(rect);
        let viewport = self.home_map.viewport;
        let (north_west, south_east) = (s2w(rect, &viewport, rect.left_top()), s2w(rect, &viewport, rect.right_bottom()));
        let view = [north_west[0], south_east[1], south_east[0], north_west[1]];
        let work_epsg = strata_types::crs::CrsCode::from(self.work_crs).epsg_number();
        let eff_mpp = viewport.meters_per_pixel / f64::from(ctx.pixels_per_point().max(1.0));
        let max_side = MOST_SIDE.min(ctx.input(|i| i.max_texture_side).max(1));
        // Offscreen `SheetScene` (PDF/print export) paints onto `LayerId::background()` with `sheet_zoom` set.
        let offscreen_sheet = self.home_map.sheet_zoom.is_some() && p.layer_id() == egui::LayerId::background();
        let rows: Vec<(String, f32)> = self
            .left_layers
            .entries
            .iter()
            .rev()
            .filter(|e| e.layer_key.starts_with(PICTURE_PREFIX) && self.home_map.real_survey.is_layer_visible(&e.label_ko))
            .map(|e| (e.layer_key.clone(), e.opacity))
            .collect();
        let now = Instant::now();
        let mut first_error: Option<String> = None;
        for (key, opacity) in rows {
            let Some(layer) = self.pictures.layers.iter_mut().find(|l| l.key == key) else {
                continue;
            };
            if layer.align_pending {
                continue;
            }
            if offscreen_sheet {
                if let Some(want) = layer.wanted_bounded(view, eff_mpp, work_epsg, max_side) {
                    if !layer.is_sheet_failed_for_current()
                        && !serves_slot(layer.cache.sheet_shown.as_ref(), &want, layer.brightness, ctx)
                    {
                        layer.read_sheet_sync(want, ctx);
                    }
                    if let Some(shown) = layer.cache.sheet_shown.as_ref().filter(|s| s.matches_ctx(ctx)) {
                        paint_picture_mesh(layer, shown, &clipped, rect, &viewport, work_epsg, opacity);
                    }
                }
                continue;
            }
            if let Some(why) = layer.take_arrived(ctx) {
                if first_error.is_none() {
                    first_error = Some(why);
                }
            }
            let ready_for_brightness = layer.poll_brightness_at(now, ctx);
            if ready_for_brightness && !layer.is_failed_for_current() {
                if let Some(want) = layer.wanted_bounded(view, eff_mpp, work_epsg, max_side) {
                    if layer.serves(&want, ctx) {
                        layer.clear_pending_detail();
                    } else if !layer.has_current_reading(ctx) {
                        let has_stand_in = layer.has_live_texture_for(ctx, layer.brightness);
                        if !has_stand_in || layer.poll_detail_debounce(want, now, ctx) {
                            layer.start_reading(want, ctx.clone());
                            ctx.request_repaint_after(Duration::from_millis(60));
                        }
                    }
                }
            }
            let visible = layer.source_window(view, work_epsg, 0.0);
            if let Some(shown) = layer.display_texture(ctx, visible) {
                paint_picture_mesh(layer, shown, &clipped, rect, &viewport, work_epsg, opacity);
            }
        }
        if let Some(err) = first_error {
            self.show_status_message(&err);
        }
    }
}
