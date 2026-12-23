//! Background offline DEM-based landform classification runner (`지형분류(DEM 분석)`).
//!
//! Resolves DEM raster files off the UI thread, runs `strata_engine::build_dem_landform_gpkg` into
//! a fresh `ka-hgis-reference-XXXXXX/지형분류_DEM.gpkg` folder (or a `ShutdownHub`-tracked scratch
//! folder when no survey is open), drives `DownloadJobList` progress/cancel safely without `APP-1`
//! drop traps, and mounts the finished GeoPackage under `DEM_LANDFORM_KEY`.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use strata_engine::{build_dem_landform_gpkg, Scope};
use strata_refmap::transfer::new_storage;
use strata_types::crs::CrsCode;

use super::soil_topics::{dem_landform_spec, DEM_LANDFORM_FILE, DEM_LANDFORM_KEY, DEM_LANDFORM_TABLE, DEM_LANDFORM_TITLE};
use super::survey_scope;
use crate::app_state::user_error::FieldError;
use crate::app_state::{MainTab, StrataAppState};
use crate::download_jobs::{DownloadJobHandle, DownloadJobId, DownloadJobState, StopCode};
use crate::shutdown_hub::ShutdownHub;
use crate::topo_download::dem::{files_of as dem_list_files_of, DEM_KEY, RELIEF_KEY};

const STORED_EPSG: u32 = 5186;
const SCOPE_RADIUS_M: f64 = 10_000.0;
const RUNNING_MSG: &str = "DEM 표고·경사·지형위치(TPI)를 분석하여 지형분류도를 만들고 있습니다.";
const BUSY_MSG: &str = "DEM 지형분류도를 이미 만들고 있습니다. 완료를 기다리거나 취소하세요.";
const NO_DEM_MSG: &str = "지형분류에 사용할 DEM이 없습니다. 먼저 리본 「DEM」으로 받거나 우클릭 → 「국토지리원 DEM 불러오기(.img)…」로 DEM을 올리세요.";
const CANCELLED_MSG: &str = "DEM 지형분류도 생성을 취소했습니다.";

struct WantedLandform {
    dem_spec_path: Option<PathBuf>,
    survey_folder: Option<PathBuf>,
    scope_5186: Option<Scope>,
}

struct RunningLandform {
    id: DownloadJobId,
    job: DownloadJobHandle,
    result: Receiver<Result<(PathBuf, u64), LandformError>>,
}

enum LandformError {
    Cancelled,
    NoDem,
    Failed(String),
}

/// Active offline DEM landform job state stored on `StrataAppState`.
#[derive(Default)]
pub(crate) struct DemLandformJobs {
    wanted: Option<WantedLandform>,
    running: Option<RunningLandform>,
}

impl std::fmt::Debug for DemLandformJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DemLandformJobs").field("busy", &self.is_busy()).finish()
    }
}

impl Clone for DemLandformJobs {
    fn clone(&self) -> Self {
        Self { wanted: None, running: None }
    }
}

impl DemLandformJobs {
    pub(crate) fn is_busy(&self) -> bool {
        self.wanted.is_some() || self.running.is_some()
    }
}

fn is_raster_ext(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(e.to_ascii_lowercase().as_str(), "img" | "tif" | "tiff" | "asc")
    })
}

fn direct_rasters_in(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir).ok().into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && is_raster_ext(p)).collect();
    out.sort();
    out
}

fn newest_copernicus_dem(root: &Path) -> Option<PathBuf> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for base in [root.to_path_buf(), root.join("DEM").join("원본")] {
        for entry in std::fs::read_dir(&base).ok().into_iter().flatten().flatten() {
            let d = entry.path();
            if !d.is_dir() || !d.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ka-hgis-reference-")) {
                continue;
            }
            for cand in [d.join("dem.tif"), d.join("DEM.tif")] {
                if cand.is_file() {
                    let mtime = std::fs::metadata(&cand).and_then(|m| m.modified()).unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    if newest.as_ref().is_none_or(|(t, _)| mtime > *t) { newest = Some((mtime, cand)); }
                }
            }
        }
    }
    newest.map(|(_, p)| p)
}

