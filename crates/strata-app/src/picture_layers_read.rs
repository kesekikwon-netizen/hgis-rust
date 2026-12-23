//! Region reads, cached overview, bounded concurrency, and isolated `SheetScene` cache swapping
//! (`target/cpp-ref/src/app/KaAlignImageDetail.cpp:14-96`, `GeorefService.cpp:526-610`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use strata_engine::read_picture;

use super::pixels::{file_looks_like_paper_scan, style_rgba_to_image};
use super::{PictureLayer, PictureLayers, Wanted};

pub(super) const SLOT_MAP: usize = 0;
pub(super) const SLOT_DRAWING: usize = 1;
pub(super) const BRIGHTNESS_DEBOUNCE: Duration = Duration::from_millis(100);
pub(super) const DETAIL_DEBOUNCE: Duration = Duration::from_millis(200);
pub(super) const OVERVIEW_MAX_SIDE: usize = 1024;
const MAX_PICTURE_WORKERS: usize = 4;

static ACTIVE_PICTURE_WORKERS: AtomicUsize = AtomicUsize::new(0);

struct WorkerPermit(egui::Context);

impl WorkerPermit {
    fn try_acquire(wake: egui::Context) -> Option<Self> {
        ACTIVE_PICTURE_WORKERS
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < MAX_PICTURE_WORKERS).then_some(n + 1))
            .ok()
            .map(|_| Self(wake))
    }
}

impl Drop for WorkerPermit {
    fn drop(&mut self) {
        ACTIVE_PICTURE_WORKERS.fetch_sub(1, Ordering::AcqRel);
        self.0.request_repaint();
    }
}

/// Recorded read failure for `(key, file)` so C-05 does not respawn threads every frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PictureFailure {
    pub(super) key: String,
    pub(super) file: PathBuf,
    pub(super) message: String,
}

pub(super) struct ReadPayload {
    pub(super) image: ColorImage,
    pub(super) overview: Option<(Wanted, ColorImage)>,
    pub(super) paper_scan: bool,
}

pub(super) struct Reading {
    pub(super) want: Wanted,
    pub(super) read_gen: u64,
    pub(super) brightness: i32,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) receive: Receiver<Result<Option<ReadPayload>, String>>,
}

/// Per-surface (Map vs Drawing/Sheet) texture and async worker state.
#[derive(Default)]
pub(super) struct SlotCache {
    pub(super) shown: Option<(Wanted, TextureHandle, i32)>,
    pub(super) overview: Option<(Wanted, TextureHandle, i32)>,
    pub(super) reading: Option<Reading>,
    pub(super) read_gen: u64,
    pub(super) pending_detail: Option<(Wanted, Instant)>,
    pub(super) failed: Option<PictureFailure>,
    pub(super) spawn_count: u32,
}

impl SlotCache {
    pub(super) fn cancel_reading(&mut self) {
        if let Some(reading) = self.reading.take() {
            reading.cancel.store(true, Ordering::Release);
        }
    }

    pub(super) fn clear_for_reload(&mut self) {
        self.shown = None;
        self.overview = None;
        self.cancel_reading();
        self.pending_detail = None;
        self.read_gen = self.read_gen.saturating_add(1);
    }
}

#[derive(Default)]
pub(super) struct PictureCache {
    pub(super) slots: [SlotCache; 2],
    pub(super) paper_scan: Option<bool>,
    /// Policy flag: `true` for `PixelView` (align left pane always renders raw pixels), `false` for map/sheet.
    pub(super) raw_pixels: bool,
    pub(super) pending_brightness_at: Option<Instant>,
}

impl PictureCache {
    pub(super) fn raw_pixel_view() -> Self {
        Self { raw_pixels: true, ..Self::default() }
    }

    pub(super) fn clear_for_reload(&mut self) {
        for slot in &mut self.slots {
            slot.clear_for_reload();
        }
        self.paper_scan = None;
        self.pending_brightness_at = None;
    }
}

/// Isolated side of picture caches swapped into `SheetScene` (`ref_vector_print.rs` mirror).
pub(crate) struct PictureCacheSet {
    layers: Vec<(String, [SlotCache; 2], u32)>,
    immediate: bool,
}

impl PictureCacheSet {
    pub(crate) fn for_sheet() -> Self {
        Self { layers: Vec::new(), immediate: true }
    }

