//! Worker execution and completion helpers for `ref_map_run.rs` (kept separate to stay <= 300 lines).

use strata_refmap::transfer::{Request, Stopped, Why};

use super::soil::{run_soil_worker, write_outcome_scope_note, DoneOutcome, ScopeNote, SOIL_UNAVAILABLE_HOW};
use super::{FetchFn, Prepare, RefMapKind, Wanted, SOIL};
use crate::app_state::user_error::FieldError;
use crate::app_state::StrataAppState;
use crate::dialogs_account::PendingPortalRetry;
use crate::dialogs_modal::ActiveModalDialog;
use crate::download_jobs::{DownloadJobHandle, StopCode};

/// The gauge code of each kind of stop (docs/RUST_PLAN.md 2.8: one fixed code for each reason).
pub(super) fn stop_code(why: Why) -> StopCode {
    match why {
        Why::Storage => StopCode::Dir2,
        Why::TooWide => StopCode::Area2,
        Why::NoData => StopCode::None1,
        Why::Service => StopCode::Site1,
        Why::NoKey => StopCode::Key1,
        Why::KeyRefused => StopCode::Key2,
        Why::Data => StopCode::Data1,
    }
}

pub(super) fn run_wanted_work(
    wanted: Wanted,
    fetch: &FetchFn,
    stop: &dyn Fn() -> bool,
) -> Result<DoneOutcome, Stopped> {
    let Wanted { kind, scope, survey_folder, requested, soil_library_dir, is_online, key } = wanted;
    let download = |request: &Request| fetch(request, stop);
    let outcome = if kind.key == SOIL.key {
        run_soil_worker(&scope, &requested, &survey_folder, soil_library_dir.as_deref(), is_online, &download, stop)
    } else {
        let prepared = match kind.prepare {
            Prepare::Open(run) => run(&scope, &requested, &download, stop),
            Prepare::VworldKey(run) => run(&scope, &requested, &key, &download, stop),
        };
        prepared.map(|prepared| {
            let complete = prepared.warnings.is_empty();
            DoneOutcome { prepared, done_status: None, note: ScopeNote::Standard { complete }, reused_existing: false }
        })
    };
    outcome.and_then(|done| {
        if done.reused_existing {
            return Ok(done);
        }
        let noted = scope
            .polygons()
            .ok()
            .and_then(|shape| write_outcome_scope_note(&done.prepared.folder, kind.radius_m, &shape, &done.note).ok());
        if noted.is_none() {
            let _ = std::fs::remove_dir_all(&done.prepared.folder);
        }
        noted
            .map(|()| done)
            .ok_or_else(|| Stopped::Failed(Why::Storage, strata_refmap::transfer::NOT_SAVED.to_owned()))
    })
}

pub(super) fn finish_running_outcome(
    app: &mut StrataAppState,
    kind: &'static RefMapKind,
    job: DownloadJobHandle,
    outcome: Result<DoneOutcome, Stopped>,
) {
    if app.snap.is_some() {
        eprintln!(
            "[SNAP] {} {:?}",
            kind.job_title,
            outcome.as_ref().map(|d| (d.prepared.rows, &d.prepared.warnings, d.prepared.gpkg.display().to_string()))
        );
    }
    match outcome {
        Ok(done) => {
            app.show_reference_vector_layer(kind.key, kind.title, app.load_spec(kind, done.prepared.gpkg));
            let status = done.done_status.unwrap_or_else(|| {
                if done.prepared.warnings.is_empty() { kind.added.to_owned() } else { done.prepared.warnings.join(" ") }
            });
            job.report_done(&status);
            app.show_status_message(status);
        }
        Err(Stopped::Cancelled(_)) => {
            job.report_cancelled();
            app.show_status_message(kind.cancelled);
        }
        Err(Stopped::Failed(why, reason)) => {
            let auth = matches!(why, Why::NoKey | Why::KeyRefused);
            if auth {
                app.accounts.pending_portal_retry = Some(PendingPortalRetry::RefMapKey(kind.key));
                app.modals.active = Some(ActiveModalDialog::AccountSettings);
            }
            let how = if auth {
                "더보기 → API 키·계정 설정에서 VWorld 키를 확인한 뒤 다시 시도하세요."
            } else if reason == strata_refmap::soil_prepare::SOIL_UNAVAILABLE {
                SOIL_UNAVAILABLE_HOW
            } else {
                "인터넷 연결과 조사 범위를 확인한 뒤 다시 시도하세요."
            };
            app.warn_field(FieldError::warn(kind.job_title, &format!("{}를 받지 못했습니다.", kind.job_title), &reason, how));
            job.report_stopped(stop_code(why), reason);
        }
    }
}
