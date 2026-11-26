//! R7 GeoTIFF export workflow: runtime job state, synchronous export entry point, and ribbon handler
//! (`target/cpp-ref/src/app/MainWindowExport.cpp:57-98`, `src/core/MapGeoTiffExport.cpp:87-223`).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use strata_engine::{write_map_geotiff, MapGeoTiffSpec};

#[path = "map_geotiff_snapshot.rs"]
mod snapshot;

pub(crate) use snapshot::{
    build_map_export_snapshot, canonical_cmp_key, has_exportable_layers, is_source_raster_path,
};

use super::map_offscreen_render::{render_map_rgb888, MapRenderSnapshot};
use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;

const NO_LAYERS_MSG: &str = "내보낼 지도 레이어가 없습니다.";
const SOURCE_OVERWRITE_MSG: &str =
    "지도에 열려 있는 원본 래스터 파일은 덮어쓸 수 없습니다. 다른 이름으로 저장하세요.";

/// Runtime state of a background GeoTIFF export job (stored in `ModalDialogController`).
pub struct GeoTiffExportState {
    pub running: bool,
    pub words: String,
    pub cancel: Arc<AtomicBool>,
    pub output_path: Option<PathBuf>,
    rx: Option<Receiver<Result<PathBuf, String>>>,
}

impl Default for GeoTiffExportState {
    fn default() -> Self {
        Self {
            running: false,
            words: String::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            output_path: None,
            rx: None,
        }
    }
}

impl std::fmt::Debug for GeoTiffExportState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeoTiffExportState")
            .field("running", &self.running)
            .field("words", &self.words)
            .finish_non_exhaustive()
    }
}

impl Clone for GeoTiffExportState {
    fn clone(&self) -> Self {
        Self {
            running: false,
            words: self.words.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            output_path: self.output_path.clone(),
            rx: None,
        }
    }
}

/// Synchronously renders and writes a 3-band RGB888 GeoTIFF (`MapGeoTiffExport::exportToFile`).
pub(crate) fn export_map_geotiff_sync(
    snap: &MapRenderSnapshot,
    dest: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let target = canonical_cmp_key(dest);
    if snap.source_rasters.iter().any(|s| canonical_cmp_key(s) == target) {
        return Err(SOURCE_OVERWRITE_MSG.to_owned());
    }
    let rgb = render_map_rgb888(snap, cancel)?;
    let spec = MapGeoTiffSpec {
        width: snap.width,
        height: snap.height,
        epsg: snap.work_epsg,
        geo_transform: snap.geo_transform,
    };
    write_map_geotiff(dest, &spec, &rgb, cancel).map_err(|e| e.0)
}

impl StrataAppState {
    /// Entry point for ribbon 「GeoTIFF」 on the Map tab (`MainWindowExport.cpp:57-98`).
    pub(crate) fn handle_geotiff_ribbon_click(&mut self) {
        if !has_exportable_layers(self) {
            self.home_map.draw_guide_message = Some(NO_LAYERS_MSG.to_owned());
            self.show_status_message(NO_LAYERS_MSG);
            return;
        }
        let default_name = format!(
            "{}_map.tif",
            if self.project_title.is_empty() { "strata" } else { &self.project_title }
        );
        let mut dialog = rfd::FileDialog::new()
            .set_title("GeoTIFF로 내보내기")
            .add_filter("GeoTIFF (*.tif)", &["tif", "tiff"])
            .set_file_name(&default_name);
        if let Some(dir) = self.survey_path.as_deref().and_then(Path::parent) {
            if dir.is_dir() {
                dialog = dialog.set_directory(dir);
            }
        }
        let Some(mut dest) = dialog.save_file() else { return };
        if dest.extension().is_none() {
            dest.set_extension("tif");
        }
        if is_source_raster_path(self, &dest) {
            self.home_map.draw_guide_message = Some(SOURCE_OVERWRITE_MSG.to_owned());
            self.show_status_message(SOURCE_OVERWRITE_MSG);
            return;
        }
        self.start_geotiff_export_job(dest, 96.0);
    }

    pub(crate) fn start_geotiff_export_job(&mut self, dest: PathBuf, dpi: f32) {
        if self.modals.geotiff_export.running {
            return;
        }
        let snap = match build_map_export_snapshot(self, dpi) {
            Ok(s) => s,
            Err(err) => {
                self.home_map.draw_guide_message = Some(err.clone());
                self.show_status_message(err);
                return;
            }
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        let out_bg = dest.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = export_map_geotiff_sync(&snap, &out_bg, &cancel_bg).map(|()| out_bg);
            let _ = tx.send(res);
        });
        self.modals.geotiff_export.running = true;
        self.modals.geotiff_export.cancel = cancel;
        self.modals.geotiff_export.output_path = Some(dest);
        self.modals.geotiff_export.words = "GeoTIFF 지도 영상을 생성하는 중…".to_owned();
        self.modals.geotiff_export.rx = Some(rx);
        self.modals.active = Some(ActiveModalDialog::GeoTiffExporting);
    }

    /// Polls the background GeoTIFF job; returns `true` while still running.
    pub(crate) fn poll_geotiff_export_job(&mut self) -> bool {
        let Some(rx) = self.modals.geotiff_export.rx.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(path)) => {
                self.modals.geotiff_export.running = false;
                self.modals.geotiff_export.rx = None;
                if self.modals.active == Some(ActiveModalDialog::GeoTiffExporting) {
                    self.modals.active = None;
                }
                let msg = format!("GeoTIFF 저장 완료: {}", path.display());
                self.home_map.draw_guide_message = Some(msg.clone());
                self.show_status_message(msg);
                false
            }
            Ok(Err(err)) => {
                self.modals.geotiff_export.running = false;
                self.modals.geotiff_export.rx = None;
                if self.modals.active == Some(ActiveModalDialog::GeoTiffExporting) {
                    self.modals.active = None;
                }
                self.home_map.draw_guide_message = Some(err.clone());
                self.show_status_message(err);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                self.modals.geotiff_export.running = false;
                self.modals.geotiff_export.rx = None;
                if self.modals.active == Some(ActiveModalDialog::GeoTiffExporting) {
                    self.modals.active = None;
                }
                self.show_status_message("GeoTIFF 내보내기 작업이 중단되었습니다.");
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "map_geotiff_export_tests.rs"]
mod tests;
