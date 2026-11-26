//! PERF-06 async background scan state (cancel + generation token) & PERF-16(2) row cache
//! for `KaTopographicImportDialog` (`target/cpp-ref/src/app/KaTopographicImportDialog.cpp:433-497`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use strata_net::topographic_catalog::{Record, ScanResult};

use crate::modal_topo_rows::{topo_crs_label_ko, TopoTableRow, TOPO_CRS_CANDIDATES, TOPO_CRS_UNKNOWN};

/// Async scan worker handle + cached `Vec<TopoTableRow>` (stored in `ModalDialogController`).
pub(crate) struct TopoScanAsyncState {
    pub scan_revision: u64,
    pub running: bool,
    pub cancel: Arc<AtomicBool>,
    pub progress_done: Arc<AtomicUsize>,
    pub progress_total: Arc<AtomicUsize>,
    rx: Option<Receiver<(u64, ScanResult)>>,
    rows_cache: Vec<TopoTableRow>,
    records_rev: u64,
    cache_rev: u64,
    rebuild_count: usize,
    pub(crate) import_job: crate::dlg_topographic_import::topo_import_load::TopoImportAsyncState,
}

impl Default for TopoScanAsyncState {
    fn default() -> Self {
        Self {
            scan_revision: 0,
            running: false,
            cancel: Arc::new(AtomicBool::new(false)),
            progress_done: Arc::new(AtomicUsize::new(0)),
            progress_total: Arc::new(AtomicUsize::new(0)),
            rx: None,
            rows_cache: Vec::new(),
            records_rev: 1,
            cache_rev: 0,
            rebuild_count: 0,
            import_job: crate::dlg_topographic_import::topo_import_load::TopoImportAsyncState::default(),
        }
    }
}

impl std::fmt::Debug for TopoScanAsyncState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TopoScanAsyncState")
            .field("scan_revision", &self.scan_revision)
            .field("running", &self.running)
            .field("rebuild_count", &self.rebuild_count)
            .finish_non_exhaustive()
    }
}

impl Clone for TopoScanAsyncState {
    fn clone(&self) -> Self {
        Self {
            scan_revision: self.scan_revision,
            running: false,
            cancel: Arc::new(AtomicBool::new(false)),
            progress_done: Arc::new(AtomicUsize::new(0)),
            progress_total: Arc::new(AtomicUsize::new(0)),
            rx: None,
            rows_cache: self.rows_cache.clone(),
            records_rev: self.records_rev,
            cache_rev: self.cache_rev,
            rebuild_count: self.rebuild_count,
            import_job: crate::dlg_topographic_import::topo_import_load::TopoImportAsyncState::default(),
        }
    }
}

impl TopoScanAsyncState {
    /// Cancels any previous scan, bumps `scan_revision`, and spawns a background scan thread.
    pub(crate) fn start_with<F>(&mut self, folder: &Path, runner: F)
    where
        F: FnOnce(&Path, &AtomicBool, &dyn Fn(usize, usize)) -> ScanResult + Send + 'static,
    {
        self.cancel.store(true, Ordering::Release);
        self.scan_revision = self.scan_revision.wrapping_add(1);
        let rev = self.scan_revision;
        let cancel = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicUsize::new(0));
        let total = Arc::new(AtomicUsize::new(0));
        let cancel_bg = Arc::clone(&cancel);
        let done_bg = Arc::clone(&done);
        let total_bg = Arc::clone(&total);
        let folder_buf: PathBuf = folder.to_path_buf();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let progress = |d: usize, t: usize| {
                done_bg.store(d, Ordering::Release);
                total_bg.store(t, Ordering::Release);
            };
            let result = runner(&folder_buf, &cancel_bg, &progress);
            let _ = tx.send((rev, result));
        });
        self.running = true;
        self.cancel = cancel;
        self.progress_done = done;
        self.progress_total = total;
        self.rx = Some(rx);
    }

    /// Cancels any in-flight scan and advances the generation token so stale results are ignored.
    pub(crate) fn cancel_active(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.scan_revision = self.scan_revision.wrapping_add(1);
        self.running = false;
        self.rx = None;
    }

    /// Polls for scan completion; returns `Some(ScanResult)` only when revision matches current.
    pub(crate) fn poll(&mut self) -> Option<ScanResult> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok((rev, res)) => {
                if rev == self.scan_revision {
                    self.running = false;
                    self.rx = None;
                    Some(res)
                } else {
                    // Discard stale completion from a superseded scan.
                    None
                }
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.running = false;
                self.rx = None;
                None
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

    pub(crate) fn mark_records_changed(&mut self) {
        self.records_rev = self.records_rev.wrapping_add(1);
    }

    /// Returns the cached `Vec<TopoTableRow>`, rebuilding only when `topo_records` changed (PERF-16(2)).
    pub(crate) fn ensure_rows(&mut self, records: &[Record]) -> &[TopoTableRow] {
        if self.cache_rev != self.records_rev {
            self.rows_cache = build_topo_table_rows(records);
            self.cache_rev = self.records_rev;
            self.rebuild_count = self.rebuild_count.saturating_add(1);
        }
        &self.rows_cache
    }

    #[must_use]
    pub(crate) fn rebuild_count(&self) -> usize {
        self.rebuild_count
    }
}

