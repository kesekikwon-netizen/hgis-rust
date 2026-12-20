//! Shared isolated sheet rendering, target/cpp-ref/src/app/KaDrawingStudio.cpp:3758-3855.
use super::sheet_pdf_file::{picture_size, TILE_WAIT_SECONDS};
use super::sheet_raster::{self, Picture, Textures};
use crate::app_state::picture_layers::{PictureCacheSet, PICTURE_PREFIX};
use crate::app_state::StrataAppState;
use crate::basemap_cadastral_jobs::{shared_tile_fetchers, BasemapFetcher, CadastralFetcher};
use crate::basemap_paint::{CadastralCellCache, TileTextureCache};
use crate::ref_vector::print::PictureSet;
use eframe::egui::{
    self,
    epaint::{ClippedPrimitive, ClippedShape},
    Pos2, RawInput, Rect, Vec2, ViewportId,
};
use std::time::{Duration, Instant};

pub(crate) fn ready(passes: u32, quiet: u32, waited: Duration) -> bool {
    let asked = waited >= crate::basemap_tile_key::VIEW_REST_TIME * 3;
    (passes >= 3 && quiet >= 2 && asked) || waited.as_secs_f32() > TILE_WAIT_SECONDS
}

struct TileSide {
    basemap: TileTextureCache,
    cadastral: CadastralCellCache,
    basemap_fetch: BasemapFetcher,
    cadastral_fetch: CadastralFetcher,
    painted: usize,
}

impl TileSide {
    fn fresh() -> Self {
        let (basemap_fetch, cadastral_fetch) = shared_tile_fetchers();
        Self { basemap: TileTextureCache::default(), cadastral: CadastralCellCache::default(), basemap_fetch, cadastral_fetch, painted: 0 }
    }
    fn settled(&self) -> bool {
        self.basemap_fetch.in_flight_count() == 0 && !self.basemap_fetch.take_done_limited(0).1 && !self.cadastral_fetch.take_done_limited(0).1
    }
    fn requests(&self) -> usize {
        self.basemap_fetch.requests_started() + self.cadastral_fetch.requests_started()
    }
    fn swap(&mut self, app: &mut StrataAppState) {
        std::mem::swap(&mut app.basemap_textures, &mut self.basemap);
        std::mem::swap(&mut app.cadastral_cells, &mut self.cadastral);
        std::mem::swap(&mut app.basemap_fetch, &mut self.basemap_fetch);
        std::mem::swap(&mut app.cadastral_fetch, &mut self.cadastral_fetch);
        std::mem::swap(&mut app.basemap_tiles_painted, &mut self.painted);
    }
}

pub(crate) struct SheetScene {
    ctx: egui::Context,
    textures: Textures,
    pub(crate) paper_mm: [f64; 2],
    pub(crate) dpi: f32,
    px_per_mm: f32,
    pixels_per_point: f32,
    tiles: TileSide,
    pictures: PictureSet,
    user_pictures: PictureCacheSet,
    passes: u32,
    quiet: u32,
    requests: usize,
    started: Instant,
    shapes: Vec<ClippedShape>,
    backdrop_only: bool,
}

pub(crate) struct RasterInput {
    primitives: Vec<ClippedPrimitive>,
    textures: Textures,
    scale: f32,
    /// Full-page pixel size. The print tests paint the whole page; the sheet PDF uses `region_mm`.
    #[allow(dead_code)]
    size: [usize; 2],
    paper_mm: [f64; 2],
    design_px_per_mm: f32,
    dpi: f32,
}

impl RasterInput {
    #[cfg(test)]
    pub(crate) fn paint(self) -> Picture {
        sheet_raster::paint(&self.primitives, &self.textures, self.scale, self.size)
    }
    pub(crate) fn region_mm(&self, rect: [f64; 4], dpi: f32) -> Picture {
        let origin = [rect[0] as f32 * self.design_px_per_mm, rect[1] as f32 * self.design_px_per_mm];
        sheet_raster::paint_region(&self.primitives, &self.textures, self.scale * dpi / self.dpi, picture_size([rect[2], rect[3]], dpi), origin)
    }
    pub(crate) fn thumbnail(&self) -> Picture {
        let dpi = (2400.0 * 25.4 / self.paper_mm[0].max(self.paper_mm[1])) as f32;
        self.region_mm([0.0, 0.0, self.paper_mm[0], self.paper_mm[1]], dpi.min(self.dpi))
    }
}

impl SheetScene {
    pub(crate) fn new(paper_mm: [f64; 2], px_per_mm: f32, dpi: f32) -> Self {
        Self::with_mode(paper_mm, px_per_mm, dpi, false)
    }

    /// Isolated scene rendering only the map backdrop (tiles, reference vectors, heritage badges)
    /// without survey vectors or chrome, for embedding beneath `VectorSheetPdf`.
    pub(crate) fn new_backdrop(paper_mm: [f64; 2], px_per_mm: f32, dpi: f32) -> Self {
        Self::with_mode(paper_mm, px_per_mm, dpi, true)
    }

