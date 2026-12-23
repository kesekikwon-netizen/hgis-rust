//! The running side of a reference-map button (`MainWindowOverlay.cpp:221-236, 405-472, 529-680`).

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use strata_engine::Scope;
use strata_refmap::transfer::{Request, Stopped, TransferFailure};
use strata_types::crs::CrsCode;

use super::{kept_map, survey_scope, Prepare, RefMapKind, BUSY, NO_VWORLD_KEY, SOIL};
use crate::app_state::user_error::FieldError;
use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_account::PendingPortalRetry;
use crate::dialogs_modal::ActiveModalDialog;
use crate::download_jobs::{DownloadJobHandle, DownloadJobId, DownloadJobState, StopCode};
use crate::ref_vector::data::LoadSpec;

#[path = "ref_map_run_soil.rs"]
pub(crate) mod soil;
#[path = "ref_map_run_worker.rs"]
mod worker;

use soil::{kept_soil_map, DoneOutcome, LocalSoilImportDone};
use worker::{finish_running_outcome, run_wanted_work};

/// Sends one request to a map service; the second argument says whether the request is to be given up.
pub(super) type FetchFn = dyn Fn(&Request, &dyn Fn() -> bool) -> Result<Vec<u8>, TransferFailure> + Send + Sync;
type Fetch = Arc<FetchFn>;
/// Runs work off the UI thread.
type Runner = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

/// A press that passed its checks and waits for the next frame.
pub(super) struct Wanted {
    pub(super) kind: &'static RefMapKind,
    pub(super) scope: Scope,
    pub(super) survey_folder: PathBuf,
    pub(super) requested: PathBuf,
    /// Snapshot of `soil_library_dir` at press time (SOIL only).
    pub(super) soil_library_dir: Option<PathBuf>,
    pub(super) is_online: bool,
    /// The user's VWorld key for a kind that asks for it, else empty. It lives in this press only and
    /// goes nowhere but into the request addresses.
    pub(super) key: String,
}

struct Running {
    kind: &'static RefMapKind,
    id: DownloadJobId,
    job: DownloadJobHandle,
    result: Receiver<Result<DoneOutcome, Stopped>>,
}

/// The reference-map fetches of the app: at most one runs.
pub(crate) struct RefMapJobs {
    wanted: Option<Wanted>,
    /// A press that cannot start, for the gauge: its job title, code and words.
    refused: Option<(&'static str, StopCode, &'static str)>,
    running: Option<Running>,
    /// User-configured shared local NAAS 분포지형 SHP/GPKG archive folder (`strata-rust.ini`).
    pub(crate) soil_library_dir: Option<PathBuf>,
    /// Background single-file manual soil import (`토양도 파일 불러오기(SHP·GPKG)`).
    pub(crate) local_soil_import: Option<Receiver<LocalSoilImportDone>>,
    fetch: Fetch,
    runner: Runner,
    online: fn() -> bool,
    /// Reads the user's stored VWorld key (`VworldSettings::loadApiKey`).
    vworld_key: fn() -> String,
}

impl Default for RefMapJobs {
    fn default() -> Self {
        let fetch: Fetch = Arc::new(|request, give_up| {
            strata_net::reference_http::reference_get_from(&request.url, request.user_agent, request.referer, request.idle_secs, request.total_secs, give_up).map_err(|failure| match failure {
                strata_net::reference_http::ReferenceFailure::Timeout => TransferFailure::Timeout,
                strata_net::reference_http::ReferenceFailure::ServiceUnavailable => TransferFailure::ServiceUnavailable,
                strata_net::reference_http::ReferenceFailure::Network => TransferFailure::Network,
                strata_net::reference_http::ReferenceFailure::GivenUp => TransferFailure::Cancelled,
            })
        });
        Self { wanted: None, refused: None, running: None, soil_library_dir: None, local_soil_import: None, fetch, runner: Arc::new(|work| drop(std::thread::spawn(work))), online: strata_net::network::is_allowed, vworld_key: strata_secrets::vworld::VworldSettings::load_api_key }
    }
}

impl std::fmt::Debug for RefMapJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefMapJobs").field("running", &self.running.as_ref().map(|r| r.kind.job_title)).finish()
    }
}

/// A copy of the app state carries no fetch.
impl Clone for RefMapJobs {
    fn clone(&self) -> Self {
        Self { wanted: None, refused: None, running: None, soil_library_dir: self.soil_library_dir.clone(), local_soil_import: None, fetch: Arc::clone(&self.fetch), runner: Arc::clone(&self.runner), online: self.online, vworld_key: self.vworld_key }
    }
}

/// Why a question to VWorld was not asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotAsked {
    NoKey,
    Offline,
}

