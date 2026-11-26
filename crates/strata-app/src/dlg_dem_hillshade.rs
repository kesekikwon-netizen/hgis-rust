//! D3-12 DEM hillshade file dialog and background runner
//! (`target/cpp-ref/src/app/MainWindow.cpp:1707-1774`, `src/core/DemHillshadeFile.cpp:51-138`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui::{self, Color32, Stroke, Vec2};
use strata_engine::{hillshade_output_path, run_hillshade_file, HillshadeMode, HillshadeOptions};
use strata_types::crs::CrsCode;

use crate::app_state::picture_layers::{picture_layer_of, PICTURE_PREFIX};
use crate::app_state::StrataAppState;
use crate::dialogs_modal::{render_strata_modal_header, ActiveModalDialog};

const HILLSHADE_TITLE: &str = "음영기복";
const HILLSHADE_LOADED_MSG: &str = "음영기복을 참조 지도에 올렸습니다.";

/// State of the DEM hillshade options modal and worker (stored in `ModalDialogController`).
pub struct DemHillshadeState {
    pub dem_path: PathBuf,
    pub mode: HillshadeMode,
    pub azimuth_deg: f64,
    pub altitude_deg: f64,
    pub z_factor: f64,
    pub running: bool,
    pub status: String,
    pub cancel: Arc<AtomicBool>,
    pub pick_path_override: Option<PathBuf>,
    pub save_path_override: Option<PathBuf>,
    rx: Option<Receiver<Result<PathBuf, String>>>,
}

impl Default for DemHillshadeState {
    fn default() -> Self {
        Self {
            dem_path: PathBuf::new(),
            mode: HillshadeMode::Multi,
            azimuth_deg: 315.0,
            altitude_deg: 45.0,
            z_factor: 1.0,
            running: false,
            status: String::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            pick_path_override: None,
            save_path_override: None,
            rx: None,
        }
    }
}

impl std::fmt::Debug for DemHillshadeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DemHillshadeState")
            .field("dem_path", &self.dem_path)
            .field("mode", &self.mode)
            .field("running", &self.running)
            .finish_non_exhaustive()
    }
}

impl Clone for DemHillshadeState {
    fn clone(&self) -> Self {
        Self {
            dem_path: self.dem_path.clone(),
            mode: self.mode,
            azimuth_deg: self.azimuth_deg,
            altitude_deg: self.altitude_deg,
            z_factor: self.z_factor,
            running: false,
            status: self.status.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            pick_path_override: self.pick_path_override.clone(),
            save_path_override: self.save_path_override.clone(),
            rx: None,
        }
    }
}

impl StrataAppState {
    /// Picks a DEM GeoTIFF file and opens the hillshade options modal (`MainWindow.cpp:1707-1725`).
    pub(crate) fn open_dem_hillshade_picker(&mut self) {
        let picked = if let Some(override_path) = self.modals.dem_hillshade.pick_path_override.take() {
            Some(override_path)
        } else {
            let mut dialog = rfd::FileDialog::new()
                .set_title("DEM GeoTIFF 파일 선택")
                .add_filter("DEM GeoTIFF (*.tif)", &["tif", "tiff"]);
            if let Some(dir) = self.survey_path.as_deref().and_then(Path::parent) {
                if dir.is_dir() {
                    dialog = dialog.set_directory(dir);
                }
            }
            dialog.pick_file()
        };
        if let Some(path) = picked {
            self.open_dem_hillshade_for_file(path);
        }
    }

    pub(crate) fn open_dem_hillshade_for_file(&mut self, path: PathBuf) {
        let hs = &mut self.modals.dem_hillshade;
        hs.cancel.store(true, Ordering::Release);
        hs.dem_path = path;
        hs.mode = HillshadeMode::Multi;
        hs.azimuth_deg = 315.0;
        hs.altitude_deg = 45.0;
        hs.z_factor = 1.0;
        hs.running = false;
        hs.status.clear();
        hs.rx = None;
        self.modals.active = Some(ActiveModalDialog::DemHillshade);
    }

