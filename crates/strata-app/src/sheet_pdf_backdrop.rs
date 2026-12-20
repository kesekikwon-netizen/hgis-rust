//! Offscreen map-frame backdrop JPEG rendering for submit-package `조사도면.pdf`
//! (`KaDrawingStudio.cpp:3758-3855`, `PdfExportSettings.cpp:25`).
//!
//! Uses the same isolated `SheetScene` / `encode_basemap_jpeg` pipeline as Drawing Studio PDF
//! export, staying offline-safe (`STRATA_OFFLINE=1` -> zero live HTTP via `network::is_allowed()`).

use std::time::{Duration, Instant};

use super::super::sheet_pdf_file::{print_dpi, DESIGN_PX_PER_MM, TILE_WAIT_SECONDS};
use super::super::sheet_scene::{encode_basemap_jpeg, SheetScene};
use crate::app_state::StrataAppState;

impl StrataAppState {
    fn has_visible_sheet_ref_vectors(&self) -> bool {
        self.left_layers.entries.iter().any(|entry| {
            self.ref_vectors.has(&entry.layer_key)
                && self.home_map.real_survey.is_layer_visible(&entry.label_ko)
        })
    }

    fn has_visible_sheet_tile_layers(&self) -> bool {
        if self.basemap_kind_to_paint().is_some() {
            return true;
        }
        self.left_layers.entries.iter().any(|entry| {
            let is_tile_row = entry.layer_key == "vworld_cadastral_wms"
                || crate::ref_tile_layers::ref_tile_layer(&entry.layer_key).is_some();
            is_tile_row && self.home_map.real_survey.is_layer_visible(&entry.label_ko)
        })
    }

    /// Renders the offscreen map-frame backdrop JPEG for the active working sheet.
    ///
    /// Returns `None` when neither basemap/cadastral/reference tiles arrived nor any visible
    /// downloaded reference vector layer is present, preserving pure vector PDFs when no
    /// raster/reference backdrop exists.
    pub(crate) fn sheet_pdf_map_jpeg(&mut self) -> Option<(Vec<u8>, [u32; 2])> {
        let has_ref_vectors = self.has_visible_sheet_ref_vectors();
        let has_tile_layers = self.has_visible_sheet_tile_layers();
        if !has_ref_vectors && !has_tile_layers {
            return None;
        }
        let paper_mm = [self.drawing.sheet.width_mm, self.drawing.sheet.height_mm];
        let px_per_mm = self.drawing.screen_px_per_mm.unwrap_or(DESIGN_PX_PER_MM);
        let dpi = print_dpi(paper_mm);
        let mut scene = SheetScene::new(paper_mm, px_per_mm, dpi);
        let deadline = Instant::now() + Duration::from_secs_f32(TILE_WAIT_SECONDS);
        if has_tile_layers {
            while !scene.ready() && Instant::now() < deadline {
                scene.pass(self);
                if !scene.ready() {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        } else {
            // Local reference vectors render synchronously via `PictureSet::made_at_once()`.
            for _ in 0..3 {
                scene.pass(self);
            }
            while self.sheet_numbers.is_busy() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
                scene.pass(self);
            }
            // Paint one final pass after `poll_pending()` settles so finished badges appear in shapes.
            scene.pass(self);
        }
        if scene.basemap_empty() && !has_ref_vectors {
            return None;
        }
        let f = self.drawing.sheet.map_frame;
        let raster = scene.raster();
        encode_basemap_jpeg(&raster, [f.x_mm, f.y_mm, f.width_mm, f.height_mm], dpi)
    }
}