impl RefMapJobs {
    /// Asks VWorld one question with the user's stored key, off the UI thread. `question` builds the request
    /// from the key, which goes nowhere else; the answer comes through the receiver.
    pub(crate) fn ask_vworld(&self, question: impl FnOnce(&str) -> Request + Send + 'static) -> Result<Receiver<Result<Vec<u8>, TransferFailure>>, NotAsked> {
        let key = (self.vworld_key)().trim().to_owned();
        if key.is_empty() {
            return Err(NotAsked::NoKey);
        }
        if !(self.online)() {
            return Err(NotAsked::Offline);
        }
        let (send, answer) = channel();
        let fetch = Arc::clone(&self.fetch);
        (self.runner)(Box::new(move || drop(send.send(fetch(&question(&key), &|| false)))));
        Ok(answer)
    }

    /// Whether a press is still being worked on (the scripted screenshots wait for its end).
    pub(crate) fn is_busy(&self) -> bool {
        self.wanted.is_some() || self.refused.is_some() || self.running.is_some()
    }
}

impl StrataAppState {
    pub(crate) fn load_spec(&self, kind: &RefMapKind, file: PathBuf) -> LoadSpec {
        LoadSpec { file, table: kind.table.to_owned(), work_epsg: CrsCode::from(self.work_crs).epsg_number(), look: kind.look.clone(), label: kind.label }
    }

    /// Whether the map has its legend row and that row is checked: its ribbon button then looks pressed.
    pub(crate) fn reference_map_shown(&self, kind: &RefMapKind) -> bool {
        self.left_layers.entries.iter().any(|e| e.layer_key == kind.key && self.home_map.real_survey.is_layer_visible(&e.label_ko))
    }

    /// Ribbon button of a reference map: toggles an existing row (`MainWindowOverlay.cpp:221-236`) or fetches.
    pub(crate) fn press_reference_map(&mut self, kind: &'static RefMapKind) {
        self.active_tab = MainTab::Map;
        if let Some(name) = self.left_layers.entries.iter().find(|e| e.layer_key == kind.key).map(|e| e.label_ko.clone()) {
            let shown = self.home_map.real_survey.is_layer_visible(&name);
            self.home_map.real_survey.layer_visible.insert(name, !shown);
            self.show_status_message(format!("{}{}", kind.title, if shown { "를 껐습니다." } else { "를 다시 켰습니다." }));
            return;
        }
        self.start_reference_map_fetch(kind);
    }

    /// Right-click 「분포지형 내려받기 — 현재 화면 범위」 (`MainWindowOverlay.cpp:442`): forces a fresh
    /// resolve bypassing existing-layer toggle and Tier 0 cache while preserving the current layer on failure.
    pub(crate) fn force_refresh_reference_map(&mut self, kind: &'static RefMapKind) {
        self.active_tab = MainTab::Map;
        self.start_reference_map_fetch_with_mode(kind, true);
    }

    pub(crate) fn start_reference_map_fetch(&mut self, kind: &'static RefMapKind) {
        self.start_reference_map_fetch_with_mode(kind, false);
    }

    fn start_reference_map_fetch_with_mode(&mut self, kind: &'static RefMapKind, force_refresh: bool) {
        if self.ref_maps.is_busy() {
            self.show_status_message(BUSY);
            return;
        }
        // MainWindowDownloads.cpp:93-103, MainWindowOverlay.cpp:509.
        let Some(folder) = crate::survey_folder::survey_folder(self.survey_path.as_deref()) else {
            self.show_status_message(kind.needs_survey);
            return;
        };
        let scope = match survey_scope(self, kind.radius_m) {
            Ok(Some(scope)) => scope,
            Ok(None) => return self.show_status_message(kind.needs_area),
            Err(reason) => return self.show_status_message(reason),
        };
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let stored = scope.reprojected(work_epsg, kind.stored_epsg).and_then(|s| Ok((s.polygons()?, s)));
        let Ok((shape, scope)) = stored else {
            return self.show_status_message(super::AREA_CRS_UNKNOWN);
        };
        let is_soil = kind.key == SOIL.key;
        if !force_refresh {
            let kept = if is_soil {
                kept_soil_map(&folder, kind, &shape, self.ref_maps.soil_library_dir.as_deref())
            } else {
                kept_map(&folder, kind, &shape)
            };
            if let Some(file) = kept {
                self.show_reference_vector_layer(kind.key, kind.title, self.load_spec(kind, file));
                self.show_status_message(kind.kept);
                return;
            }
        }
        // A kind that asks for the user's key is not started without one (`MainWindowOverlay.cpp:563-567`).
        let key = match kind.prepare {
            Prepare::Open(_) => String::new(),
            Prepare::VworldKey(_) => (self.ref_maps.vworld_key)(),
        };
        if matches!(kind.prepare, Prepare::VworldKey(_)) && key.trim().is_empty() {
            self.accounts.pending_portal_retry = Some(PendingPortalRetry::RefMapKey(kind.key));
            self.modals.active = Some(ActiveModalDialog::AccountSettings);
            self.show_status_message(NO_VWORLD_KEY);
            self.ref_maps.refused = Some((kind.job_title, StopCode::Key1, NO_VWORLD_KEY));
            return;
        }
        let is_online = (self.ref_maps.online)();
        // Never touch soil_library_dir on UI thread (UNC/disconnected drive); check only `is_some()` + local survey folder.
        let soil_has_local = is_soil
            && (self.ref_maps.soil_library_dir.is_some() || strata_refmap::soil_local::has_legacy_cpp_gpkg(&folder));
        if !is_online && !soil_has_local {
            self.show_status_message(kind.offline);
            self.ref_maps.refused = Some((kind.job_title, StopCode::Site1, kind.offline));
            return;
        }
        self.show_status_message(kind.fetching);
        let requested = folder.join(kind.file_name);
        let soil_library_dir = is_soil.then(|| self.ref_maps.soil_library_dir.clone()).flatten();
        self.ref_maps.wanted = Some(Wanted { kind, scope, survey_folder: folder, requested, soil_library_dir, is_online, key });
    }

