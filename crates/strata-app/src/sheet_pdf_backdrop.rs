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

    /// True when the sheet has at least one visible tile layer or downloaded reference vector
    /// layer capable of contributing a map backdrop.
    pub(crate) fn has_visible_sheet_backdrop(&self) -> bool {
        self.has_visible_sheet_tile_layers() || self.has_visible_sheet_ref_vectors()
    }

    /// True when `scene` painted either arrived tile layers or visible downloaded reference
    /// vectors, shared by both Drawing Studio PDF export and submit-package `조사도면.pdf`.
    pub(crate) fn has_rendered_sheet_backdrop(&self, scene: &SheetScene) -> bool {
        !scene.basemap_empty() || self.has_visible_sheet_ref_vectors()
    }

    /// Renders the offscreen backdrop-only JPEG inside `self.drawing.sheet.map_frame`.
    ///
    /// Returns `None` when neither tile layers arrived nor visible reference vectors exist,
    /// preserving pure vector PDFs when no backdrop was painted.
    pub(crate) fn sheet_pdf_map_jpeg(&mut self) -> Option<(Vec<u8>, [u32; 2])> {
        if !self.has_visible_sheet_backdrop() {
            return None;
        }
        let paper_mm = [self.drawing.sheet.width_mm, self.drawing.sheet.height_mm];
        let px_per_mm = self.drawing.screen_px_per_mm.unwrap_or(DESIGN_PX_PER_MM);
        let dpi = print_dpi(paper_mm);
        let mut scene = SheetScene::new_backdrop(paper_mm, px_per_mm, dpi);
        let deadline = Instant::now() + SUBMIT_BACKDROP_MAX_WAIT;
        let wait_for_tiles =
            self.has_visible_sheet_tile_layers() && strata_net::network::is_allowed();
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
        let f = self.drawing.sheet.map_frame;
        let raster = scene.raster();
        encode_basemap_jpeg(&raster, [f.x_mm, f.y_mm, f.width_mm, f.height_mm], dpi)
    }
}
