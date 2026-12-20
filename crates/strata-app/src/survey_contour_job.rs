//! Contour generation runs off the UI thread, scoped to the active survey path, work CRS,
//! and monotonic job id so switching surveys or closing/cancelling discards stale results
//! (`target/cpp-ref/src/app/MainWindowSurveyContour.cpp:135-145`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::survey_contour_make::{apply_contour, build_contour, request_from, ContourMade};
use crate::app_state::StrataAppState;

struct Slot {
    active_id: u64,
    running: bool,
    survey_path: Option<PathBuf>,
    work_epsg: u32,
    path: String,
    cancel: Arc<AtomicBool>,
    done: Option<Result<ContourMade, String>>,
}

fn empty_slot() -> Slot {
    Slot {
        active_id: 0,
        running: false,
        survey_path: None,
        work_epsg: 0,
        path: String::new(),
        cancel: Arc::new(AtomicBool::new(false)),
        done: None,
    }
}

#[cfg(not(test))]
fn job_slot() -> Arc<Mutex<Slot>> {
    static JOB: std::sync::LazyLock<Arc<Mutex<Slot>>> =
        std::sync::LazyLock::new(|| Arc::new(Mutex::new(empty_slot())));
    Arc::clone(&JOB)
}

#[cfg(test)]
fn job_slot() -> Arc<Mutex<Slot>> {
    thread_local! {
        static JOB: Arc<Mutex<Slot>> = Arc::new(Mutex::new(empty_slot()));
    }
    JOB.with(Arc::clone)
}

fn norm_survey(path: Option<&Path>) -> Option<PathBuf> {
    path.map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()))
}

fn reset_slot(slot: &mut Slot) {
    slot.cancel.store(true, Ordering::Release);
    slot.active_id = slot.active_id.wrapping_add(1).max(1);
    slot.running = false;
    slot.done = None;
}

#[cfg(test)]
pub(crate) fn running() -> bool {
    let slot = job_slot();
    let guard = slot.lock().unwrap_or_else(|poison| poison.into_inner());
    guard.running
}

pub(crate) fn running_for(app: &StrataAppState, path: &str) -> bool {
    let cur_survey = norm_survey(app.survey_path.as_deref());
    let cur_work = app.work_crs.epsg_code();
    let slot = job_slot();
    let job = slot.lock().unwrap_or_else(|poison| poison.into_inner());
    job.running && job.path == path && job.survey_path == cur_survey && job.work_epsg == cur_work
}

pub(crate) fn cancel() {
    let slot = job_slot();
    let mut job = slot.lock().unwrap_or_else(|poison| poison.into_inner());
    reset_slot(&mut job);
}

pub(crate) fn start(app: &StrataAppState) -> Result<(), String> {
    let req = request_from(app)?;
    let survey = norm_survey(req.survey.as_deref());
    let slot = job_slot();
    let (id, cancel_flag) = {
        let mut job = slot.lock().unwrap_or_else(|poison| poison.into_inner());
        if job.running && job.path == req.path && job.survey_path == survey && job.work_epsg == req.work {
            return Ok(());
        }
        reset_slot(&mut job);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        job.running = true;
        job.survey_path = survey;
        job.work_epsg = req.work;
        job.path = req.path.clone();
        job.cancel = Arc::clone(&cancel_flag);
        job.done = None;
        (job.active_id, cancel_flag)
    };
    std::thread::spawn(move || {
        let result = build_contour(req, id, &cancel_flag);
        if cancel_flag.load(Ordering::Acquire) {
            return;
        }
        let mut job = slot.lock().unwrap_or_else(|poison| poison.into_inner());
        if job.active_id == id && !cancel_flag.load(Ordering::Acquire) {
            job.done = Some(result);
            job.running = false;
        }
    });
    Ok(())
}

/// Applies a finished build if it belongs to the active survey, CRS, and path; cancels stale jobs.
pub(crate) fn poll(app: &mut StrataAppState) {
    let cur_survey = norm_survey(app.survey_path.as_deref());
    let cur_work = app.work_crs.epsg_code();
    let cur_path = app.modals.contour_file_path.trim();
    let slot = job_slot();
    let finished = {
        let mut job = slot.lock().unwrap_or_else(|poison| poison.into_inner());
        if (job.running || job.done.is_some()) && (job.survey_path != cur_survey || job.work_epsg != cur_work) {
            reset_slot(&mut job);
            None
        } else if job.path != cur_path {
            None
        } else {
            job.done.take()
        }
    };
    match finished {
        Some(Ok(made)) => {
            apply_contour(app, &made);
            app.modals.active = None;
            app.modals.contour_build_note = None;
        }
        Some(Err(text)) => app.modals.contour_build_note = Some(text),
        None => {}
    }
}
