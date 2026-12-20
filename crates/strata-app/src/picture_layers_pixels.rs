//! Original-pixel image pane (`KaImageView.cpp:139-215`, `KaAlignImageDetail.cpp:14-96`)
//! and paper-scan ink display (`GeorefService.cpp:526-610`, `BasemapOps.cpp:193-215,2316-2329`).

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Pos2, Rect};
use strata_engine::PictureInfo;

use super::read::{PictureCache, SLOT_MAP};
use super::{PictureLayer, Wanted, MOST_SIDE};

/// White collar knockout threshold (`TransparentThreeValuePixel(255,255,255,0,16,16,16)`, `BasemapOps.cpp:211`).
#[cfg(test)]
const PAPER: u8 = 255 - 16;
/// Minimum RGB channel counted as bright paper in `looksLikePaperScan` (`GeorefService.cpp:550`).
const SCAN_WHITE_MIN: u8 = 236;
/// Minimum percentage of bright paper pixels for a scanned map (`GeorefService.cpp:554`).
const SCAN_WHITE_PCT: u64 = 42;
/// Fuzzy tolerance (8) around white `(255,255,255)` for ink-scan paper knockout (`GeorefService.cpp:579`).
const INK_PAPER_MIN: u8 = 255 - 8;
/// C++ `styleAlignedInkScan` tone filter parameters (`GeorefService.cpp:572-574`).
const INK_CONTRAST: f64 = 55.0;
const INK_BRIGHTNESS: i32 = -28;
const INK_GAMMA: f64 = 0.75;

/// Makes near-white paper pixels (`>= 239` on all channels) transparent (`BasemapOps.cpp:211`).
#[cfg(test)]
pub(crate) fn knock_out_paper(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[0] >= PAPER && p[1] >= PAPER && p[2] >= PAPER) {
        pixel[3] = 0;
    }
}

/// `QgsBrightnessContrastFilter::setBrightness` adds the offset to each RGB sample and saturates (`BasemapOps.cpp:2319-2322`).
pub(crate) fn apply_brightness(rgba: &mut [u8], brightness: i32) {
    let clamped = brightness.clamp(-255, 255);
    for px in rgba.chunks_exact_mut(4) {
        for sample in &mut px[..3] {
            let mixed = i32::from(*sample) + clamped;
            *sample = u8::try_from(mixed.clamp(0, 255)).unwrap_or(0);
        }
    }
}

/// C++ `GeorefService::looksLikePaperScan` (`GeorefService.cpp:526-555`):
/// true when at least 42% of opaque/non-transparent RGBA pixels have R, G, B >= 236.
pub(crate) fn looks_like_paper_scan(rgba: &[u8]) -> bool {
    let mut white: u64 = 0;
    let mut total: u64 = 0;
    for px in rgba.chunks_exact(4) {
        if px[3] == 0 {
            continue;
        }
        total += 1;
        if px[0] >= SCAN_WHITE_MIN && px[1] >= SCAN_WHITE_MIN && px[2] >= SCAN_WHITE_MIN {
            white += 1;
        }
    }
    total > 0 && white.saturating_mul(100) / total >= SCAN_WHITE_PCT
}

/// Pixel-sample classification with the C++ file-extension fallback when no opaque samples exist
/// (`GeorefService.cpp:556-560`).
pub(crate) fn classify_paper_scan(rgba: &[u8], path: &Path) -> bool {
    if rgba.chunks_exact(4).any(|px| px[3] > 0) {
        return looks_like_paper_scan(rgba);
    }
    extension_looks_like_scan(path)
}

fn extension_looks_like_scan(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if matches!(ext.as_str(), "tif" | "tiff" | "gtiff") {
        return false;
    }
    matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp" | "gif")
}

/// Dedicated `<= 32x32` nearest-neighbour file classification matching C++ `GeorefService::looksLikePaperScan`
/// (`GeorefService.cpp:530-560`), run off the UI thread (or in offscreen export).
pub(crate) fn file_looks_like_paper_scan(path: &Path, full_size: [usize; 2]) -> bool {
    if full_size[0] >= 2 && full_size[1] >= 2 {
        if let Ok(sample) = PictureInfo::read_sample_nearest(path, [32, 32]) {
            return classify_paper_scan(&sample, path);
        }
    }
    extension_looks_like_scan(path)
}