    /// Drops in-flight fetches on survey switch (`MainWindowOverlay.cpp:614`, `:633`, `:656`).
    pub(crate) fn drop_reference_map_fetches(&mut self) {
        (self.ref_maps.wanted, self.ref_maps.refused) = (None, None);
        if matches!(self.accounts.pending_portal_retry, Some(PendingPortalRetry::RefMapKey(_))) {
            self.accounts.pending_portal_retry = None;
        }
        if let Some(running) = self.ref_maps.running.take() {
            self.download_jobs.request_cancel(running.id);
            running.job.report_cancelled();
        }
    }

    /// Every frame: starts a wanted fetch, and takes the result of a running one.
    pub(crate) fn drive_reference_maps(&mut self, ctx: &eframe::egui::Context, now: f64) {
        if let Some(rx) = self.ref_maps.local_soil_import.as_ref() {
            match rx.try_recv() {
                Ok(done) => {
                    self.ref_maps.local_soil_import = None;
                    let _ = self.apply_local_soil_import(done);
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(80)),
                Err(TryRecvError::Disconnected) => self.ref_maps.local_soil_import = None,
            }
        }
        if let Some((title, code, reason)) = self.ref_maps.refused.take() {
            drop(self.download_jobs.add_job(title, DownloadJobState::Stopped { code, reason: reason.to_owned() }, now));
        }
        if let Some(wanted) = self.ref_maps.wanted.take() {
            let kind = wanted.kind;
            let first = DownloadJobState::Running { fraction: None, stage: Some(kind.fetching.to_owned()) };
            let (id, job) = self.download_jobs.add_job(kind.job_title, first, now);
            let (send, result) = channel();
            let (fetch, worker_job, wake) = (Arc::clone(&self.ref_maps.fetch), job.clone(), ctx.clone());
            (self.ref_maps.runner)(Box::new(move || {
                let stop = || worker_job.is_cancelled();
                let _ = send.send(run_wanted_work(wanted, fetch.as_ref(), &stop));
                wake.request_repaint();
            }));
            self.ref_maps.running = Some(Running { kind, id, job, result });
        }
        let Some(running) = self.ref_maps.running.as_ref() else {
            return;
        };
        let outcome = match running.result.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return,
            // The worker ended without an answer: the gauge turns the job into APP-1 by itself.
            Err(TryRecvError::Disconnected) => {
                if let Some(ended) = self.ref_maps.running.take() {
                    self.warn_field(FieldError::warn(ended.kind.job_title, &format!("{} 받기가 중단되었습니다.", ended.kind.job_title), crate::download_jobs::APP1_STOP_REASON, "잠시 뒤 다시 시도해 주세요."));
                }
                return;
            }
        };
        if let Some(Running { kind, job, .. }) = self.ref_maps.running.take() {
            finish_running_outcome(self, kind, job, outcome);
        }
    }
}

#[cfg(test)]
impl RefMapJobs {
    /// Answers come from `fetch`, the network counts as on or off, and work runs inside the call that asks.
    pub(crate) fn for_test(fetch: Fetch, online: fn() -> bool) -> Self {
        // No stored key is read in a test.
        Self { wanted: None, refused: None, running: None, soil_library_dir: None, local_soil_import: None, fetch, runner: Arc::new(|work| work()), online, vworld_key: String::new }
    }

    /// The key a kind that asks for one gets.
    pub(crate) fn set_key(&mut self, key: fn() -> String) {
        self.vworld_key = key;
    }

    /// Work is handed to `runner` instead of a thread.
    pub(crate) fn set_runner(&mut self, runner: Runner) {
        self.runner = runner;
    }
}