/// Resolves candidate DEM raster files strictly on the background worker thread (zero UI-thread I/O).
fn resolve_dem_files(dem_spec_path: Option<&Path>, survey_folder: Option<&Path>) -> Vec<PathBuf> {
    if let Some(p) = dem_spec_path {
        if p.is_file() { return vec![p.to_path_buf()]; }
        if p.is_dir() {
            let listed = dem_list_files_of(p);
            if !listed.is_empty() { return listed; }
            let direct = direct_rasters_in(p);
            if !direct.is_empty() { return direct; }
        }
    }
    if let Some(folder) = survey_folder {
        let dem_dir = folder.join("DEM");
        let listed = dem_list_files_of(&dem_dir);
        if !listed.is_empty() { return listed; }
        let direct = direct_rasters_in(&dem_dir);
        if !direct.is_empty() { return direct; }
        if let Some(cop) = newest_copernicus_dem(folder) { return vec![cop]; }
    }
    Vec::new()
}

fn allocate_output(survey_folder: Option<&Path>) -> Result<(PathBuf, PathBuf), String> {
    if let Some(folder) = survey_folder {
        return new_storage(&folder.join(DEM_LANDFORM_FILE))
            .map_err(|_| "지형분류도 저장 폴더를 만들지 못했습니다.".to_owned());
    }
    let dir = std::env::temp_dir()
        .join("strata_dem_landform")
        .join(format!("ka-hgis-landform-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(|_| "임시 지형분류도 폴더를 만들지 못했습니다.".to_owned())?;
    ShutdownHub::global().register_scratch_dir(dir.clone());
    Ok((dir.clone(), dir.join(DEM_LANDFORM_FILE)))
}

fn run_worker(wanted: WantedLandform, cancelled: &dyn Fn() -> bool) -> Result<(PathBuf, u64), LandformError> {
    if cancelled() {
        return Err(LandformError::Cancelled);
    }
    let files = resolve_dem_files(wanted.dem_spec_path.as_deref(), wanted.survey_folder.as_deref());
    if files.is_empty() {
        return Err(LandformError::NoDem);
    }
    let (folder, gpkg) = allocate_output(wanted.survey_folder.as_deref()).map_err(LandformError::Failed)?;
    match build_dem_landform_gpkg(&files, wanted.scope_5186.as_ref(), &gpkg, DEM_LANDFORM_TABLE, cancelled) {
        Ok(rows) => {
            if cancelled() {
                let _ = std::fs::remove_dir_all(&folder);
                return Err(LandformError::Cancelled);
            }
            Ok((gpkg, rows))
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&folder);
            if cancelled() { Err(LandformError::Cancelled) } else { Err(LandformError::Failed(e.0)) }
        }
    }
}

impl StrataAppState {
    /// Queues offline DEM landform classification (`지형분류(DEM 분석)`) for the next frame tick.
    pub(crate) fn start_dem_landform(&mut self) {
        self.active_tab = MainTab::Map;
        if self.dem_landform.is_busy() {
            self.show_status_message(BUSY_MSG);
            return;
        }
        let dem_spec_path = self
            .ref_vectors
            .spec_of(DEM_KEY)
            .or_else(|| self.ref_vectors.spec_of(RELIEF_KEY))
            .map(|s| s.file.clone());
        let survey_folder = crate::survey_folder::survey_folder(self.survey_path.as_deref());
        if dem_spec_path.is_none() && survey_folder.is_none() {
            self.show_status_message(NO_DEM_MSG);
            return;
        }
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let scope_5186 = match survey_scope(self, SCOPE_RADIUS_M) {
            Ok(Some(sc)) => match sc.reprojected(work_epsg, STORED_EPSG) {
                Ok(reproj) => Some(reproj),
                Err(_) => return self.show_status_message(super::AREA_CRS_UNKNOWN),
            },
            Ok(None) => None,
            Err(why) => return self.show_status_message(why),
        };
        self.show_status_message(RUNNING_MSG);
        self.dem_landform.wanted = Some(WantedLandform { dem_spec_path, survey_folder, scope_5186 });
    }

    /// Cancels and drops any in-flight DEM landform job (on survey switch or app shutdown).
    pub(crate) fn drop_dem_landform_job(&mut self) {
        self.dem_landform.wanted = None;
        if let Some(running) = self.dem_landform.running.take() {
            self.download_jobs.request_cancel(running.id);
            running.job.report_cancelled();
        }
    }

    /// Spawns queued DEM landform jobs and mounts completed GPKG layers each frame.
    pub(crate) fn drive_dem_landform(&mut self, ctx: &eframe::egui::Context, now: f64) {
        if let Some(wanted) = self.dem_landform.wanted.take() {
            let state = DownloadJobState::Running { fraction: None, stage: Some(RUNNING_MSG.to_owned()) };
            let (id, job) = self.download_jobs.add_job(DEM_LANDFORM_TITLE, state, now);
            let (send, result) = channel();
            let (worker_job, wake) = (job.clone(), ctx.clone());
            let global_cancel = ShutdownHub::global().cancel_flag();
            struct WakeOnDrop(eframe::egui::Context);
            impl Drop for WakeOnDrop {
                fn drop(&mut self) {
                    self.0.request_repaint();
                }
            }
            let spawned = std::thread::Builder::new().name("dem-landform".to_owned()).spawn(move || {
                let _wake = WakeOnDrop(wake);
                let stop = || worker_job.is_cancelled() || global_cancel.load(Ordering::Acquire);
                let _ = send.send(run_worker(wanted, &stop));
            });
            if spawned.is_err() {
                job.report_stopped(StopCode::App1, "DEM 지형분류 작업 스레드를 시작하지 못했습니다.");
                self.show_status_message("DEM 지형분류 작업 스레드를 시작하지 못했습니다.");
                return;
            }
            self.dem_landform.running = Some(RunningLandform { id, job, result });
        }
        let Some(running) = self.dem_landform.running.as_ref() else {
            return;
        };
        let outcome = match running.result.try_recv() {
            Ok(res) => res,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                if let Some(ended) = self.dem_landform.running.take() {
                    ended.job.report_stopped(StopCode::App1, crate::download_jobs::APP1_STOP_REASON);
                    self.warn_field(FieldError::warn(
                        DEM_LANDFORM_TITLE,
                        "DEM 지형분류도 생성이 중단되었습니다.",
                        crate::download_jobs::APP1_STOP_REASON,
                        "잠시 뒤 다시 시도해 주세요.",
                    ));
                }
                return;
            }
        };
        let Some(RunningLandform { job, .. }) = self.dem_landform.running.take() else {
            return;
        };
        match outcome {
            Ok((gpkg, rows)) => {
                let work_epsg = CrsCode::from(self.work_crs).epsg_number();
                self.show_reference_vector_layer(DEM_LANDFORM_KEY, DEM_LANDFORM_TITLE, dem_landform_spec(gpkg, work_epsg));
                let msg = format!("{DEM_LANDFORM_TITLE}을 생성했습니다 ({rows}개 구역). 도면·PDF 범례에 자동 반영됩니다.");
                job.report_done(&msg);
                self.show_status_message(msg);
            }
            Err(LandformError::Cancelled) => {
                job.report_cancelled();
                self.show_status_message(CANCELLED_MSG);
            }
            Err(LandformError::NoDem) => {
                job.report_stopped(StopCode::None1, NO_DEM_MSG);
                self.show_status_message(NO_DEM_MSG);
            }
            Err(LandformError::Failed(reason)) => {
                job.report_stopped(StopCode::Data1, reason.clone());
                self.warn_field(FieldError::warn(
                    DEM_LANDFORM_TITLE,
                    "DEM 지형분류도를 만들지 못했습니다.",
                    &reason,
                    "유효한 좌표계(EPSG)가 포함된 DEM(.img/.tif)인지 확인한 뒤 다시 시도하세요.",
                ));
            }
        }
    }
}