/// 256-entry LUT matching C++ `QgsBrightnessContrastFilter` order (`GeorefService.cpp:571-575`,
/// `BasemapOps.cpp:2319-2322`): contrast (`+55` -> `f = 1.55^2`) BEFORE brightness
/// (`(-28 + extra).clamp(-255, 255)`), then gamma (`pow(x/255, 1/0.75)` to darken faint ink).
fn build_ink_lut(extra_brightness: i32) -> [u8; 256] {
    let shift = f64::from((INK_BRIGHTNESS + extra_brightness).clamp(-255, 255));
    let contrast_factor = ((100.0 + INK_CONTRAST) / 100.0).powi(2);
    let gamma_exp = 1.0 / INK_GAMMA;
    let mut lut = [0_u8; 256];
    for (v, slot) in lut.iter_mut().enumerate() {
        let contrasted = ((v as f64 / 255.0 - 0.5) * contrast_factor + 0.5) * 255.0;
        let brightened = (contrasted + shift).clamp(0.0, 255.0);
        let darkened = ((brightened / 255.0).powf(gamma_exp) * 255.0).round().clamp(0.0, 255.0);
        *slot = darkened as u8;
    }
    lut
}

/// Transforms straight RGBA paper-scan pixels in-place into **premultiplied sRGBA** matching C++
/// `GeorefService::styleAlignedInkScan` (`GeorefService.cpp:563-583`, contrast=55, brightness=-28,
/// gamma=0.75, white knockout tol 8, `QPainter::CompositionMode_Multiply`).
///
/// Using Porter-Duff Color-to-Alpha-White (`m = min(r,g,b)`, `a = 255 - m`, `premul = [r-m, g-m, b-m, a]`)
/// reproduces `CompositionMode_Multiply` identically under egui's premultiplied `SrcOver` for all
/// grayscale ink over any background while preserving colored ink lines over white paper.
pub(crate) fn apply_ink_scan_premultiplied(rgba: &mut [u8], extra_brightness: i32) {
    let lut = build_ink_lut(extra_brightness);
    for px in rgba.as_chunks_mut::<4>().0 {
        let orig_a = px[3];
        if orig_a == 0 || (px[0] >= INK_PAPER_MIN && px[1] >= INK_PAPER_MIN && px[2] >= INK_PAPER_MIN) {
            *px = [0, 0, 0, 0];
            continue;
        }
        let r = lut[usize::from(px[0])];
        let g = lut[usize::from(px[1])];
        let b = lut[usize::from(px[2])];
        let m = r.min(g).min(b);
        let a = 255 - m;
        if a == 0 {
            *px = [0, 0, 0, 0];
            continue;
        }
        let premul = [r - m, g - m, b - m, a];
        if orig_a == 255 {
            *px = premul;
        } else {
            let scale = |c: u8| ((u16::from(c) * u16::from(orig_a) + 127) / 255) as u8;
            *px = premul.map(scale);
        }
    }
}

/// Converts raw straight RGBA pixels into an egui `ColorImage`, applying C++ `styleAlignedInkScan`
/// for paper scans (`GeorefService.cpp:563-583`) or preserving natural colors for aerial/color rasters
/// (`GeorefService.cpp:585-601`).
pub(crate) fn style_rgba_to_image(mut rgba: Vec<u8>, size: [usize; 2], is_paper_scan: bool, brightness: i32) -> ColorImage {
    if is_paper_scan {
        apply_ink_scan_premultiplied(&mut rgba, brightness);
        ColorImage::from_rgba_premultiplied(size, &rgba)
    } else {
        if brightness != 0 {
            apply_brightness(&mut rgba, brightness);
        }
        ColorImage::from_rgba_unmultiplied(size, &rgba)
    }
}

pub(crate) struct PixelView {
    reader: PictureLayer,
    pub centre: [f64; 2],
    pub zoom: f64,
    pub error: Option<String>,
}

impl Clone for PixelView {
    fn clone(&self) -> Self {
        let mut copy = Self::new(&self.reader);
        copy.centre = self.centre;
        copy.zoom = self.zoom;
        copy
    }
}

impl std::fmt::Debug for PixelView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PixelView").field("size", &self.reader.size).finish()
    }
}

impl PixelView {
    pub(crate) fn new(layer: &PictureLayer) -> Self {
        Self {
            reader: PictureLayer {
                key: layer.key.clone(),
                file: layer.file.clone(),
                size: layer.size,
                transform: layer.transform,
                source_epsg: layer.source_epsg,
                align_pending: true,
                knock_out_white: false,
                brightness: 0,
                cache_epoch: 0,
                cache: PictureCache::raw_pixel_view(),
            },
            centre: [layer.size[0] as f64 * 0.5, layer.size[1] as f64 * 0.5],
            zoom: 1.0,
            error: None,
        }
    }