    /// Starts background strip-based Horn 3×3 hillshade generation (`MainWindow.cpp:1735-1774`).
    pub(crate) fn start_dem_hillshade_job(&mut self) {
        if self.modals.dem_hillshade.running {
            return;
        }
        let dem_path = self.modals.dem_hillshade.dem_path.clone();
        if !dem_path.is_file() {
            self.modals.dem_hillshade.status = "선택한 DEM 파일을 찾을 수 없습니다.".to_owned();
            return;
        }
        let out_path = if let Some(custom) = self.modals.dem_hillshade.save_path_override.take() {
            custom
        } else {
            hillshade_output_path(&dem_path, self.survey_path.as_deref())
        };
        let opts = HillshadeOptions {
            mode: self.modals.dem_hillshade.mode,
            azimuth_deg: self.modals.dem_hillshade.azimuth_deg.clamp(0.0, 360.0),
            altitude_deg: self.modals.dem_hillshade.altitude_deg.clamp(1.0, 90.0),
            z_factor: self.modals.dem_hillshade.z_factor.clamp(0.01, 50.0),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        let out_bg = out_path.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = run_hillshade_file(&dem_path, &out_bg, &opts, None, &cancel_bg)
                .map(|()| out_bg)
                .map_err(|e| e.0);
            let _ = tx.send(res);
        });
        let hs = &mut self.modals.dem_hillshade;
        hs.running = true;
        hs.cancel = cancel;
        hs.rx = Some(rx);
        hs.status = "음영기복 GeoTIFF를 생성하는 중…".to_owned();
    }

    /// Polls the hillshade worker; returns `true` while still running.
    pub(crate) fn poll_dem_hillshade_job(&mut self) -> bool {
        let Some(rx) = self.modals.dem_hillshade.rx.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(out_path)) => {
                self.modals.dem_hillshade.running = false;
                self.modals.dem_hillshade.rx = None;
                let work_epsg = CrsCode::from(self.work_crs).epsg_number();
                let key = format!("{PICTURE_PREFIX}{HILLSHADE_TITLE}");
                if let Some((layer, _)) = picture_layer_of(&out_path, key, work_epsg) {
                    self.put_picture_row(layer, HILLSHADE_TITLE);
                    self.show_status_message(HILLSHADE_LOADED_MSG);
                    self.home_map.draw_guide_message = Some(HILLSHADE_LOADED_MSG.to_owned());
                    self.modals.dem_hillshade.status = HILLSHADE_LOADED_MSG.to_owned();
                } else {
                    let msg = format!("음영기복 파일을 생성했지만 지도에 올리지 못했습니다: {}", out_path.display());
                    self.show_status_message(msg.clone());
                    self.modals.dem_hillshade.status = msg;
                }
                if self.modals.active == Some(ActiveModalDialog::DemHillshade) {
                    self.modals.active = None;
                }
                false
            }
            Ok(Err(err)) => {
                self.modals.dem_hillshade.running = false;
                self.modals.dem_hillshade.rx = None;
                self.modals.dem_hillshade.status = err.clone();
                self.show_status_message(err);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                self.modals.dem_hillshade.running = false;
                self.modals.dem_hillshade.rx = None;
                self.modals.dem_hillshade.status = "음영기복 생성 작업이 중단되었습니다.".to_owned();
                false
            }
        }
    }
}

pub(crate) fn render_dem_hillshade(app: &mut StrataAppState, ctx: &egui::Context, open: &mut bool) {
    let running = app.poll_dem_hillshade_job();
    if app.modals.active != Some(ActiveModalDialog::DemHillshade) {
        *open = false;
        return;
    }
    let mut start_clicked = false;
    let mut cancel_clicked = false;
    let size = [460.0_f32.min(ctx.screen_rect().width() - 32.0), 270.0];
    egui::Modal::new(egui::Id::new("ka_modal_dem_hillshade"))
        .backdrop_color(Color32::from_black_alpha(70))
        .frame(egui::Frame::window(&ctx.style()))
        .show(ctx, |ui| {
            ui.set_width(size[0]);
            render_strata_modal_header(ui, "지형분석 — DEM 음영기복 만들기", open);
            ui.label(
                egui::RichText::new(format!("DEM: {}", app.modals.dem_hillshade.dem_path.display()))
                    .size(11.5)
                    .color(Color32::from_rgb(90, 88, 82)),
            );
            ui.add_space(6.0);
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal(|ui| {
                    ui.label("방식:");
                    ui.radio_value(&mut app.modals.dem_hillshade.mode, HillshadeMode::Multi, "다중광원");
                    ui.radio_value(&mut app.modals.dem_hillshade.mode, HillshadeMode::Single, "단방향");
                });
                let single = app.modals.dem_hillshade.mode == HillshadeMode::Single;
                ui.add_enabled_ui(single, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("방위각 (0~360°):");
                        ui.add(egui::DragValue::new(&mut app.modals.dem_hillshade.azimuth_deg).range(0.0..=360.0).speed(1.0));
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("고도각 (1~90°):");
                    ui.add(egui::DragValue::new(&mut app.modals.dem_hillshade.altitude_deg).range(1.0..=90.0).speed(1.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Z 계수 (0.01~50):");
                    ui.add(egui::DragValue::new(&mut app.modals.dem_hillshade.z_factor).range(0.01..=50.0).speed(0.1));
                });
            });
            if !app.modals.dem_hillshade.status.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(&app.modals.dem_hillshade.status)
                        .size(11.5)
                        .color(Color32::from_rgb(70, 68, 62)),
                );
            }
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close_lbl = if running { "취소" } else { "닫기" };
                let close_btn = egui::Button::new(close_lbl)
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(155, 152, 142)))
                    .corner_radius(5.0)
                    .min_size(Vec2::new(64.0, 28.0));
                cancel_clicked = ui.add(close_btn).clicked();
                let run_btn = egui::Button::new(egui::RichText::new("음영 만들기").color(Color32::WHITE).strong())
                    .fill(Color32::from_rgb(181, 87, 58))
                    .corner_radius(5.0)
                    .min_size(Vec2::new(110.0, 28.0));
                start_clicked = ui.add_enabled(!running, run_btn).clicked();
            });
        });
    if start_clicked {
        app.start_dem_hillshade_job();
    }
    if cancel_clicked || !*open {
        if app.modals.dem_hillshade.running {
            *open = true;
            app.modals.dem_hillshade.cancel.store(true, Ordering::Release);
            app.modals.dem_hillshade.status = "음영기복 생성을 취소하는 중…".to_owned();
        } else {
            *open = false;
        }
    }
    if app.modals.dem_hillshade.running {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

#[cfg(test)]
#[path = "dlg_dem_hillshade_tests.rs"]
mod tests;
