//! Multi-city boundary heritage fetch plan and incomplete-reuse recovery
//! (`target/cpp-ref/src/app/KaHeritageBrowserPlan.cpp:13-96`).

use strata_net::heritage_region::{display_region, normalized_follow_ups, HeritageRegion};
use strata_refmap::heritage::DATASETS;
use strata_refmap::heritage_recent::{find, region_folder};

use super::{DONE, HERITAGE_JOB_TITLE};
use crate::app_state::StrataAppState;
use crate::download_jobs::{DownloadJobHandle, DownloadJobState, StopCode};

#[cfg(test)]
#[path = "heritage_plan_tests.rs"]
mod tests;

const NOTHING_RECEIVED: &str = "이 시·군은 최근 30일 안에 받아 둔 주변유적 자료가 없습니다.";

/// Ordered multi-city fetch plan sharing one bottom gauge job (`KaHeritageBrowserPlan.cpp:13-64`).
#[derive(Debug, Clone)]
pub(crate) struct HeritagePlan {
    pub(crate) targets: Vec<HeritageRegion>,
    pub(crate) active_index: usize,
    pub(crate) reuse_recent: bool,
    pub(crate) job: DownloadJobHandle,
    /// When more than one city is fetched, layer titles get ` · <시군>` (`KaHeritageBrowserPlan.cpp:20-22`).
    pub(crate) multi: bool,
    /// Captured survey path and work CRS (EPSG:5187/5186) so changes cancel the plan cleanly.
    pub(crate) survey: std::path::PathBuf,
    pub(crate) work_epsg: u32,
}

impl HeritagePlan {
    pub(crate) fn active_target(&self) -> Option<&HeritageRegion> {
        self.targets.get(self.active_index)
    }

    pub(crate) fn region_label(&self) -> String {
        if self.multi {
            self.active_target().map(|r| r.city.clone()).unwrap_or_default()
        } else {
            String::new()
        }
    }

    pub(crate) fn prefix(&self) -> String {
        if !self.multi {
            return String::new();
        }
        let city = self.active_target().map_or("", |r| r.city.as_str());
        format!("{city} ({}/{}) · ", self.active_index + 1, self.targets.len())
    }

    pub(crate) fn has_more(&self) -> bool {
        self.active_index + 1 < self.targets.len()
    }

    pub(crate) fn advance(&mut self) -> bool {
        self.active_index += 1;
        self.active_index < self.targets.len()
    }
}

/// Builds a deduplicated list `[primary, ...follow_ups]` (`HeritageFetchPlan.cpp:20-32`).
pub(crate) fn build_plan_targets(targets: Vec<HeritageRegion>) -> Vec<HeritageRegion> {
    let Some((first, rest)) = targets.split_first() else {
        return Vec::new();
    };
    let mut out = vec![first.clone()];
    out.extend(normalized_follow_ups(first, rest));
    out
}

