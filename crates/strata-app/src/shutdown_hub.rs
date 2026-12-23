//! Safe-Rust bounded shutdown coordinator (`S3-OPT`): cancels active workers, closes hidden
//! browser sessions, reaps child-backed tasks within a bounded wait, and removes scratch dirs.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::app_state::StrataAppState;

const EXIT_WAIT_BUDGET: Duration = Duration::from_millis(250);
const EXIT_TOTAL_BUDGET: Duration = Duration::from_millis(300);
const POLL_STEP: Duration = Duration::from_millis(10);

type CleanupHook = Box<dyn FnOnce() + Send>;

pub(crate) struct ShutdownHub {
    cancel: Arc<AtomicBool>,
    scratch_dirs: Mutex<Vec<PathBuf>>,
    hooks: Mutex<Vec<CleanupHook>>,
}

impl std::fmt::Debug for ShutdownHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShutdownHub").field("cancelled", &self.cancel.load(Ordering::Relaxed)).finish_non_exhaustive()
    }
}

impl ShutdownHub {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self { cancel: Arc::new(AtomicBool::new(false)), scratch_dirs: Mutex::new(Vec::new()), hooks: Mutex::new(Vec::new()) }
    }
    #[must_use]
    pub(crate) fn global() -> &'static Self {
        static GLOBAL: OnceLock<ShutdownHub> = OnceLock::new();
        GLOBAL.get_or_init(Self::new)
    }
    #[must_use]
    pub(crate) fn cancel_flag(&self) -> Arc<AtomicBool> { Arc::clone(&self.cancel) }
    #[must_use]
    pub(crate) fn is_cancelled(&self) -> bool { self.cancel.load(Ordering::Acquire) }
    pub(crate) fn trigger(&self) { self.cancel.store(true, Ordering::Release); }

    pub(crate) fn register_scratch_dir(&self, dir: PathBuf) {
        let mut guard = self.scratch_dirs.lock().unwrap_or_else(PoisonError::into_inner);
        if !guard.iter().any(|existing| existing == &dir) { guard.push(dir); }
    }

    pub(crate) fn register_hook(&self, hook: impl FnOnce() + Send + 'static) {
        self.hooks.lock().unwrap_or_else(PoisonError::into_inner).push(Box::new(hook));
    }

    /// Runs registered cleanup hooks off-thread with a hard `wait_budget` cap (0 ms when empty).
    pub(crate) fn run_bounded_hooks(&self, wait_budget: Duration) -> bool {
        let hooks = std::mem::take(&mut *self.hooks.lock().unwrap_or_else(PoisonError::into_inner));
        if hooks.is_empty() { return true; }
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("shutdown-cleanup".to_owned()).spawn(move || {
            for hook in hooks { hook(); }
            let _ = tx.send(());
        });
        spawned.is_ok() && rx.recv_timeout(wait_budget).is_ok()
    }

    pub(crate) fn cleanup_scratch_dirs(&self) {
        for dir in std::mem::take(&mut *self.scratch_dirs.lock().unwrap_or_else(PoisonError::into_inner)) {
            if dir.exists() && std::fs::remove_dir_all(&dir).is_err() && dir.exists() {
                std::thread::sleep(POLL_STEP);
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }

    pub(crate) fn shutdown_app(&self, app: &mut StrataAppState) { self.shutdown_app_with_budget(app, EXIT_WAIT_BUDGET, true); }

    pub(crate) fn shutdown_app_with_budget(&self, app: &mut StrataAppState, wait_budget: Duration, clean_global_dem: bool) {
        let deadline = Instant::now() + EXIT_TOTAL_BUDGET;
        self.trigger();
        app.cancel_home_probe();
        app.drop_topographic_post();
        (app.topo, app.dem) = (Default::default(), Default::default());
        app.drop_heritage_run();
        #[cfg(windows)] { app.heritage.browser_run = None; }
        app.heritage.download = None;
        app.drop_reference_map_fetches();
        app.drop_dem_landform_job();
        app.drop_cadastral_run();
        crate::dialogs_modal::cancel_topo_import_modal_jobs(app);
        app.modals.geotiff_export.cancel.store(true, Ordering::Release);
        app.modals.dem_hillshade.cancel.store(true, Ordering::Release);
        (app.modals.geotiff_export, app.modals.dem_hillshade) = (Default::default(), Default::default());
        app.modals.strata3d.reset();
        app.drop_sheet_pdf();
        app.printing.job.cancel();
        (app.printing.job.0, app.printing.catalog) = (None, crate::dlg_drawing_print::print_state::CatalogState::Unrequested);
        app.home_map.terrain3d.reset();
        app.trench_place_job = None;
        app.flush_align_previews_sync();
        let dem_dir = clean_global_dem
            .then(crate::dem_download_ui::current_dem_raster_path)
            .flatten()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .filter(|d| d.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ka-hgis-reference-")));
        if let Some(dir) = dem_dir {
            self.register_hook(move || { let _ = std::fs::remove_dir_all(&dir); });
        }
        app.shutdown_export5179_on_exit();
        let wait_until = (Instant::now() + wait_budget).min(deadline);
        while Instant::now() < wait_until && (app.basemap_fetch.in_flight_count() > 0 || app.cadastral_fetch.in_flight_count() > 0 || app.home_probe_active()) {
            std::thread::sleep(POLL_STEP.min(wait_until.saturating_duration_since(Instant::now())));
        }
        let _ = self.run_bounded_hooks(deadline.saturating_duration_since(Instant::now()).min(wait_budget));
        let (snap_active, snap_prefix) = (app.snap.is_some(), app.snap.as_ref().map(|s| s.prefix.clone()));
        if snap_active { (app.settings_ini, app.survey_path) = (None, None); }
        self.cleanup_scratch_dirs();
        crate::snap_shot_run::cleanup_snap_temp_dir(snap_active, snap_prefix.as_deref(), &crate::snap_shot_run::snap_temp_dir());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs_modal::ActiveModalDialog;

    #[test]
    fn shutdown_hub_bounds_slow_hook_and_cleans_scratch_dir() {
        let (hub, dir) = (ShutdownHub::new(), tempfile::tempdir().expect("tempdir"));
        let scratch = dir.path().join("strata-snap-test");
        std::fs::create_dir_all(&scratch).expect("mkdir");
        hub.register_scratch_dir(scratch.clone());
        hub.register_hook(|| std::thread::sleep(Duration::from_secs(2)));
        let (started, mut app) = (Instant::now(), StrataAppState::new_startup());
        hub.shutdown_app_with_budget(&mut app, Duration::from_millis(40), false);
        assert!(hub.is_cancelled() && started.elapsed() < Duration::from_millis(250) && !scratch.exists());
    }

    #[test]
    fn close_active_modal_cancels_running_jobs_without_skipping_dirty_prompt() {
        let mut app = StrataAppState::new_startup();
        app.close_prompt_open = true;
        (app.modals.geotiff_export.running, app.modals.active) = (true, Some(ActiveModalDialog::GeoTiffExporting));
        app.close_active_modal();
        assert!(app.modals.geotiff_export.cancel.load(Ordering::Acquire) && app.modals.active == Some(ActiveModalDialog::GeoTiffExporting));
        (app.modals.dem_hillshade.running, app.modals.active) = (true, Some(ActiveModalDialog::DemHillshade));
        app.close_active_modal();
        assert!(app.modals.dem_hillshade.cancel.load(Ordering::Acquire) && app.close_prompt_open);
    }
}
