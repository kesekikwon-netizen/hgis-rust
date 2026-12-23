//! Checked picture rows on the map and Drawing Studio sheets, lowest row first (`picture_layers.rs`).

use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Rect, TextureHandle};
use strata_engine::Transformer;

use super::mesh::{paint_picture_composite, paint_picture_mesh_uv, windows_intersect};

#[cfg(test)]
pub(super) fn paint_picture_mesh(
    layer: &PictureLayer,
    shown: Wanted,
    texture: &TextureHandle,
    p: &egui::Painter,
    rect: Rect,
    viewport: &strata_canvas2d::viewport::ViewportTransform,
    work_epsg_opacity: (u32, f32),
) -> bool {
    paint_picture_mesh_uv(
        layer,
        shown.window,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        texture,
        p,
        rect,
        viewport,
        work_epsg_opacity,
    )
}
use super::read::{DETAIL_DEBOUNCE, SLOT_DRAWING, SLOT_MAP};
use super::{pixel_at, place, PictureLayer, Wanted, MOST_SIDE, PICTURE_PREFIX};
use crate::app_state::StrataAppState;
use crate::gui_tab_map::s2w;

fn window_covers(outer: [usize; 4], inner: [usize; 4]) -> bool {
    outer[0] <= inner[0]
        && outer[1] <= inner[1]
        && outer[0].saturating_add(outer[2]) >= inner[0].saturating_add(inner[2])
        && outer[1].saturating_add(outer[3]) >= inner[1].saturating_add(inner[3])
}

fn min_density(w: &Wanted) -> f64 {
    (w.size[0] as f64 / w.window[2].max(1) as f64).min(w.size[1] as f64 / w.window[3].max(1) as f64)
}

/// Whether `slot` matches `brightness`, covers the unpadded `visible` window, and has >= 80% of
/// `want`'s density along BOTH X and Y axes.
pub(super) fn serves_slot(slot: Option<&(Wanted, TextureHandle, i32)>, visible: [usize; 4], want: &Wanted, brightness: i32) -> bool {
    slot.is_some_and(|(shown, _, shown_brightness)| {
        if *shown_brightness != brightness || !window_covers(shown.window, visible) {
            return false;
        }
        let fx = |w: &Wanted| w.size[0] as f64 / w.window[2].max(1) as f64;
        let fy = |w: &Wanted| w.size[1] as f64 / w.window[3].max(1) as f64;
        fx(shown) >= fx(want) * 0.8 && fy(shown) >= fy(want) * 0.8
    })
}

impl PictureLayer {
    /// The box of the whole picture in the work CRS.
    pub(crate) fn work_box(&self, work_epsg: u32) -> Option<[f64; 4]> {
        let (w, h) = (self.size[0] as f64, self.size[1] as f64);
        let corners = [place(&self.transform, 0.0, 0.0), place(&self.transform, w, 0.0), place(&self.transform, w, h), place(&self.transform, 0.0, h)];
        let fold = |pick: fn(&[f64; 2]) -> f64| corners.iter().map(pick).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let ((x0, x1), (y0, y1)) = (fold(|c| c[0]), fold(|c| c[1]));
        let source = [x0, y0, x1, y1];
        if !source.iter().all(|v| v.is_finite()) { return None; }
        match self.source_epsg {
            Some(epsg) if epsg != work_epsg => Transformer::new(epsg, work_epsg).and_then(|carry| carry.transform_box(source)).ok(),
            _ => Some(source),
        }
    }

    /// Projects `view` into unpadded float source-pixel bounds `[lo_c, lo_r, hi_c, hi_r]` ONCE per frame.
    fn source_pixel_bounds(&self, view: [f64; 4], work_epsg: u32) -> Option<[f64; 4]> {
        if !view.iter().all(|v| v.is_finite()) { return None; }
        let in_source = match self.source_epsg {
            Some(epsg) if epsg != work_epsg => Transformer::new(work_epsg, epsg).and_then(|carry| carry.transform_box(view)).ok()?,
            _ => view,
        };
        let corners = [[in_source[0], in_source[1]], [in_source[2], in_source[1]], [in_source[2], in_source[3]], [in_source[0], in_source[3]]];
        let pixels: Vec<[f64; 2]> = corners.iter().map(|c| pixel_at(&self.transform, *c)).collect::<Option<_>>()?;
        let (lo_c, hi_c) = pixels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        let (lo_r, hi_r) = pixels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
        if !(lo_c.is_finite() && hi_c.is_finite() && lo_r.is_finite() && hi_r.is_finite()) { return None; }
        Some([lo_c, lo_r, hi_c, hi_r])
    }