impl StrataAppState {
    /// Starts a single- or multi-city heritage plan (reuse and/or intranet fetch).
    /// Clears previous heritage layers ONCE at plan start, never between follow-up cities.
    pub(crate) fn begin_heritage_plan(
        &mut self,
        targets: Vec<HeritageRegion>,
        reuse_recent: bool,
    ) {
        if self.heritage.is_busy() {
            return;
        }
        let targets = build_plan_targets(targets);
        let Some(first) = targets.first().cloned() else {
            return;
        };
        if !reuse_recent {
            let (ready, why) =
                crate::dlg_heritage_browser::dlg_heritage_browser_footer::fetch_state(self);
            if !ready {
                if let Some(why) = why {
                    self.status_bar_hint = why.to_owned();
                }
                return;
            }
        }
        if let Err((code, reason)) = self.heritage_scope() {
            self.show_status_message(reason.clone());
            self.heritage.refused = Some((code, reason));
            return;
        }
        let now = self.download_jobs.current_time();
        if reuse_recent && !self.accounts.heritage_configured {
            let any_cached = targets.iter().any(|r| self.heritage_reuse_when(&r.sido, &r.city).is_some());
            if !any_cached {
                drop(self.download_jobs.add_job(
                    HERITAGE_JOB_TITLE,
                    DownloadJobState::Stopped {
                        code: StopCode::None1,
                        reason: NOTHING_RECEIVED.to_owned(),
                    },
                    now,
                ));
                return;
            }
        }
        let multi = targets.len() > 1;
        let first_stage = if reuse_recent {
            format!("{} — 받아 둔 자료 여는 중", display_region(&first))
        } else {
            format!("{} — 인트라넷에서 자료를 받습니다.", display_region(&first))
        };
        let (_, job) = self.download_jobs.add_job(
            HERITAGE_JOB_TITLE,
            DownloadJobState::Running {
                fraction: None,
                stage: Some(first_stage.clone()),
            },
            now,
        );
        self.remove_heritage_rows();
        self.modals.active = None;
        self.heritage.plan = Some(HeritagePlan {
            targets,
            active_index: 0,
            reuse_recent,
            job,
            multi,
            survey: self.survey_path.clone().unwrap_or_default(),
            work_epsg: self.work_crs.epsg_code(),
        });
        self.start_current_heritage_target();
    }

    /// Launches reuse and/or intranet fetch for `plan.active_target()`.
    pub(crate) fn start_current_heritage_target(&mut self) {
        let Some(plan) = self.heritage.plan.clone() else {
            return;
        };
        let Some(region) = plan.active_target().cloned() else {
            return;
        };
        let region_label = plan.region_label();
        let prefix = plan.prefix();
        if plan.reuse_recent {
            let root = self.heritage_archive_root();
            let at = chrono::Local::now().naive_local();
            let folder = region_folder(&root, &region.sido, &region.city);
            let cached_plan: Vec<(&'static strata_refmap::heritage::HeritageDataset, Vec<std::path::PathBuf>)> =
                DATASETS
                    .iter()
                    .map(|dataset| {
                        let files = folder
                            .as_ref()
                            .map(|f| find(f, dataset, at))
                            .unwrap_or_default();
                        (dataset, files)
                    })
                    .collect();
            let has_any = cached_plan.iter().any(|(_, files)| !files.is_empty());
            if has_any {
                self.spawn_heritage_reuse(cached_plan, region_label, prefix, plan.job);
                return;
            }
            if !self.accounts.heritage_configured {
                if plan.has_more() {
                    self.advance_or_finish_heritage_plan();
                    return;
                }
                plan.job.report_stopped(StopCode::None1, NOTHING_RECEIVED.to_owned());
                self.show_status_message(NOTHING_RECEIVED);
                self.heritage.plan = None;
                return;
            }
        }
        self.start_heritage_download_for_target(&region, region_label, prefix, Vec::new(), plan.job);
    }

    /// Starts an intranet download for one target (optionally skipping already-reused kinds).
    pub(crate) fn start_heritage_download_for_target(
        &mut self,
        region: &HeritageRegion,
        region_label: String,
        prefix: String,
        skip_kinds: Vec<String>,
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
        let stage = format!(
            "{prefix}{} — 인트라넷에서 자료를 받습니다.",
            display_region(region)
        );
        job.report_running(None, Some(stage.clone()));
        self.heritage.download = Some(super::download::Download::new_for_target(
            self,
            region,
            region_label,
            skip_kinds,
            scope,
            job,
            stage.clone(),
        ));
        self.show_status_message(stage.clone());
        self.status_bar_hint = stage;
        self.heritage_run_requested = true;
    }

    /// Advances to the next city in the active plan, or finishes the shared gauge job.
    pub(crate) fn advance_or_finish_heritage_plan(&mut self) {
        let has_next = self.heritage.plan.as_mut().is_some_and(HeritagePlan::advance);
        if has_next {
            self.start_current_heritage_target();
        } else if let Some(plan) = self.heritage.plan.take() {
            plan.job.report_done(DONE);
            self.show_status_message(DONE);
        }
    }
}