/// Builds display rows from scanned catalog records (`KaTopographicImportDialog.cpp:462-491`).
#[must_use]
pub(crate) fn build_topo_table_rows(records: &[Record]) -> Vec<TopoTableRow> {
    records
        .iter()
        .map(|record| {
            let mut choices = vec![TOPO_CRS_UNKNOWN.to_owned()];
            if let Some(epsg) = record.crs_epsg() {
                choices.push(format!("파일 정보: {}", topo_crs_label_ko(epsg)));
            }
            for epsg in TOPO_CRS_CANDIDATES {
                choices.push(topo_crs_label_ko(epsg).to_owned());
            }
            TopoTableRow {
                label: record.label_ko().to_owned(),
                file_name: Path::new(&record.source).file_name().map_or_else(
                    || record.source.clone(),
                    |name| name.to_string_lossy().into_owned(),
                ),
                review_reason: record.review_reason.clone(),
                extent_label: record.extent_label_ko(),
                choices,
            }
        })
        .collect()
}

impl crate::modal_controller_state::ModalDialogController {
    /// Starts an asynchronous folder scan with real `strata_net` progress & cancel support (PERF-06).
    pub fn start_topo_scan_async(&mut self, folder: &Path) {
        self.start_topo_scan_with(folder, |dir, cancel, on_progress| {
            let mut cb = |done, total| on_progress(done, total);
            strata_net::topographic_catalog::scan_folder_with_progress(dir, cancel, &mut cb)
        });
    }

    /// Starts an asynchronous folder scan using an injectable runner (used directly by unit tests).
    pub fn start_topo_scan_with<F>(&mut self, folder: &Path, runner: F)
    where
        F: FnOnce(&Path, &AtomicBool, &dyn Fn(usize, usize)) -> ScanResult + Send + 'static,
    {
        self.topo_folder = folder.to_string_lossy().into_owned();
        self.topo_status_text =
            "받은 자료를 확인하고 있습니다… 지도 작업을 계속할 수 있습니다.".to_owned();
        self.topo_progress_pct = 0.0;
        self.topo_scan_async.start_with(folder, runner);
    }

    /// Polls the background topo scan; returns `true` while still running.
    pub fn poll_topo_scan(&mut self) -> bool {
        if self.topo_scan_async.running {
            self.topo_progress_pct = self.topo_scan_async.progress_fraction();
        }
        if let Some(res) = self.topo_scan_async.poll() {
            self.apply_topo_scan_result(res);
        }
        self.topo_scan_async.running
    }

    #[must_use]
    pub fn topo_scan_running(&self) -> bool {
        self.topo_scan_async.running
    }

    /// Returns cached display rows, rebuilding only when `topo_records` changes (PERF-16(2)).
    pub fn cached_topo_table_rows(&mut self) -> &[TopoTableRow] {
        self.topo_scan_async.ensure_rows(&self.topo_records)
    }

    #[must_use]
    pub fn topo_rows_rebuild_count(&self) -> usize {
        self.topo_scan_async.rebuild_count()
    }
}