    fn bounds_to_window(&self, [lo_c, lo_r, hi_c, hi_r]: [f64; 4], pad_frac: f64) -> Option<[usize; 4]> {
        let (pad_c, pad_r) = ((hi_c - lo_c) * pad_frac, (hi_r - lo_r) * pad_frac);
        let (c0, c1) = ((lo_c - pad_c).floor().max(0.0), (hi_c + pad_c).ceil().min(self.size[0] as f64));
        let (r0, r1) = ((lo_r - pad_r).floor().max(0.0), (hi_r + pad_r).ceil().min(self.size[1] as f64));
        if c1 <= c0 || r1 <= r0 { return None; }
        Some([c0 as usize, r0 as usize, (c1 - c0) as usize, (r1 - r0) as usize])
    }

    #[cfg(test)]
    pub(crate) fn wanted(&self, view: [f64; 4], mpp: f64, work_epsg: u32) -> Option<Wanted> {
        let bounds = self.source_pixel_bounds(view, work_epsg)?;
        self.wanted_from_bounds(bounds, mpp, work_epsg, MOST_SIDE)
    }

    /// Projects 1-pixel ground spans per axis into `work_epsg` using pre-computed `bounds`.
    pub(super) fn wanted_from_bounds(&self, bounds: [f64; 4], mpp: f64, work_epsg: u32, max_side: usize) -> Option<Wanted> {
        let window = self.bounds_to_window(bounds, 0.5)?;
        let (mid_c, mid_r) = (window[0] as f64 + window[2] as f64 * 0.5, window[1] as f64 + window[3] as f64 * 0.5);
        let (mut p0, mut px, mut py) = (place(&self.transform, mid_c, mid_r), place(&self.transform, mid_c + 1.0, mid_r), place(&self.transform, mid_c, mid_r + 1.0));
        if let Some(epsg) = self.source_epsg.filter(|&e| e != work_epsg) {
            let tr = Transformer::new(epsg, work_epsg).ok()?;
            p0 = tr.transform(p0).ok()?;
            px = tr.transform(px).ok()?;
            py = tr.transform(py).ok()?;
        }
        let (m_col, m_row) = ((px[0] - p0[0]).hypot(px[1] - p0[1]), (py[0] - p0[0]).hypot(py[1] - p0[1]));
        if !(m_col.is_finite() && m_row.is_finite()) || m_col <= 0.0 || m_row <= 0.0 { return None; }
        let mpp = mpp.max(1e-9);
        let (want_w, want_h) = (window[2] as f64 * (m_col / mpp).min(1.0), window[3] as f64 * (m_row / mpp).min(1.0));
        let shrink = (max_side.max(1) as f64 / want_w.max(want_h).max(1.0)).min(1.0);
        Some(Wanted { window, size: [((want_w * shrink).ceil() as usize).max(1), ((want_h * shrink).ceil() as usize).max(1)] })
    }

    /// Debounces full-detail pan/zoom reloads by 200 ms (`KaAlignImageDetail.cpp:16`).
    pub(crate) fn poll_detail_debounce(&mut self, slot: usize, want: Wanted, now: Instant, ctx: &egui::Context) -> bool {
        match self.cache.slots[slot].pending_detail {
            Some((prev, since)) if prev == want => {
                let elapsed = now.saturating_duration_since(since);
                if elapsed < DETAIL_DEBOUNCE {
                    ctx.request_repaint_after(DETAIL_DEBOUNCE - elapsed);
                    return false;
                }
                self.cache.slots[slot].pending_detail = None;
                true
            }
            _ => {
                self.cache.slots[slot].pending_detail = Some((want, now));
                ctx.request_repaint_after(DETAIL_DEBOUNCE);
                false
            }
        }
    }

    pub(super) fn reset_detail_debounce(&mut self, slot: usize, want: Wanted, now: Instant) {
        self.cache.slots[slot].pending_detail = Some((want, now));
    }

    pub(super) fn track_inflight_detail(&mut self, slot: usize, want: Wanted, now: Instant, dragging: bool) {
        if self.cache.slots[slot].reading.as_ref().is_some_and(|r| r.want == want) {
            self.cache.slots[slot].pending_detail = None;
        } else if dragging || self.cache.slots[slot].pending_detail.is_none_or(|(prev, _)| prev != want) {
            self.cache.slots[slot].pending_detail = Some((want, now));
        }
    }

    pub(super) fn clear_pending_detail(&mut self, slot: usize) {
        self.cache.slots[slot].pending_detail = None;
    }

    pub(super) fn serves(&self, slot: usize, visible: [usize; 4], want: &Wanted) -> bool {
        serves_slot(self.cache.slots[slot].shown.as_ref(), visible, want, self.brightness)
    }

    pub(super) fn has_live_texture_for(&self, slot: usize, brightness: i32) -> bool {
        let s = &self.cache.slots[slot];
        s.shown.as_ref().is_some_and(|(_, _, b)| *b == brightness)
            || s.overview.as_ref().is_some_and(|(_, _, b)| *b == brightness)
    }

