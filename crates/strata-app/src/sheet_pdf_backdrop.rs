//! Offscreen map-frame backdrop JPEG rendering for submit-package `조사도면.pdf`
//! (`KaDrawingStudio.cpp:3758-3855`, `PdfExportSettings.cpp:25`).
//!
//! Shares the isolated backdrop-only `SheetScene` / `encode_basemap_jpeg` pipeline with Drawing
//! Studio PDF export. Short-circuits tile waits immediately when offline (`STRATA_OFFLINE=1` ->
//! zero network spawns/sleep) and strictly caps synchronous submit-package capture to 2.0 s on
//! the UI thread (full async submit progress modal is tracked separately for S3-14).

use std::time::{Duration, Instant};

use super::super::sheet_pdf_file::{print_dpi, DESIGN_PX_PER_MM};
use super::super::sheet_scene::{encode_basemap_jpeg, SheetScene};
use crate::app_state::StrataAppState;

/// Upper bound for synchronous submit-package backdrop settling on the UI thread (S3-14 tracks
/// moving the whole submit export flow onto a background progress modal).
const SUBMIT_BACKDROP_MAX_WAIT: Duration = Duration::from_secs(2);

impl StrataAppState {
    pub(crate) fn has_visible_sheet_ref_vectors(&self) -> bool {
        self.left_layers.entries.iter().any(|entry| {
            self.ref_vectors.has(&entry.layer_key)
                && self.home_map.real_survey.is_layer_visible(&entry.label_ko)
        })
    }

    pub(crate) fn has_visible_sheet_tile_layers(&self) -> bool {
        if self.basemap_kind_to_paint().is_some() {
            return true;
        }
        self.left_layers.entries.iter().any(|entry| {
            let is_tile_row = entry.layer_key == "vworld_cadastral_wms"
                || crate::ref_tile_layers::ref_tile_layer(&entry.layer_key).is_some();
            is_tile_row && self.home_map.real_survey.is_layer_visible(&entry.label_ko)
        })
    }

    pub(crate) fn has_visible_sheet_pictures(&self) -> bool {
        self.left_layers.entries.iter().any(|entry| {
            entry.layer_key.starts_with(crate::app_state::picture_layers::PICTURE_PREFIX)
                && self.home_map.real_survey.is_layer_visible(&entry.label_ko)
                && self
                    .pictures
                    .layers
                    .iter()
                    .any(|l| l.key == entry.layer_key && !l.align_pending)
        })
    }

    /// True when `scene` painted arrived tile layers, visible downloaded reference vectors, or
    /// visible georeferenced user pictures, shared by Drawing Studio PDF and submit `조사도면.pdf`.
    pub(crate) fn has_rendered_sheet_backdrop(&self, scene: &SheetScene) -> bool {
        !scene.basemap_empty()
            || self.has_visible_sheet_ref_vectors()
            || self.has_visible_sheet_pictures()
    }

    /// Renders the offscreen backdrop-only JPEG inside `self.drawing.sheet.map_frame`.
    ///
    /// Returns `None` immediately before creating `SheetScene` when offline with no visible
    /// reference vectors or georeferenced pictures, preserving pure vector PDFs and avoiding
    /// host tile cache / API key reads in offline mode.
    pub(crate) fn sheet_pdf_map_jpeg(&mut self) -> Option<(Vec<u8>, [u32; 2])> {
        let wait_for_tiles =
            self.has_visible_sheet_tile_layers() && strata_net::network::is_allowed();
        if !wait_for_tiles
            && !self.has_visible_sheet_ref_vectors()
            && !self.has_visible_sheet_pictures()
        {
            return None;
        }
        let paper_mm = [self.drawing.sheet.width_mm, self.drawing.sheet.height_mm];
        let px_per_mm = self.drawing.screen_px_per_mm.unwrap_or(DESIGN_PX_PER_MM);
        let dpi = print_dpi(paper_mm);
        let mut scene = SheetScene::new_backdrop(paper_mm, px_per_mm, dpi);
        let deadline = Instant::now() + SUBMIT_BACKDROP_MAX_WAIT;
        loop {
            scene.pass(self);
            let done = if wait_for_tiles {
                scene.ready()
            } else {
                scene.settled_local()
            };
            if done || Instant::now() >= deadline {
                break;
            }
            if wait_for_tiles || !scene.is_quiet() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if !self.has_rendered_sheet_backdrop(&scene) {
            return None;
        }
        let f = if self.drawing.sheet.map_frame.is_valid() {
            self.drawing.sheet.map_frame
        } else {
            self.drawing.sheet.standard_chrome().map
        };
        let raster = scene.raster();
        encode_basemap_jpeg(&raster, [f.x_mm, f.y_mm, f.width_mm, f.height_mm], dpi)
    }
}
