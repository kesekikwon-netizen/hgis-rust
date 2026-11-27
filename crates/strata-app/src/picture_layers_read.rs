//! Region reads shared by map and alignment views, target/cpp-ref/src/app/KaAlignImageDetail.cpp:14-96.
use super::{knock_out_paper, pixel_at, place, PictureLayer, Wanted, MOST_SIDE};
use eframe::egui::{self, ColorImage, TextureOptions};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use strata_engine::{read_picture, Transformer};

/// Debounce window (80-120 ms target) before offloading a brightness pixel pass to a background worker.
pub(super) const BRIGHTNESS_DEBOUNCE: Duration = Duration::from_millis(100);

/// Recorded read failure for `(key, file)` so C-05 does not respawn threads every frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PictureFailure {
    pub(super) key: String,
    pub(super) file: PathBuf,
    pub(super) message: String,
}

/// Background raster read + paper-knockout + brightness pass result arriving on the UI thread.
pub(super) struct Reading {
    pub(super) want: Wanted,
    pub(super) gen: u64,
    pub(super) brightness: i32,
    pub(super) receive: Receiver<Result<ColorImage, String>>,
}

impl PictureLayer {
    /// Schedules a debounced background brightness pass while keeping the existing texture on screen.
    pub(crate) fn set_brightness_debounced(&mut self, value: i32, now: Instant) {
        self.brightness = value;
        self.read_gen = self.read_gen.saturating_add(1);
        self.pending_brightness_at = Some(now);
    }

    /// Returns `true` when no brightness debounce is pending (or the debounce window has elapsed).
    pub(crate) fn poll_brightness_at(&mut self, now: Instant, ctx: &egui::Context) -> bool {
        let Some(since) = self.pending_brightness_at else {
            return true;
        };
        let elapsed = now.saturating_duration_since(since);
        if elapsed < BRIGHTNESS_DEBOUNCE {
            ctx.request_repaint_after(BRIGHTNESS_DEBOUNCE - elapsed);
            return false;
        }
        self.pending_brightness_at = None;
        true
    }

    /// True when the current `(key, file)` already failed and must not respawn until file change or retry.
    pub(super) fn is_failed_for_current(&self) -> bool {
        self.failed
            .as_ref()
            .is_some_and(|f| f.key == self.key && f.file == self.file)
    }

    /// Clears a latched failure so the next frame may attempt reading again.
    pub(crate) fn retry_read(&mut self) {
        self.failed = None;
    }

    /// The box of the whole picture in the work CRS.
    pub(crate) fn work_box(&self, work_epsg: u32) -> Option<[f64; 4]> {
        let (w, h) = (self.size[0] as f64, self.size[1] as f64);
        let corners = [
            place(&self.transform, 0.0, 0.0),
            place(&self.transform, w, 0.0),
            place(&self.transform, w, h),
            place(&self.transform, 0.0, h),
        ];
        let fold = |pick: fn(&[f64; 2]) -> f64| corners.iter().map(pick).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let ((x0, x1), (y0, y1)) = (fold(|c| c[0]), fold(|c| c[1]));
        let source = [x0, y0, x1, y1];
        match self.source_epsg {
            Some(epsg) if epsg != work_epsg => Transformer::new(epsg, work_epsg).and_then(|carry| carry.transform_box(source)).ok(),
            _ => Some(source),
        }
    }

