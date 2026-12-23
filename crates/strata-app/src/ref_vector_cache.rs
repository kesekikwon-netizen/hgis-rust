//! Two-slot (Map / Drawing) texture cache and LRU hidden-texture budget for `ref_vector.rs`
//! (PERF-10 & PERF-11).

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Color32, ColorImage, Rect, TextureOptions};

use crate::basemap_tile_key::{is_map_drag_in_progress, RestDecision, ViewRestState, ViewSignature};
use crate::gui_tab_map::w2s;
use crate::ref_vector::data::Look;
use crate::ref_vector::elevation::{render, Drawn};
use crate::ref_vector::labels::Runner;
use crate::ref_vector::raster::RasterView;
use crate::ref_vector::view;
use crate::ref_vector::workers::{RefWorkerPermit, RenderedImage};

/// Default byte budget for cached GPU textures of unchecked reference layers (64 MiB).
pub(super) const DEFAULT_HIDDEN_BUDGET_BYTES: usize = 64 * 1024 * 1024;

/// Per-slot pan/zoom rest debounce state and hidden-texture LRU budget policy.
pub(super) struct RefCachePolicy {
    view_rest: [ViewRestState; 2],
    pub(super) clock: Arc<dyn Fn() -> Instant + Send + Sync>,
    pub(super) rest_debounce_enabled: bool,
    pub(super) hidden_budget_bytes: usize,
    use_tick: u64,
}

impl Default for RefCachePolicy {
    fn default() -> Self {
        Self {
            view_rest: [ViewRestState::default(), ViewRestState::default()],
            clock: Arc::new(Instant::now),
            rest_debounce_enabled: true,
            hidden_budget_bytes: DEFAULT_HIDDEN_BUDGET_BYTES,
            use_tick: 0,
        }
    }
}

impl Clone for RefCachePolicy {
    fn clone(&self) -> Self {
        Self {
            view_rest: [ViewRestState::default(), ViewRestState::default()],
            clock: Arc::clone(&self.clock),
            rest_debounce_enabled: self.rest_debounce_enabled,
            hidden_budget_bytes: self.hidden_budget_bytes,
            use_tick: self.use_tick,
        }
    }
}

impl RefCachePolicy {
    pub(super) fn next_tick(&mut self) -> u64 {
        self.use_tick = self.use_tick.saturating_add(1);
        self.use_tick
    }

    pub(super) fn observe_rest(
        &mut self,
        slot: RefSlot,
        ctx: &egui::Context,
        rect: Rect,
        vp: &strata_canvas2d::viewport::ViewportTransform,
    ) -> RestDecision {
        if !self.rest_debounce_enabled {
            return RestDecision::AtRest;
        }
        let sig = ViewSignature::from_world_view(vp.center_xy, vp.meters_per_pixel, rect);
        let dragging = is_map_drag_in_progress(ctx, rect);
        self.view_rest[slot.index()].observe(ctx, sig, dragging, (self.clock)())
    }
}

/// Independent raster slots so Map and Drawing tabs never overwrite each other's cached texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefSlot {
    Map = 0,
    Drawing = 1,
}

impl RefSlot {
    pub(super) const fn index(self) -> usize {
        self as usize
    }

    pub(super) const fn tag(self) -> &'static str {
        match self {
            Self::Map => "map",
            Self::Drawing => "drawing",
        }
    }
}

pub(super) struct Picture {
    pub(super) view: RasterView,
    pub(super) texture: egui::TextureHandle,
    /// The look it was made in: once the layer has another, it serves only until the next one is there.
    pub(super) look: Look,
    /// Approximate RGBA GPU footprint in bytes (`width * height * 4`).
    pub(super) bytes: usize,
}

/// A picture being made: the view and the look it is made for, and where it arrives with the seconds it took.
pub(super) type Drawing = (RasterView, Look, Receiver<(Option<RenderedImage>, f32)>);

#[derive(Default)]
pub(super) struct SlotCache {
    pub(super) picture: Option<Picture>,
    pub(super) drawing: Option<Drawing>,
    /// Completed worker image drained from `drawing` and awaiting its per-frame GPU upload slot.
    pub(super) ready_upload: Option<(RenderedImage, Look, f32)>,
    /// A `(view, look)` pair no picture could be made for: it is not asked for again in every frame.
    pub(super) failed: Option<(RasterView, Look)>,
    /// Monotonic touch counter for LRU eviction while the layer is unchecked.
    pub(super) last_used: u64,
}

impl SlotCache {
    pub(super) fn clear_all(&mut self) {
        self.picture = None;
        self.drawing = None;
        self.ready_upload = None;
        self.failed = None;
        self.last_used = 0;
    }

    pub(super) fn is_pending(&self) -> bool {
        self.drawing.is_some() || self.ready_upload.is_some()
    }
}

