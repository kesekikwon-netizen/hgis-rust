//! One whole-run gauge (`target/cpp-ref/src/app/MainWindow.cpp:3135-3148`, owner exception HER-API1).

use std::path::PathBuf;

use strata_net::heritage_auto::HeritageConfig;
use strata_refmap::heritage::DATASETS;

use crate::app_state::StrataAppState;
use crate::download_jobs::DownloadJobHandle;

#[path = "heritage_download_import.rs"]
mod import;
#[cfg(test)]
use import::ImportFailure;
pub(crate) use import::{Group, Reply};
use import::{Task, Worker};
#[cfg(test)]
#[path = "heritage_download_group_tests.rs"]
mod group_tests;
#[cfg(test)]
#[path = "heritage_download_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "heritage_download_worker_tests.rs"]
mod worker_tests;

#[derive(Clone)]
pub(crate) struct Context {
    pub(crate) survey: PathBuf,
    pub(crate) sido: String,
    pub(crate) city: String,
    /// Non-empty when more than one city is fetched, appended as ` · <시군>` (`KaHeritageBrowserPlan.cpp:20-22`).
    pub(crate) region_label: String,
    pub(crate) root: PathBuf,
    /// Coordinates of the captured scope and output layers, EPSG:5187 or EPSG:5186.
    pub(crate) work_epsg: u32,
    pub(crate) account: crate::heritage_receipt::AccountState,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    Pending,
    Importing(Group),
    Publishing(Group),
    Imported,
    Absent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Receiving,
    Importing,
    Settled,
}

pub(crate) struct Download {
    pub(crate) context: Context,
    pub(super) config: Option<HeritageConfig>,
    pub(crate) skip_kinds: Vec<String>,
    pub(crate) job: DownloadJobHandle,
    worker: Worker,
    pub(crate) kinds: [Kind; DATASETS.len()],
    phase: Phase,
    receipts: usize,
    last_receiving_note: String,
    /// Ensures `warn_field` is shown at most once per heritage download job (`D1-C05`).
    pub(super) failure_warned: bool,
}

impl Download {
    pub(crate) fn set_fixture_base(&mut self, base: String) {
        if let Some(config) = self.config.as_mut() {
            config.fixture_base = Some(base);
        }
    }
    #[cfg(windows)]
    pub(crate) fn browser_options(
        &mut self,
        data_parent: PathBuf,
    ) -> Option<strata_heritage_run::RunOptions> {
        Some(strata_heritage_run::RunOptions {
            data_parent,
            config: self.config.take()?,
            network_allowed: std::sync::Arc::new(strata_net::network::is_allowed),
            download_root: self.context.root.clone(),
            skip_kinds: self.skip_kinds.clone(),
        })
    }

    pub(crate) fn new_for_target(
        app: &StrataAppState,
        region: &strata_net::heritage_region::HeritageRegion,
        region_label: String,
        skip_kinds: Vec<String>,
        scope: strata_engine::Scope,
        job: DownloadJobHandle,
        stage: String,
    ) -> Self {
        let context = Context {
            survey: app.survey_path.clone().unwrap_or_default(),
            sido: region.sido.clone(),
            city: region.city.clone(),
            region_label,
            root: app.heritage_archive_root(),
            work_epsg: app.work_crs.epsg_code(),
            account: crate::heritage_run_start::receipt_account_state(app),
        };
        let config = HeritageConfig {
            account_id: app.accounts.heritage_creds.username.clone(),
            account_password: app.accounts.heritage_creds.password.clone(),
            sido: context.sido.clone(),
            city: context.city.clone(),
            fixture_base: std::env::var("KA_HGIS_HERITAGE_FIXTURE").ok(),
        };
        let worker = Worker::start(context.clone(), scope, job.clone());
        let kinds = std::array::from_fn(|index| {
            if skip_kinds.iter().any(|s| s == DATASETS[index].name) {
                Kind::Imported
            } else {
                Kind::Pending
            }
        });
        Self {
            context,
            config: Some(config),
            skip_kinds,
            job,
            worker,
            kinds,
            phase: Phase::Receiving,
            receipts: 0,
            last_receiving_note: stage,
            failure_warned: false,
        }
    }

    fn complete(&self) -> bool {
        self.phase == Phase::Importing
            && self.receipts == 0
            && self
                .kinds
                .iter()
                .all(|kind| matches!(kind, Kind::Imported | Kind::Absent))
    }

    pub(crate) fn publication_pending(&self) -> bool {
        self.phase != Phase::Settled
            && self
                .kinds
                .iter()
                .any(|kind| matches!(kind, Kind::Publishing(_)))
    }
}

#[path = "heritage_download_drive.rs"]
mod drive;
#[path = "heritage_download_events.rs"]
mod events;
#[path = "heritage_download_results.rs"]
mod results;
