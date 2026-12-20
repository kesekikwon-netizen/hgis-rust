//! Shared isolated sheet rendering, target/cpp-ref/src/app/KaDrawingStudio.cpp:3758-3855.
use super::sheet_pdf_file::{picture_size, TILE_WAIT_SECONDS};
use super::sheet_raster::{self, Picture, Textures};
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
        let (px_per_mm, backdrop_only) = (self.px_per_mm, self.backdrop_only);
        let out = self.ctx.run(raw, |ctx| {
            if backdrop_only {
                app.paint_sheet_backdrop_for_pdf(ctx, paper, px_per_mm);
            } else {
                app.paint_sheet_for_print(ctx, paper, px_per_mm);
            }
        });
        app.ref_vectors.swap_pictures(&mut self.pictures);
        self.tiles.swap(app);
        self.textures.apply(&out.textures_delta);
        self.shapes = out.shapes;
        self.passes += 1;
        app.sheet_numbers.poll_pending();
        let requests = self.tiles.requests();
        let quiet = requests == self.requests
            && self.tiles.settled()
            && !self.pictures.still_drawing()
            && !app.ref_vectors.is_busy()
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
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::ref_vector::map::tests::{draw_survey_area, CENTRE};
    use std::sync::{Arc, Condvar, Mutex};
    use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
    use strata_refmap::heritage::{CODE_COLUMN, DATASETS, NAME_COLUMN, TABLE};
    use strata_refmap::heritage_load::Loaded;

    fn heritage_copy(dir: &std::path::Path) -> Loaded {
        let file = dir.join("국가지정유산.gpkg");
        let layout = TableLayout {
            table: TABLE,
            epsg: 5187,
            kind: ShapeKind::Polygons,
            columns: &[(NAME_COLUMN, ColumnKind::Text), (CODE_COLUMN, ColumnKind::Text)],
        };
        let (x, y, h) = (CENTRE[0] + 100.0, CENTRE[1], 20.0);
        let ring = vec![[x - h, y - h], [x + h, y - h], [x + h, y + h], [x - h, y + h], [x - h, y - h]];
        let row = Row {
            shapes: Shapes::Polygons(vec![vec![ring]]),
            cells: vec![Cell::Text("가 산성".to_owned()), Cell::Null],
        };
        write_new_table(&file, &layout, &mut std::iter::once(row)).unwrap();
        Loaded { title: "국가지정유산".to_owned(), file, sites: 1, kind: ShapeKind::Polygons, named: true }
    }

    /// `SheetScene::ready()` must wait while async `sheet_numbers` is busy, then become ready once completed.
    #[test]
    fn sheet_scene_waits_for_async_sheet_numbers_before_ready() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = StrataAppState::new_startup();
        draw_survey_area(&mut app, CENTRE, 5187);
        app.drawing.sheet_center = Some(CENTRE);
        app.show_heritage_layers(&DATASETS[0], &[heritage_copy(dir.path())]);

        let latch = Arc::new((Mutex::new(false), Condvar::new()));
        let worker_latch = Arc::clone(&latch);
        app.sheet_numbers.set_test_gate(Some(Arc::new(move || {
            let (lock, cv) = &*worker_latch;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cv.wait(open).unwrap();
            }
        })));

        let mut scene = SheetScene::new([210.0, 297.0], 1.65, 300.0);
        scene.started = Instant::now() - crate::basemap_tile_key::VIEW_REST_TIME * 4;
        for _ in 0..4 {
            scene.pass(&mut app);
        }
        assert!(app.sheet_numbers.is_busy(), "background sheet_numbers worker should still be blocked");
        assert!(!scene.ready(), "SheetScene must not report ready while sheet_numbers is busy");

        {
            let (lock, cv) = &*latch;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while !scene.ready() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            scene.pass(&mut app);
        }
        assert!(!app.sheet_numbers.is_busy(), "sheet_numbers should be idle once settled");
        assert!(scene.ready(), "SheetScene must become ready once sheet_numbers completes");
    }
}
