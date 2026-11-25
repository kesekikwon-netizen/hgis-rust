//! The work of the 「유산」 button on data received earlier (`HeritageRecentDownloads.cpp`,
//! `HeritageImport.cpp`): the archives of the chosen city that can be used again are unpacked into the app's
//! own data folder, and every kind is loaded off the UI thread, one after the other; each kind goes on the
//! map as soon as it is ready (`MainWindow.cpp:3135-3140`: the six are not waited for).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender, TryRecvError};

use chrono::NaiveDateTime;
use strata_engine::Scope;
use strata_refmap::heritage::{HeritageDataset, DATASETS};
use strata_refmap::heritage_load::{load_dataset, LoadFailure};
use strata_refmap::heritage_recent::{find, latest, region_folder};
use strata_topo::archive::{prepare, Limits};
use strata_types::crs::CrsCode;

use super::{Step, HERITAGE_JOB_TITLE};
use crate::app_state::StrataAppState;
use crate::download_jobs::{DownloadJobHandle, DownloadJobState, StopCode};

/// This app's own words, for the case where the intranet run cannot be started here.
///
/// It used to say "인트라넷에서 새로 받기는 준비 중입니다", which was true when no run existed.
/// The run exists now (`heritage_run_start.rs`), so the words say what actually blocks: the
/// account, a survey, or the city. The C++ goes straight to the intranet in this case.
const NOTHING_RECEIVED: &str = "이 시·군은 최근 30일 안에 받아 둔 주변유적 자료가 없습니다.";

/// What the dialog asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) sido: String,
    pub(crate) city: String,
    /// 「최근 받은 자료 다시 쓰기」.
    pub(crate) reuse: bool,
}