    pub(crate) fn still_reading(&self) -> bool {
        self.layers.iter().any(|(_, slots, _)| slots.iter().any(|s| s.reading.is_some()))
    }
}

pub(super) fn swap_picture_caches(pictures: &mut PictureLayers, set: &mut PictureCacheSet) {
    let mut taken = Vec::with_capacity(pictures.layers.len());
    for layer in &mut pictures.layers {
        let prev = std::mem::take(&mut layer.cache.slots);
        let prev_epoch = std::mem::take(&mut layer.cache_epoch);
        taken.push((layer.key.clone(), prev, prev_epoch));
        if let Some(kept) = set.layers.iter_mut().find(|(k, _, _)| *k == layer.key) {
            layer.cache.slots = std::mem::take(&mut kept.1);
            layer.cache_epoch = kept.2;
        }
    }
    set.layers = taken;
    std::mem::swap(&mut pictures.immediate, &mut set.immediate);
}

/// Full-image downsampled overview request capped at `OVERVIEW_MAX_SIDE`.
pub(super) fn overview_wanted(size: [usize; 2]) -> Wanted {
    let long = size[0].max(size[1]).max(1);
    let out = if long <= OVERVIEW_MAX_SIDE {
        [size[0].max(1), size[1].max(1)]
    } else {
        let scale = OVERVIEW_MAX_SIDE as f64 / long as f64;
        [((size[0] as f64 * scale).round() as usize).max(1), ((size[1] as f64 * scale).round() as usize).max(1)]
    };
    Wanted { window: [0, 0, size[0], size[1]], size: out }
}

struct DecodeReq {
    file: PathBuf,
    full_size: [usize; 2],
    want: Wanted,
    known_paper: Option<bool>,
    raw_pixels: bool,
    need_overview: bool,
    brightness: i32,
}

/// Reads and styles `want`, always building `overview` at `overview_wanted(full_size)` when needed
/// and classifying `paper_scan` from a dedicated `<= 32x32` nearest-neighbour sample (`GeorefService.cpp:530-560`).
fn decode_window(req: &DecodeReq, cancel: &AtomicBool) -> Result<Option<ReadPayload>, String> {
    if cancel.load(Ordering::Acquire) { return Ok(None); }
    let paper_scan = if req.raw_pixels {
        false
    } else {
        req.known_paper.unwrap_or_else(|| file_looks_like_paper_scan(&req.file, req.full_size))
    };
    if cancel.load(Ordering::Acquire) { return Ok(None); }
    let ov_want = overview_wanted(req.full_size);
    let overview = if req.need_overview && req.want != ov_want {
        let ov_raw = read_picture(&req.file, ov_want.window, ov_want.size).map_err(|e| e.0)?;
        if cancel.load(Ordering::Acquire) { return Ok(None); }
        Some((ov_want, style_rgba_to_image(ov_raw, ov_want.size, paper_scan, req.brightness)))
    } else {
        None
    };
    if cancel.load(Ordering::Acquire) { return Ok(None); }
    let raw = read_picture(&req.file, req.want.window, req.want.size).map_err(|e| e.0)?;
    if cancel.load(Ordering::Acquire) { return Ok(None); }
    let image = style_rgba_to_image(raw, req.want.size, paper_scan, req.brightness);
    Ok(Some(ReadPayload { image, overview, paper_scan }))
}

impl PictureLayer {
    /// Schedules a debounced background brightness pass while keeping existing textures on screen.
    pub(crate) fn set_brightness_debounced(&mut self, value: i32, now: Instant) {
        self.brightness = value;
        for slot in &mut self.cache.slots {
            slot.read_gen = slot.read_gen.saturating_add(1);
            slot.cancel_reading();
            slot.pending_detail = None;
        }
        self.cache.pending_brightness_at = Some(now);
    }

    /// Returns `true` when no brightness debounce is pending (or the debounce window has elapsed).
    pub(crate) fn poll_brightness_at(&mut self, now: Instant, ctx: &egui::Context) -> bool {
        let Some(since) = self.cache.pending_brightness_at else { return true };
        let elapsed = now.saturating_duration_since(since);
        if elapsed < BRIGHTNESS_DEBOUNCE {
            ctx.request_repaint_after(BRIGHTNESS_DEBOUNCE - elapsed);
            return false;
        }
        self.cache.pending_brightness_at = None;
        true
    }

