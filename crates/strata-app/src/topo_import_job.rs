//! Asynchronous background worker state for SHP/DXF/GPKG topographic sheet import
//! (`P1-3`, `P1-4`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use strata_net::topographic_catalog::Record;

use super::write::{load_and_write_record, look_for_topo, TOPO_KEY_PREFIX};
use crate::ref_vector::data::LoadSpec;

/// One selected topographic record scheduled for background transform + GPKG write.
#[derive(Debug, Clone)]
pub(crate) struct TopoImportItemSpec {
    pub row_idx: usize,
    pub record: Record,
    pub src_epsg: u32,
    pub work_epsg: u32,
    pub out_dir: PathBuf,
}

/// One successfully transformed & written layer ready to mount on the UI thread.
#[derive(Debug, Clone)]
pub(crate) struct TopoImportLoaded {
    pub row_idx: usize,
    pub key: String,
    pub title: String,
    pub spec: LoadSpec,
}

/// Aggregated batch result delivered from the background import worker.
#[derive(Debug, Clone, Default)]
pub(crate) struct TopoImportBatchResult {
    pub loaded: Vec<TopoImportLoaded>,
    pub errors: Vec<String>,
    pub canceled: bool,
}

/// Background topographic import worker handle (with cancel, progress, and survey isolation).
pub(crate) struct TopoImportAsyncState {
    pub running: bool,
    pub cancel: Arc<AtomicBool>,
    pub progress_done: Arc<AtomicUsize>,
    pub progress_total: Arc<AtomicUsize>,
    started_survey: Option<PathBuf>,
    work_auth: String,
    rx: Option<Receiver<TopoImportBatchResult>>,
}

impl Default for TopoImportAsyncState {
    fn default() -> Self {
        Self {
            running: false,
            cancel: Arc::new(AtomicBool::new(false)),
            progress_done: Arc::new(AtomicUsize::new(0)),
            progress_total: Arc::new(AtomicUsize::new(0)),
            started_survey: None,
            work_auth: String::new(),
            rx: None,
        }
    }
}

impl std::fmt::Debug for TopoImportAsyncState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TopoImportAsyncState")
            .field("running", &self.running)
            .field("work_auth", &self.work_auth)
            .finish_non_exhaustive()
    }
}

impl Clone for TopoImportAsyncState {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl TopoImportAsyncState {
    /// Spawns a background worker to transform and write `items`, preserving any `pre_errors`.
    pub(crate) fn start(
        &mut self,
        items: Vec<TopoImportItemSpec>,
        pre_errors: Vec<String>,
        started_survey: Option<PathBuf>,
        work_auth: String,
    ) {
        self.cancel.store(true, Ordering::Release);
        let cancel = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicUsize::new(0));
        let total = Arc::new(AtomicUsize::new(items.len()));
        let cancel_bg = Arc::clone(&cancel);
        let done_bg = Arc::clone(&done);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut batch = TopoImportBatchResult {
                loaded: Vec::new(),
                errors: pre_errors,
                canceled: false,
            };
            for item in items {
                if cancel_bg.load(Ordering::Acquire) {
                    batch.canceled = true;
                    break;
                }
                match load_and_write_record(
                    &item.record,
                    item.src_epsg,
                    item.work_epsg,
                    &item.out_dir,
                    &cancel_bg,
                ) {
                    Ok((out_gpkg, table, kind)) => {
                        let key = format!(
                            "{TOPO_KEY_PREFIX}{}",
                            crate::modal_topo_rows::topo_record_key(&item.record)
                        );
                        let title = item.record.label_ko().to_owned();
                        let spec = LoadSpec {
                            file: out_gpkg,
                            table,
                            work_epsg: item.work_epsg,
                            look: look_for_topo(item.record.category, kind),
                            label: None,
                        };
                        batch.loaded.push(TopoImportLoaded {
                            row_idx: item.row_idx,
                            key,
                            title,
                            spec,
                        });
                    }
                    Err(err) => {
                        if cancel_bg.load(Ordering::Acquire) {
                            batch.canceled = true;
                            break;
                        }
                        batch.errors.push(format!("{}: {err}", item.record.label_ko()));
                    }
                }
                done_bg.fetch_add(1, Ordering::Release);
            }
            let _ = tx.send(batch);
        });
        self.running = true;
        self.cancel = cancel;
        self.progress_done = done;
        self.progress_total = total;
        self.started_survey = started_survey;
        self.work_auth = work_auth;
        self.rx = Some(rx);
    }

    /// Signals cancellation and detaches the receiver so stale results are discarded.
    pub(crate) fn cancel_active(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.running = false;
        self.started_survey = None;
        self.rx = None;
    }

    /// Polls for worker completion; discards results if `current_survey` changed.
    pub(crate) fn poll_for_survey(
        &mut self,
        current_survey: Option<&Path>,
    ) -> Option<(TopoImportBatchResult, String)> {
        if self.running && self.started_survey.as_deref() != current_survey {
            self.cancel_active();
            return None;
        }
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(res) => {
                self.running = false;
                self.rx = None;
                self.started_survey = None;
                Some((res, self.work_auth.clone()))
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.running = false;
                self.rx = None;
                self.started_survey = None;
                Some((
                    TopoImportBatchResult {
                        loaded: Vec::new(),
                        errors: vec!["수치지형도 추가 작업 스레드가 예기치 않게 종료되었습니다.".to_owned()],
                        canceled: false,
                    },
                    self.work_auth.clone(),
                ))
            }
        }
    }

    #[must_use]
    pub(crate) fn progress_fraction(&self) -> f32 {
        let total = self.progress_total.load(Ordering::Acquire);
        if total == 0 {
            return 0.0;
        }
        let done = self.progress_done.load(Ordering::Acquire).min(total);
        #[allow(clippy::cast_precision_loss)]
        {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        }
    }
}