/// Keeps cached textures of unchecked layers up to `budget_bytes`, evicting the least-recently-used
/// hidden textures first when total hidden footprint exceeds the budget.
pub(super) fn evict_hidden_over_budget(
    entries: &mut [(&str, &mut [SlotCache; 2])],
    shown: &[&str],
    budget_bytes: usize,
) {
    let mut hidden: Vec<(usize, usize, u64, usize)> = Vec::new();
    let mut total_bytes = 0usize;
    for (layer_idx, (key, slots)) in entries.iter().enumerate() {
        if shown.contains(key) {
            continue;
        }
        for (slot_idx, slot) in slots.iter().enumerate() {
            if let Some(pic) = &slot.picture {
                total_bytes = total_bytes.saturating_add(pic.bytes);
                hidden.push((layer_idx, slot_idx, slot.last_used, pic.bytes));
            }
        }
    }
    if total_bytes <= budget_bytes {
        return;
    }
    // Evict oldest last_used first; deterministic tie-break by layer and slot index.
    hidden.sort_by_key(|&(layer_idx, slot_idx, last_used, _)| (last_used, layer_idx, slot_idx));
    for (layer_idx, slot_idx, _, bytes) in hidden {
        if total_bytes <= budget_bytes {
            break;
        }
        entries[layer_idx].1[slot_idx].picture = None;
        total_bytes = total_bytes.saturating_sub(bytes);
    }
}

/// Polls an in-flight raster, dispatches a new one when the view is at rest (or initial/look change),
/// and paints the cached texture for `slot_kind`. Returns `(drawn_stats, made_picture, painted_any)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_slot(
    slot: &mut SlotCache,
    key: &str,
    slot_kind: RefSlot,
    data: &Drawn,
    spec_look: &Look,
    runner: &Runner,
    rest_decision: RestDecision,
    use_permits: bool,
    uploads_left: &mut usize,
    touch: u64,
    ctx: &egui::Context,
    p: &egui::Painter,
    rect: Rect,
    vp: &strata_canvas2d::viewport::ViewportTransform,
    opacity: f32,
    paper_zoom: f32,
) -> (Option<(u32, u32, f32)>, bool, bool) {
    let mut drawn = None;
    let mut made = false;
    let scale = ctx.pixels_per_point();
    for _ in 0..2 {
        match slot.drawing.as_ref().map(|(_, _, receive)| receive.try_recv()) {
            Some(Ok((Some(rendered), secs))) => {
                let look = slot.drawing.take().map_or_else(|| spec_look.clone(), |(_, look, _)| look);
                slot.ready_upload = Some((rendered, look, secs));
            }
            Some(Ok((None, _)) | Err(TryRecvError::Disconnected)) => {
                slot.failed = slot.drawing.take().map(|(asked, look, _)| (asked, look));
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if slot.ready_upload.is_some() {
            if *uploads_left > 0 {
                if let Some((rendered, look, secs)) = slot.ready_upload.take() {
                    *uploads_left -= 1;
                    drawn = Some((rendered.view.width, rendered.view.height, secs));
                    let texture = ctx.load_texture(
                        format!("ref-vector-{}-{key}", slot_kind.tag()),
                        rendered.image,
                        TextureOptions::LINEAR,
                    );
                    slot.picture = Some(Picture { view: rendered.view, texture, look, bytes: rendered.bytes });
                    slot.failed = None;
                    slot.last_used = touch;
                    made = true;
                }
            } else {
                ctx.request_repaint();
            }
        }
        let (wanted, map) = view::wanted_view(rect, vp, scale, ctx.input(|i| i.max_texture_side), paper_zoom);
        let fresh = slot.picture.as_ref().is_some_and(|pic| pic.look == *spec_look && view::covers(&pic.view, &wanted, &map));
        let hopeless = slot.failed.as_ref().is_some_and(|(failed_view, failed_look)| failed_view.same_as(&wanted) && failed_look == spec_look);
        if fresh || hopeless || slot.is_pending() {
            break;
        }
        let same_look_pan_zoom = slot.picture.as_ref().is_some_and(|pic| pic.look == *spec_look);
        match rest_decision {
            RestDecision::Dragging => break,
            RestDecision::Waiting(rem) if same_look_pan_zoom => {
                ctx.request_repaint_after(rem);
                break;
            }
            _ => {}
        }
        let permit = if use_permits {
            match RefWorkerPermit::try_acquire(ctx.clone()) {
                Some(p) => Some(p),
                None => break,
            }
        } else {
            None
        };
        let (send, receive) = channel();
        let (shapes, look, wake) = (data.clone(), spec_look.clone(), ctx.clone());
        let made_in = look.clone();
        (runner)(Box::new(move || {
            let _permit = permit;
            let started = Instant::now();
            let picture = render(&shapes, &look, wanted).map(|r| {
                let bytes = r.rgba.len();
                let image = ColorImage::from_rgba_premultiplied([r.view.width as usize, r.view.height as usize], &r.rgba);
                RenderedImage { view: r.view, image, bytes }
            });
            let _ = send.send((picture, started.elapsed().as_secs_f32()));
            wake.request_repaint();
        }));
        slot.drawing = Some((wanted, made_in, receive));
    }
    let painted_any = if let Some(pic) = &slot.picture {
        slot.last_used = touch;
        let world = pic.view.world();
        let on_screen = Rect::from_min_max(w2s(rect, vp, [world[0], world[3]]), w2s(rect, vp, [world[2], world[1]]));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let tint = Color32::from_white_alpha((opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
        p.image(pic.texture.id(), on_screen, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
        true
    } else {
        false
    };
    (drawn, made, painted_any)
}