/// The kinds of a run with their archives.
type Plan = Vec<(&'static HeritageDataset, Vec<PathBuf>)>;

/// Where the worker reads and writes.
struct Places {
    /// The unpacked archives (`MainWindow.cpp:3201-3204`: `<app data>/주변유적/SHP`).
    library: PathBuf,
    /// The copies of this run.
    work: PathBuf,
}

impl StrataAppState {
    /// The folder the received archives are kept under: the app's own data folder, not the survey's (the
    /// C++ keeps them out of folders that are synchronised, `MainWindow.cpp:3168-3170`).
    pub(crate) fn heritage_archive_root(&self) -> PathBuf {
        self.heritage.archive_root.clone().unwrap_or_else(|| self.accounts.config_dir.clone())
    }

    /// When the newest data of a city that can be used again was received; cached per city so
    /// multi-city dialogs do not perform disk I/O every frame.
    pub(crate) fn heritage_reuse_when(&mut self, sido: &str, city: &str) -> Option<NaiveDateTime> {
        let asked = (sido.to_owned(), city.to_owned());
        if let Some(when) = self.heritage.asked.get(&asked) {
            return *when;
        }
        let when = region_folder(&self.heritage_archive_root(), sido, city)
            .and_then(|folder| latest(&folder, chrono::Local::now().naive_local()));
        self.heritage.asked.insert(asked, when);
        when
    }

    /// Starts a run for a city: the kinds that can be used again are loaded in a thread.
    pub(crate) fn begin_heritage_run(&mut self, wanted: &Wanted, now: f64) {
        let refuse = |app: &mut Self, code: StopCode, reason: String| drop(app.download_jobs.add_job(HERITAGE_JOB_TITLE, DownloadJobState::Stopped { code, reason }, now));
        let scope = match self.heritage_scope() {
            Ok(scope) => scope,
            Err((code, reason)) => return refuse(self, code, reason),
        };
        let root = self.heritage_archive_root();
        let at = chrono::Local::now().naive_local();
        let folder = region_folder(&root, &wanted.sido, &wanted.city);
        let plan: Plan = DATASETS.iter().map(|dataset| (dataset, folder.as_ref().filter(|_| wanted.reuse).map(|folder| find(folder, dataset, at)).unwrap_or_default())).collect();
        if plan.iter().all(|(_, archives)| archives.is_empty()) {
            return refuse(self, StopCode::None1, NOTHING_RECEIVED.to_owned());
        }
        self.drop_heritage_run();
        self.remove_heritage_rows();
        let first = DownloadJobState::Running { fraction: Some(0.0), stage: Some("받아 둔 자료 여는 중".to_owned()) };
        let (_, job) = self.download_jobs.add_job(HERITAGE_JOB_TITLE, first, now);
        self.spawn_heritage_reuse_with_scope(plan, String::new(), String::new(), scope, job);
    }

    /// Spawns the background reuse worker using the shared plan job (never clears existing rows).
    pub(crate) fn spawn_heritage_reuse(
        &mut self,
        plan: Plan,
        region_label: String,
        prefix: String,
        job: DownloadJobHandle,
    ) {
        let scope = match self.heritage_scope() {
            Ok(scope) => scope,
            Err((code, reason)) => {
                job.report_stopped(code, reason.clone());
                self.show_status_message(reason);
                self.heritage.plan = None;
                return;
            }
        };
        self.spawn_heritage_reuse_with_scope(plan, region_label, prefix, scope, job);
    }

    fn spawn_heritage_reuse_with_scope(
        &mut self,
        plan: Plan,
        region_label: String,
        prefix: String,
        scope: Scope,
        job: DownloadJobHandle,
    ) {
        let root = self.heritage_archive_root();
        let library = root.join("주변유적").join("SHP");
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis());
        let copies = library.join("UTF8");
        // Only sweep old runs when starting the first city (when no prior city rows exist yet).
        if self.heritage.plan.as_ref().is_none_or(|p| p.active_index == 0) {
            for old in std::fs::read_dir(&copies).into_iter().flatten().flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("strata-")) {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
        let places = Places { library, work: copies.join(format!("strata-{stamp}-{}", uuid::Uuid::new_v4())) };
        let (send, steps) = channel();
        let (worker_job, work_epsg) = (job.clone(), CrsCode::from(self.work_crs).epsg_number());
        std::thread::spawn(move || load_plan(&plan, &places, &scope, work_epsg, &region_label, &prefix, &worker_job, &send));
        self.heritage.running = Some((steps, job));
    }

    /// Reads what the reuse worker thread sent, until it has nothing left.
    pub(crate) fn drive_heritage_steps(&mut self, ctx: &eframe::egui::Context) {
        if self.heritage.plan.as_ref().is_some_and(|p| {
            self.survey_path.as_ref() != Some(&p.survey)
                || self.work_crs.epsg_code() != p.work_epsg
        }) {
            self.heritage.plan = None;
            if let Some((_, job)) = self.heritage.running.take() {
                self.download_jobs.request_cancel(job.id());
                job.report_cancelled();
            }
            return;
        }
        loop {
            let Some((steps, job)) = self.heritage.running.take() else {
                return;
            };
            if job.is_cancelled() {
                job.report_cancelled();
                self.heritage.plan = None;
                return;
            }
            match steps.try_recv() {
                Ok(step) => {
                    // `take_heritage_step` may spawn a follow-up city's reuse worker into
                    // `self.heritage.running`; only restore `steps` when the current worker continues.
                    if !self.take_heritage_step(&job, step) {
                        self.heritage.running = Some((steps, job));
                    }
                }
                Err(TryRecvError::Empty) => {
                    self.heritage.running = Some((steps, job));
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.heritage.plan = None;
                    return;
                }
            }
        }
    }
}

/// The worker: every kind with archives, in the order of the kinds; a kind that fails ends the run.
#[allow(clippy::too_many_arguments)]
fn load_plan(
    plan: &Plan,
    places: &Places,
    scope: &Scope,
    work_epsg: u32,
    region_label: &str,
    prefix: &str,
    job: &DownloadJobHandle,
    send: &Sender<Step>,
) {
    let cancelled = || job.is_cancelled();
    // The intranet names the files of its archives in CP949 (`HeritageImport.cpp:173-185`).
    let limits = Limits { korean_names: true, ..Limits::default() };
    let unpack = |archive: &Path| {
        let prepared = prepare(archive, &places.library, &limits, &cancelled);
        if prepared.error.is_empty() && !prepared.canceled {
            Ok(prepared.files)
        } else {
            Err(LoadFailure { reason: prepared.error, download_again: prepared.invalid_archive })
        }
    };
    let with_archives: Vec<_> = plan.iter().filter(|(_, archives)| !archives.is_empty()).collect();
    for (done, (dataset, archives)) in with_archives.iter().enumerate() {
        if cancelled() {
            return;
        }
        #[allow(clippy::cast_precision_loss)] // six kinds
        let fraction = done as f32 / with_archives.len() as f32;
        job.report_running(Some(fraction), Some(format!("{prefix}{} 올리는 중 ({}/{})", dataset.name, done + 1, with_archives.len())));
        let outcome = load_dataset(dataset, archives, &unpack, Some((scope, work_epsg)), region_label, &places.work.join(dataset.key));
        let failed = outcome.is_err();
        if cancelled() || send.send(Step::Kind(dataset, outcome)).is_err() || failed {
            return;
        }
    }
    let missing = plan.iter().filter(|(_, archives)| archives.is_empty()).map(|(dataset, _)| dataset.name).collect();
    let _ = send.send(Step::End { missing });
}