    pub(super) fn is_failed_for_current(&self, slot: usize) -> bool {
        self.cache.slots[slot].failed.as_ref().is_some_and(|f| f.key == self.key && f.file == self.file)
    }

    /// Clears latched failures on both slots so the next frame may attempt reading again.
    pub(crate) fn retry_read(&mut self) {
        for slot in &mut self.cache.slots {
            slot.failed = None;
        }
    }

    pub(super) fn start_reading(&mut self, slot: usize, want: Wanted, wake: egui::Context) -> bool {
        let Some(permit) = WorkerPermit::try_acquire(wake.clone()) else { return false };
        let (send, receive) = channel();
        let brightness = self.brightness;
        let read_gen = self.cache.slots[slot].read_gen;
        let need_overview = self.cache.slots[slot].overview.as_ref().is_none_or(|(_, _, b)| *b != brightness);
        let req = DecodeReq { file: self.file.clone(), full_size: self.size, want, known_paper: self.cache.paper_scan, raw_pixels: self.cache.raw_pixels, need_overview, brightness };
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        self.cache.slots[slot].cancel_reading();
        self.cache.slots[slot].spawn_count = self.cache.slots[slot].spawn_count.saturating_add(1);
        std::thread::spawn(move || {
            let _permit = permit;
            let _ = send.send(decode_window(&req, &worker_cancel));
        });
        self.cache.slots[slot].reading = Some(Reading { want, read_gen, brightness, cancel, receive });
        true
    }

    pub(super) fn has_current_reading(&self, slot: usize) -> bool {
        let s = &self.cache.slots[slot];
        s.reading.as_ref().is_some_and(|r| r.read_gen == s.read_gen && r.brightness == self.brightness)
    }

    pub(super) fn take_arrived(&mut self, slot: usize, ctx: &egui::Context) -> Option<String> {
        let reading = self.cache.slots[slot].reading.as_ref()?;
        match reading.receive.try_recv() {
            Ok(Ok(Some(payload))) => {
                let done = self.cache.slots[slot].reading.take()?;
                if done.read_gen != self.cache.slots[slot].read_gen { return None; }
                let tex = ctx.load_texture(format!("{}#s{slot}:{:?}@{}", self.key, done.want.window, done.read_gen), payload.image, TextureOptions::LINEAR);
                let ov_want = overview_wanted(self.size);
                if let Some((w, ov_img)) = payload.overview {
                    let ov_tex = ctx.load_texture(format!("{}#s{slot}:ov@{}", self.key, done.read_gen), ov_img, TextureOptions::LINEAR);
                    self.cache.slots[slot].overview = Some((w, ov_tex, done.brightness));
                } else if done.want == ov_want {
                    self.cache.slots[slot].overview = Some((done.want, tex.clone(), done.brightness));
                }
                self.cache.slots[slot].shown = Some((done.want, tex, done.brightness));
                if !self.cache.raw_pixels { self.cache.paper_scan = Some(payload.paper_scan); }
                self.cache.slots[slot].failed = None;
                self.cache_epoch = self.cache_epoch.saturating_add(1);
            }
            Ok(Ok(None)) => { let _ = self.cache.slots[slot].reading.take(); }
            Ok(Err(why)) => {
                let done = self.cache.slots[slot].reading.take()?;
                if done.read_gen != self.cache.slots[slot].read_gen { return None; }
                self.cache.slots[slot].pending_detail = None;
                self.cache.slots[slot].failed = Some(PictureFailure { key: self.key.clone(), file: self.file.clone(), message: why.clone() });
                return Some(why);
            }
            Err(TryRecvError::Disconnected) => {
                let done = self.cache.slots[slot].reading.take()?;
                if done.read_gen != self.cache.slots[slot].read_gen { return None; }
                let msg = "왼쪽에 그림을 띄우지 못했습니다.".to_owned();
                self.cache.slots[slot].pending_detail = None;
                self.cache.slots[slot].failed = Some(PictureFailure { key: self.key.clone(), file: self.file.clone(), message: msg.clone() });
                return Some(msg);
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(60)),
        }
        None
    }
}