    /// Clears both the UI error string and the underlying failure latch so a retry can proceed.
    pub(crate) fn clear_error(&mut self) {
        self.error = None;
        self.reader.retry_read();
    }

    pub(crate) fn scale(&self, rect: Rect) -> f64 {
        (f64::from(rect.width()) / self.reader.size[0] as f64)
            .min(f64::from(rect.height()) / self.reader.size[1] as f64)
            * self.zoom
    }

    pub(crate) fn screen(&self, rect: Rect, pixel: [f64; 2]) -> Pos2 {
        let scale = self.scale(rect);
        Pos2::new(
            rect.center().x + ((pixel[0] - self.centre[0]) * scale) as f32,
            rect.center().y + ((pixel[1] - self.centre[1]) * scale) as f32,
        )
    }

    pub(crate) fn pixel(&self, rect: Rect, at: Pos2) -> [f64; 2] {
        let scale = self.scale(rect);
        [
            self.centre[0] + f64::from(at.x - rect.center().x) / scale,
            self.centre[1] + f64::from(at.y - rect.center().y) / scale,
        ]
    }

    pub(crate) fn paint(&mut self, ctx: &egui::Context, p: &egui::Painter, rect: Rect) {
        let scale = self.scale(rect);
        if !rect.is_positive() || !scale.is_finite() || scale <= 0.0 {
            return;
        }
        // If caller reset `self.error = None` (e.g. "화면 맞춤"), unlatch the reader failure too.
        if self.error.is_none() && self.reader.is_failed_for_current(SLOT_MAP) {
            self.clear_error();
        }
        if let Some(why) = self.reader.take_arrived(SLOT_MAP, ctx) {
            self.error = Some(why);
        }
        let (low, high) = (self.pixel(rect, rect.left_top()), self.pixel(rect, rect.right_bottom()));
        let first = [low[0].floor().max(0.0), low[1].floor().max(0.0)];
        let last = [high[0].ceil().min(self.reader.size[0] as f64), high[1].ceil().min(self.reader.size[1] as f64)];
        let mut visible_window = None;
        if last[0] > first[0] && last[1] > first[1] {
            let window = [first[0] as usize, first[1] as usize, (last[0] - first[0]) as usize, (last[1] - first[1]) as usize];
            visible_window = Some(window);
            let density = (scale * f64::from(ctx.pixels_per_point().max(1.0))).min(1.0);
            let max_side = MOST_SIDE.min(ctx.input(|i| i.max_texture_side).max(1));
            let shrink = (max_side as f64 / (window[2].max(window[3]) as f64 * density)).min(1.0);
            let size = [
                ((window[2] as f64 * density * shrink).ceil() as usize).max(1),
                ((window[3] as f64 * density * shrink).ceil() as usize).max(1),
            ];
            let wanted = Wanted { window, size };
            let now = Instant::now();
            let dragging = crate::basemap_tile_key::is_map_drag_in_progress(ctx, rect);
            if self.error.is_none() && !self.reader.is_failed_for_current(SLOT_MAP) {
                if self.reader.serves(SLOT_MAP, window, &wanted) {
                    self.reader.clear_pending_detail(SLOT_MAP);
                } else if self.reader.has_current_reading(SLOT_MAP) {
                    self.reader.track_inflight_detail(SLOT_MAP, wanted, now, dragging);
                } else {
                    let has_stand_in = self.reader.has_live_texture_for(SLOT_MAP, 0);
                    if !has_stand_in {
                        if self.reader.start_reading(SLOT_MAP, wanted, ctx.clone()) {
                            ctx.request_repaint_after(Duration::from_millis(30));
                        } else {
                            ctx.request_repaint_after(Duration::from_millis(60));
                        }
                    } else if dragging {
                        self.reader.reset_detail_debounce(SLOT_MAP, wanted, now);
                    } else if self.reader.poll_detail_debounce(SLOT_MAP, wanted, now, ctx) {
                        if self.reader.start_reading(SLOT_MAP, wanted, ctx.clone()) {
                            ctx.request_repaint_after(Duration::from_millis(30));
                        } else {
                            ctx.request_repaint_after(Duration::from_millis(60));
                        }
                    }
                }
            }
        }
        if let Some((want, texture)) = self.reader.display_texture(SLOT_MAP, visible_window) {
            let [x, y, w, h] = want.window.map(|v| v as f64);
            let target = Rect::from_min_max(self.screen(rect, [x, y]), self.screen(rect, [x + w, y + h]));
            p.with_clip_rect(rect).image(
                texture.id(),
                target,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
    }
}

#[cfg(test)]
#[path = "picture_layers_pixels_tests.rs"]
mod tests;