    /// Chooses the single best texture to avoid double-blending, preferring higher density when both cover `visible`.
    pub(super) fn display_texture(&self, slot: usize, visible: Option<[usize; 4]>) -> Option<(Wanted, &TextureHandle)> {
        let s = &self.cache.slots[slot];
        let shown = s.shown.as_ref().map(|(w, t, _)| (*w, t));
        let overview = s.overview.as_ref().map(|(w, t, _)| (*w, t));
        match (shown, overview, visible) {
            (Some((sw, st)), Some((ow, ot)), Some(vis)) => match (window_covers(sw.window, vis), window_covers(ow.window, vis)) {
                (true, true) => Some(if min_density(&sw) >= min_density(&ow) { (sw, st) } else { (ow, ot) }),
                (true, false) => Some((sw, st)),
                (false, _) => Some((ow, ot)),
            },
            (Some(s), _, _) => Some(s),
            (None, Some(o), _) => Some(o),
            (None, None, _) => None,
        }
    }
    /// Returns composite `(shown, overview)` when `shown` partially covers `vis` at higher density
    /// with matching brightness so panning 1 px past the crop pad never flashes the whole viewport blurry.
    fn composite_pair(&self, slot: usize, visible: Option<[usize; 4]>) -> Option<((Wanted, &TextureHandle), (Wanted, &TextureHandle), [usize; 4])> {
        let vis = visible?;
        let s = &self.cache.slots[slot];
        let (sw, st, sb) = s.shown.as_ref()?;
        let (ow, ot, ob) = s.overview.as_ref()?;
        if sb == ob
            && !window_covers(sw.window, vis)
            && windows_intersect(sw.window, vis)
            && min_density(sw) > min_density(ow)
        {
            Some(((*sw, st), (*ow, ot), vis))
        } else {
            None
        }
    }
}

impl StrataAppState {
    /// Paints checked picture rows on the map (`SLOT_MAP`) or Drawing/Sheet frame (`SLOT_DRAWING`), lowest first.
    pub(crate) fn paint_picture_layers(&mut self, ctx: &egui::Context, p: &egui::Painter, rect: Rect) {
        if !rect.is_positive() { return; }
        let clipped = p.with_clip_rect(rect);
        let viewport = self.home_map.viewport;
        let (north_west, south_east) = (s2w(rect, &viewport, rect.left_top()), s2w(rect, &viewport, rect.right_bottom()));
        let view = [north_west[0], south_east[1], south_east[0], north_west[1]];
        let work_epsg = strata_types::crs::CrsCode::from(self.work_crs).epsg_number();
        let eff_mpp = viewport.meters_per_pixel / f64::from(ctx.pixels_per_point().max(1.0));
        let max_side = MOST_SIDE.min(ctx.input(|i| i.max_texture_side).max(1));
        let slot = if self.home_map.sheet_zoom.is_some() { SLOT_DRAWING } else { SLOT_MAP };
        let immediate = self.pictures.immediate;
        let dragging = !immediate && crate::basemap_tile_key::is_map_drag_in_progress(ctx, rect);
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
            let Some(layer) = self.pictures.layers.iter_mut().find(|l| l.key == key) else { continue };
            if layer.align_pending { continue; }
            if let Some(why) = layer.take_arrived(slot, ctx) {
                if first_error.is_none() { first_error = Some(why); }
            }
            let bounds = layer.source_pixel_bounds(view, work_epsg);
            let visible = bounds.and_then(|b| layer.bounds_to_window(b, 0.0));
            let ready_for_brightness = immediate || layer.poll_brightness_at(now, ctx);
            if layer.is_failed_for_current(slot) {
                layer.clear_pending_detail(slot);
            } else if ready_for_brightness {
                if let (Some(b), Some(vis)) = (bounds, visible) {
                    if let Some(want) = layer.wanted_from_bounds(b, eff_mpp, work_epsg, max_side) {
                        if layer.serves(slot, vis, &want) {
                            layer.clear_pending_detail(slot);
                        } else if layer.has_current_reading(slot) {
                            layer.track_inflight_detail(slot, want, now, dragging);
                        } else {
                            let has_stand_in = layer.has_live_texture_for(slot, layer.brightness);
                            let should_start = if immediate || !has_stand_in {
                                true
                            } else if dragging {
                                layer.reset_detail_debounce(slot, want, now);
                                false
                            } else {
                                layer.poll_detail_debounce(slot, want, now, ctx)
                            };
                            if should_start {
                                if layer.start_reading(slot, want, ctx.clone()) {
                                    layer.clear_pending_detail(slot);
                                } else {
                                    layer.reset_detail_debounce(slot, want, now);
                                }
                                ctx.request_repaint_after(Duration::from_millis(60));
                            }
                        }
                    }
                }
            }
            if let Some((shown, overview, vis)) = layer.composite_pair(slot, visible) {
                paint_picture_composite(layer, shown, overview, vis, &clipped, rect, &viewport, (work_epsg, opacity));
            } else if let Some((shown, texture)) = layer.display_texture(slot, visible) {
                let full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                paint_picture_mesh_uv(layer, shown.window, full, texture, &clipped, rect, &viewport, (work_epsg, opacity));
            }
        }
        if let Some(err) = first_error {
            self.show_status_message(&err);
        }
    }
}
