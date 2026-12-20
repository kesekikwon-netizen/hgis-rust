//! Region reads, cached overview, and async worker management shared by map, sheet, and alignment views
//! (`target/cpp-ref/src/app/KaAlignImageDetail.cpp:14-96`, `GeorefService.cpp:526-610`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use eframe::egui::{self, epaint, ColorImage, TextureHandle, TextureOptions};
use strata_engine::{read_picture, Transformer};

use super::pixels::{classify_paper_scan, style_rgba_to_image};
use super::{pixel_at, place, PictureLayer, Wanted};

/// Debounce window (80-120 ms target) before offloading a brightness pixel pass to a background worker.
pub(super) const BRIGHTNESS_DEBOUNCE: Duration = Duration::from_millis(100);
/// Debounce window before reloading full-detail pixels after pan/zoom (`KaAlignImageDetail.cpp:16`).
pub(super) const DETAIL_DEBOUNCE: Duration = Duration::from_millis(200);
/// Longest side of the cached full-image overview shown immediately while panning/zooming.
pub(super) const OVERVIEW_MAX_SIDE: usize = 1024;

pub(super) type TexMngrWeak = Weak<epaint::mutex::RwLock<epaint::TextureManager>>;

/// Recorded read failure for `(key, file)` so C-05 does not respawn threads every frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PictureFailure {
    pub(super) key: String,
    pub(super) file: PathBuf,
    pub(super) message: String,
}

/// GPU texture tagged with its owning `TextureManager` so offscreen `SheetScene` contexts never
/// alias or corrupt live-screen `TextureId`s.
pub(super) struct ShownTex {
    pub(super) tex_mngr: TexMngrWeak,
    pub(super) want: Wanted,
    pub(super) texture: TextureHandle,
    pub(super) brightness: i32,
}

impl ShownTex {
    pub(super) fn matches_ctx(&self, ctx: &egui::Context) -> bool {
        self.tex_mngr.ptr_eq(&Arc::downgrade(&ctx.tex_manager()))
    }
}

/// Decoded RGBA payload produced off the UI thread.
pub(super) struct ReadPayload {
    pub(super) image: ColorImage,
    pub(super) overview: Option<(Wanted, ColorImage)>,
    pub(super) paper_scan: bool,
}

/// Background raster read + ink/brightness pass arriving on the UI thread.
pub(super) struct Reading {
    pub(super) want: Wanted,
    pub(super) gen: u64,
    pub(super) brightness: i32,
    pub(super) tex_mngr: TexMngrWeak,
    pub(super) receive: Receiver<Result<ReadPayload, String>>,
}

/// Transient runtime cache and async worker state owned by a `PictureLayer`.
#[derive(Default)]
pub(super) struct PictureCache {
    pub(super) shown: Option<ShownTex>,
    pub(super) overview: Option<ShownTex>,
    pub(super) sheet_shown: Option<ShownTex>,
    pub(super) paper_scan: Option<bool>,
    pub(super) reading: Option<Reading>,
    pub(super) read_gen: u64,
    pub(super) pending_brightness_at: Option<Instant>,
    pub(super) pending_detail: Option<(Wanted, Instant)>,
    pub(super) failed: Option<PictureFailure>,
    pub(super) sheet_failed: Option<PictureFailure>,
    pub(super) spawn_count: u32,
}

impl PictureCache {
    pub(super) fn raw_pixel_view() -> Self {
        Self { paper_scan: Some(false), ..Self::default() }
    }