    #[cfg(test)]
    pub(crate) fn fixture(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            file: PathBuf::from("picture.png"),
            size: [4, 4],
            transform: [0.0, 1.0, 0.0, 0.0, 0.0, -1.0],
            source_epsg: Some(5187),
            align_pending: false,
            knock_out_white: false,
            brightness: 0,
            cache_epoch: 0,
            shown: None,
            shown_brightness: 0,
            reading: None,
            read_gen: 0,
            pending_brightness_at: None,
            failed: None,
            spawn_count: 0,
        }
    }

    /// The part of the picture the view `[min x, min y, max x, max y]` (work CRS, `mpp` metres a screen pixel) needs,
    /// with room around it so that a small move of the map needs no new reading; none when none of it is seen.
    pub(crate) fn wanted(&self, view: [f64; 4], mpp: f64, work_epsg: u32) -> Option<Wanted> {
        let in_source = match self.source_epsg {
            Some(epsg) if epsg != work_epsg => Transformer::new(work_epsg, epsg).and_then(|carry| carry.transform_box(view)).ok()?,
            _ => view,
        };
        let corners = [
            [in_source[0], in_source[1]],
            [in_source[2], in_source[1]],
            [in_source[2], in_source[3]],
            [in_source[0], in_source[3]],
        ];
        let pixels: Vec<[f64; 2]> = corners.iter().map(|c| pixel_at(&self.transform, *c)).collect::<Option<_>>()?;
        let (lo_c, hi_c) = pixels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        let (lo_r, hi_r) = pixels.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
        let (pad_c, pad_r) = ((hi_c - lo_c) * 0.5, (hi_r - lo_r) * 0.5);
        let (w, h) = (self.size[0] as f64, self.size[1] as f64);
        let (c0, c1) = ((lo_c - pad_c).floor().max(0.0), (hi_c + pad_c).ceil().min(w));
        let (r0, r1) = ((lo_r - pad_r).floor().max(0.0), (hi_r + pad_r).ceil().min(h));
        if c1 <= c0 || r1 <= r0 {
            return None;
        }
        // Screen pixels to a picture pixel; never more than the file has.
        let pixel_m = (self.transform[1] * self.transform[5] - self.transform[2] * self.transform[4]).abs().sqrt();
        let density = (pixel_m / mpp.max(1e-9)).min(1.0);
        let (cols, rows) = (c1 - c0, r1 - r0);
        let shrink = (MOST_SIDE as f64 / (cols * density).max(rows * density)).min(1.0);
        // Pixel counts well inside usize: the picture's own size bounds them.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (window, size) = (
            [c0 as usize, r0 as usize, cols as usize, rows as usize],
            [((cols * density * shrink).ceil() as usize).max(1), ((rows * density * shrink).ceil() as usize).max(1)],
        );
        Some(Wanted { window, size })
    }

    /// Whether what is shown serves the view at the current brightness: it holds the wanted part, at least nearly as finely.
    pub(super) fn serves(&self, want: &Wanted) -> bool {
        if self.shown_brightness != self.brightness {
            return false;
        }
        self.shown.as_ref().is_some_and(|(shown, _)| {
            let holds = shown.window[0] <= want.window[0]
                && shown.window[1] <= want.window[1]
                && shown.window[0] + shown.window[2] >= want.window[0] + want.window[2]
                && shown.window[1] + shown.window[3] >= want.window[1] + want.window[3];
            let fine = |s: &Wanted| s.size[0] as f64 / s.window[2] as f64;
            holds && fine(shown) >= fine(want) * 0.8
        })
    }

    pub(super) fn start_reading(&mut self, want: Wanted, wake: egui::Context) {
        let (send, receive) = channel();
        let file = self.file.clone();
        let knock_out = self.knock_out_white;
        let brightness = self.brightness;
        let gen = self.read_gen;
        self.spawn_count = self.spawn_count.saturating_add(1);
        std::thread::spawn(move || {
            let result = read_picture(&file, want.window, want.size)
                .map_err(|e| e.0)
                .map(|mut rgba| {
                    if knock_out {
                        knock_out_paper(&mut rgba);
                    }
                    // Pixel loop runs off the UI thread (`BasemapOps.cpp:2319-2322`).
                    if brightness != 0 {
                        apply_brightness(&mut rgba, brightness);
                    }
                    ColorImage::from_rgba_unmultiplied(want.size, &rgba)
                });
            let _ = send.send(result);
            wake.request_repaint();
        });
        self.reading = Some(Reading { want, gen, brightness, receive });
    }

    /// True when an in-flight read matches the current generation and target brightness.
    pub(super) fn has_current_reading(&self) -> bool {
        self.reading
            .as_ref()
            .is_some_and(|r| r.gen == self.read_gen && r.brightness == self.brightness)
    }

    /// What a reading brought, uploaded to GPU; stale generations are discarded, failures latch (C-05).
    pub(super) fn take_arrived(&mut self, ctx: &egui::Context) -> Option<String> {
        let reading = self.reading.as_ref()?;
        match reading.receive.try_recv() {
            Ok(Ok(image)) => {
                let done = self.reading.take()?;
                if done.gen != self.read_gen {
                    return None;
                }
                let texture = ctx.load_texture(format!("{}#{:?}@{}", self.key, done.want.window, done.gen), image, TextureOptions::LINEAR);
                self.shown = Some((done.want, texture));
                self.shown_brightness = done.brightness;
                self.failed = None;
                self.cache_epoch = self.cache_epoch.saturating_add(1);
            }
            Ok(Err(why)) => {
                let done = self.reading.take()?;
                if done.gen != self.read_gen {
                    return None;
                }
                self.failed = Some(PictureFailure { key: self.key.clone(), file: self.file.clone(), message: why.clone() });
                return Some(why);
            }
            Err(TryRecvError::Disconnected) => {
                let done = self.reading.take()?;
                if done.gen != self.read_gen {
                    return None;
                }
                let msg = "왼쪽에 그림을 띄우지 못했습니다.".to_owned();
                self.failed = Some(PictureFailure { key: self.key.clone(), file: self.file.clone(), message: msg.clone() });
                return Some(msg);
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(60)),
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn has_pending_brightness(&self) -> bool {
        self.pending_brightness_at.is_some()
    }

    #[cfg(test)]
    pub(crate) fn failed_message(&self) -> Option<&str> {
        self.failed.as_ref().map(|f| f.message.as_str())
    }

    #[cfg(test)]
    pub(crate) fn spawn_count(&self) -> u32 {
        self.spawn_count
    }

    #[cfg(test)]
    pub(crate) fn shown_brightness(&self) -> i32 {
        self.shown_brightness
    }

    #[cfg(test)]
    pub(crate) fn inject_stale_reading_for_test(&mut self, want: Wanted, brightness: i32, stale_gen: u64) {
        let (tx, rx) = channel();
        let _ = tx.send(Ok(ColorImage::new(want.size, egui::Color32::GRAY)));
        self.reading = Some(Reading { want, gen: stale_gen, brightness, receive: rx });
    }
}

/// `QgsBrightnessContrastFilter::setBrightness` adds the offset to each sample and saturates (`BasemapOps.cpp:2319-2322`).
fn apply_brightness(rgba: &mut [u8], brightness: i32) {
    for px in rgba.chunks_exact_mut(4) {
        for sample in &mut px[..3] {
            let mixed = i32::from(*sample) + brightness;
            *sample = u8::try_from(mixed.clamp(0, 255)).unwrap_or(0);
        }
    }
}