    fn with_mode(paper_mm: [f64; 2], px_per_mm: f32, dpi: f32, backdrop_only: bool) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::gui_theme_fonts::font_definitions());
        Self {
            ctx,
            textures: Textures::default(),
            paper_mm,
            dpi,
            px_per_mm,
            pixels_per_point: dpi / 25.4 / px_per_mm,
            tiles: TileSide::fresh(),
            pictures: PictureSet::made_at_once(),
            user_pictures: PictureCacheSet::for_sheet(),
            passes: 0,
            quiet: 0,
            requests: 0,
            started: Instant::now(),
            shapes: Vec::new(),
            backdrop_only,
        }
    }

    pub(crate) fn ready(&self) -> bool {
        ready(self.passes, self.quiet, self.started.elapsed())
    }

    /// True once local/offline passes have run at least 3 frames with 2 consecutive quiet frames
    /// (preventing two-stage `pending_badges` -> `pending_placed` heritage badge races).
    pub(crate) fn settled_local(&self) -> bool {
        self.passes >= 3 && self.quiet >= 2
    }

    /// True when the latest pass finished without pending tile, picture, vector, or badge work.
    pub(crate) fn is_quiet(&self) -> bool {
        self.quiet > 0
    }

    pub(crate) fn pass(&mut self, app: &mut StrataAppState) {
        let paper = Rect::from_min_size(Pos2::ZERO, Vec2::new(self.paper_mm[0] as f32, self.paper_mm[1] as f32) * self.px_per_mm);
        let mut raw = RawInput { screen_rect: Some(paper), max_texture_side: Some(16_384), time: Some(f64::from(self.passes) * 0.1), ..Default::default() };
        raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.pixels_per_point);
        self.tiles.swap(app);
        app.ref_vectors.swap_pictures(&mut self.pictures);
        app.pictures.swap_caches(&mut self.user_pictures);
        let (px_per_mm, backdrop_only) = (self.px_per_mm, self.backdrop_only);
        let mut out = self.ctx.run_pass(raw, |ctx| {
            if backdrop_only {
                app.paint_sheet_backdrop_for_pdf(ctx, paper, px_per_mm);
            } else {
                app.paint_sheet_for_print(ctx, paper, px_per_mm);
            }
        });
        // P0-1: inspect offscreen ref-vector and picture busy state BEFORE swapping screen caches
        // back so an in-flight screen job or hidden loading row never blocks SheetScene.
        let shown_refs: Vec<&str> = app
            .left_layers
            .entries
            .iter()
            .filter(|e| {
                app.ref_vectors.has(&e.layer_key)
                    && app.home_map.real_survey.is_layer_visible(&e.label_ko)
            })
            .map(|e| e.layer_key.as_str())
            .collect();
        let shown_pics: Vec<&str> = app
            .left_layers
            .entries
            .iter()
            .filter(|e| {
                e.layer_key.starts_with(PICTURE_PREFIX)
                    && app.home_map.real_survey.is_layer_visible(&e.label_ko)
            })
            .map(|e| e.layer_key.as_str())
            .collect();
        let offscreen_ref_vectors_busy = app.ref_vectors.is_shown_busy(&shown_refs);
        let offscreen_pictures_busy = app.pictures.is_shown_busy(&shown_pics);
        app.pictures.swap_caches(&mut self.user_pictures);
        app.ref_vectors.swap_pictures(&mut self.pictures);
        self.tiles.swap(app);
        self.textures.apply(&mut out.textures_delta);
        self.shapes = out.shapes;
        self.passes += 1;
        // P1-1: snapshot before `poll_pending()` so a pass whose badges arrived after `ctx.run`
        // is not counted as quiet before a subsequent pass paints those badges.
        let badges_busy_during_pass = app.sheet_numbers.is_busy();
        app.sheet_numbers.poll_pending();
        let requests = self.tiles.requests();
        let quiet = requests == self.requests
            && self.tiles.settled()
            && !self.pictures.still_drawing()
            && !self.user_pictures.still_reading()
            && !offscreen_ref_vectors_busy
            && !offscreen_pictures_busy
            && !badges_busy_during_pass
            && !app.sheet_numbers.is_busy();
        self.quiet = if quiet { self.quiet + 1 } else { 0 };
        self.requests = requests;
    }

    pub(crate) fn basemap_empty(&self) -> bool {
        self.tiles.basemap.is_empty() && self.tiles.cadastral.is_empty()
    }

    pub(crate) fn raster(&mut self) -> RasterInput {
        RasterInput {
            primitives: self.ctx.tessellate(std::mem::take(&mut self.shapes), self.pixels_per_point),
            textures: std::mem::take(&mut self.textures),
            scale: self.pixels_per_point,
            size: picture_size(self.paper_mm, self.dpi),
            paper_mm: self.paper_mm,
            design_px_per_mm: self.px_per_mm,
            dpi: self.dpi,
        }
    }
}

/// Encodes the arrived basemap/cadastral picture inside `frame_mm` as JPEG off the UI thread.
pub(crate) fn encode_basemap_jpeg(raster: &RasterInput, frame_mm: [f64; 4], dpi: f32) -> Option<(Vec<u8>, [u32; 2])> {
    let picture = raster.region_mm(frame_mm, dpi);
    let width = u32::try_from(picture.size[0]).ok()?;
    let height = u32::try_from(picture.size[1]).ok()?;
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
        .encode(&picture.rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some((jpeg, [width, height]))
}

#[cfg(test)]
#[path = "sheet_scene_tests.rs"]
mod tests;