    pub(super) fn clear(&mut self) {
        self.shown = None;
        self.overview = None;
        self.sheet_shown = None;
        self.paper_scan = None;
        self.reading = None;
        self.pending_brightness_at = None;
        self.pending_detail = None;
        self.failed = None;
        self.sheet_failed = None;
        self.read_gen = self.read_gen.saturating_add(1);
    }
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

/// Reads and styles `want` (plus an overview when needed for pan/zoom or full-image paper-scan detection).
pub(super) fn decode_window(
    file: &Path,
    full_size: [usize; 2],
    want: Wanted,
    known_paper: Option<bool>,
    need_overview: bool,
    brightness: i32,
) -> Result<ReadPayload, String> {
    let full = [0, 0, full_size[0], full_size[1]];
    if want.window == full {
        let raw = read_picture(file, want.window, want.size).map_err(|e| e.0)?;
        let paper_scan = known_paper.unwrap_or_else(|| classify_paper_scan(&raw, file));
        let image = style_rgba_to_image(raw, want.size, paper_scan, brightness);
        return Ok(ReadPayload { image, overview: None, paper_scan });
    }
    let (paper_scan, overview) = if need_overview || known_paper.is_none() {
        let ov_want = overview_wanted(full_size);
        let ov_raw = read_picture(file, ov_want.window, ov_want.size).map_err(|e| e.0)?;
        let detected = known_paper.unwrap_or_else(|| classify_paper_scan(&ov_raw, file));
        let ov = need_overview.then(|| (ov_want, style_rgba_to_image(ov_raw, ov_want.size, detected, brightness)));
        (detected, ov)
    } else {
        (known_paper.unwrap_or(false), None)
    };
    let raw = read_picture(file, want.window, want.size).map_err(|e| e.0)?;
    let image = style_rgba_to_image(raw, want.size, paper_scan, brightness);
    Ok(ReadPayload { image, overview, paper_scan })
}

impl PictureLayer {
    /// Schedules a debounced background brightness pass while keeping the existing texture on screen.
    pub(crate) fn set_brightness_debounced(&mut self, value: i32, now: Instant) {
        self.brightness = value;
        self.cache.read_gen = self.cache.read_gen.saturating_add(1);
        self.cache.pending_brightness_at = Some(now);
        self.cache.pending_detail = None;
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

    pub(super) fn is_failed_for_current(&self) -> bool {
        self.cache.failed.as_ref().is_some_and(|f| f.key == self.key && f.file == self.file)
    }

    /// Clears a latched failure so the next frame may attempt reading again.
    pub(crate) fn retry_read(&mut self) {
        self.cache.failed = None;
        self.cache.sheet_failed = None;
    }

    /// The box of the whole picture in the work CRS.
    pub(crate) fn work_box(&self, work_epsg: u32) -> Option<[f64; 4]> {
        let (w, h) = (self.size[0] as f64, self.size[1] as f64);
        let corners = [place(&self.transform, 0.0, 0.0), place(&self.transform, w, 0.0), place(&self.transform, w, h), place(&self.transform, 0.0, h)];
        let fold = |pick: fn(&[f64; 2]) -> f64| corners.iter().map(pick).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let ((x0, x1), (y0, y1)) = (fold(|c| c[0]), fold(|c| c[1]));
        let source = [x0, y0, x1, y1];
        match self.source_epsg {
            Some(epsg) if epsg != work_epsg => Transformer::new(epsg, work_epsg).and_then(|carry| carry.transform_box(source)).ok(),
            _ => Some(source),
        }
    }

    /// Visible source-pixel bounds `[c0, r0, cols, rows]` with optional fractional padding.
    pub(super) fn source_window(&self, view: [f64; 4], work_epsg: u32, pad_frac: f64) -> Option<[usize; 4]> {
        let in_source = match self.source_epsg {
            Some(epsg) if epsg != work_epsg => Transformer::new(work_epsg, epsg).and_then(|carry| carry.transform_box(view)).ok()?,
            _ => view,
        };
        let corners = [[in_source[0], in_source[1]], [in_source[2], in_source[1]], [in_source[2], in_source[3]], [in_source[0], in_source[3]]];
        let pixels: Vec<[f64; 2]> = corners.iter().map(|c| pixel_at(&self.transform, *c)).collect::<Option<_>>()?;
        let (lo_c, hi_c) = pixels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        let (lo_r, hi_r) = pixels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
        let (pad_c, pad_r) = ((hi_c - lo_c) * pad_frac, (hi_r - lo_r) * pad_frac);
        let (c0, c1) = ((lo_c - pad_c).floor().max(0.0), (hi_c + pad_c).ceil().min(self.size[0] as f64));
        let (r0, r1) = ((lo_r - pad_r).floor().max(0.0), (hi_r + pad_r).ceil().min(self.size[1] as f64));
        if c1 <= c0 || r1 <= r0 { return None; }
        Some([c0 as usize, r0 as usize, (c1 - c0) as usize, (r1 - r0) as usize])
    }

    #[cfg(test)]
    pub(crate) fn wanted(&self, view: [f64; 4], mpp: f64, work_epsg: u32) -> Option<Wanted> {
        self.wanted_bounded(view, mpp, work_epsg, super::MOST_SIDE)
    }

    pub(super) fn wanted_bounded(&self, view: [f64; 4], mpp: f64, work_epsg: u32, max_side: usize) -> Option<Wanted> {
        let window = self.source_window(view, work_epsg, 0.5)?;
        let pixel_m = (self.transform[1] * self.transform[5] - self.transform[2] * self.transform[4]).abs().sqrt();
        let density = (pixel_m / mpp.max(1e-9)).min(1.0);
        let (cols, rows) = (window[2] as f64, window[3] as f64);
        let shrink = (max_side.max(1) as f64 / (cols * density).max(rows * density)).min(1.0);
        Some(Wanted { window, size: [((cols * density * shrink).ceil() as usize).max(1), ((rows * density * shrink).ceil() as usize).max(1)] })
    }

    pub(super) fn start_reading(&mut self, want: Wanted, wake: egui::Context) {
        let (send, receive) = channel();
        let (file, full_size, known_paper, brightness, gen) = (self.file.clone(), self.size, self.cache.paper_scan, self.brightness, self.cache.read_gen);
        let tex_mngr = Arc::downgrade(&wake.tex_manager());
        let need_overview = self.cache.overview.as_ref().is_none_or(|o| !o.matches_ctx(&wake) || o.brightness != brightness);
        self.cache.spawn_count = self.cache.spawn_count.saturating_add(1);
        std::thread::spawn(move || {
            let result = decode_window(&file, full_size, want, known_paper, need_overview, brightness);
            let _ = send.send(result);
            wake.request_repaint();
        });
        self.cache.reading = Some(Reading { want, gen, brightness, tex_mngr, receive });
    }

    pub(super) fn has_current_reading(&self, ctx: &egui::Context) -> bool {
        let cur = Arc::downgrade(&ctx.tex_manager());
        self.cache.reading.as_ref().is_some_and(|r| r.gen == self.cache.read_gen && r.brightness == self.brightness && r.tex_mngr.ptr_eq(&cur))
    }

    pub(super) fn take_arrived(&mut self, ctx: &egui::Context) -> Option<String> {
        let cur = Arc::downgrade(&ctx.tex_manager());
        let reading = self.cache.reading.as_ref()?;
        if !reading.tex_mngr.ptr_eq(&cur) { return None; }
        match reading.receive.try_recv() {
            Ok(Ok(payload)) => {
                let done = self.cache.reading.take()?;
                if done.gen != self.cache.read_gen { return None; }
                let tex = ctx.load_texture(format!("{}#{:?}@{}", self.key, done.want.window, done.gen), payload.image, TextureOptions::LINEAR);
                let full = [0, 0, self.size[0], self.size[1]];
                if let Some((ov_want, ov_img)) = payload.overview {
                    let ov_tex = ctx.load_texture(format!("{}#ov@{}", self.key, done.gen), ov_img, TextureOptions::LINEAR);
                    self.cache.overview = Some(ShownTex { tex_mngr: done.tex_mngr.clone(), want: ov_want, texture: ov_tex, brightness: done.brightness });
                } else if done.want.window == full {
                    self.cache.overview = Some(ShownTex { tex_mngr: done.tex_mngr.clone(), want: done.want, texture: tex.clone(), brightness: done.brightness });
                }
                self.cache.shown = Some(ShownTex { tex_mngr: done.tex_mngr, want: done.want, texture: tex, brightness: done.brightness });
                self.cache.paper_scan = Some(payload.paper_scan);
                self.cache.failed = None;
                self.cache_epoch = self.cache_epoch.saturating_add(1);
            }
            Ok(Err(why)) => {
                let done = self.cache.reading.take()?;
                if done.gen != self.cache.read_gen { return None; }
                self.cache.failed = Some(PictureFailure { key: self.key.clone(), file: self.file.clone(), message: why.clone() });
                return Some(why);
            }
            Err(TryRecvError::Disconnected) => {
                let done = self.cache.reading.take()?;
                if done.gen != self.cache.read_gen { return None; }
                let msg = "왼쪽에 그림을 띄우지 못했습니다.".to_owned();
                self.cache.failed = Some(PictureFailure { key: self.key.clone(), file: self.file.clone(), message: msg.clone() });
                return Some(msg);
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(60)),
        }
        None
    }
}
