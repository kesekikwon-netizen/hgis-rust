//! Shared UI state for layer context menu dialogs and background tasks.
//! Kept thread-local and scoped to the active survey path so we do not touch
//! `app_state.rs` or `tabs_home_map_state.rs`, and parallel unit tests remain isolated.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::thread::JoinHandle;

use eframe::egui;

use crate::app_state::StrataAppState;

/// Pending attribute picker / table modal (`layer.attributes`, `MainWindowEditing.cpp:365-404`).
#[derive(Debug, Clone)]
pub(crate) struct AttrPickerRow {
    pub(crate) fid: i64,
    pub(crate) summary: String,
    pub(crate) kind: String,
    pub(crate) period: String,
    pub(crate) note: String,
}

#[derive(Debug, Clone)]
pub(crate) struct AttrPickerState {
    pub(crate) layer_key: String,
    pub(crate) layer_name: String,
    pub(crate) rows: Vec<AttrPickerRow>,
    pub(crate) selected_idx: usize,
}

/// Pending confirmation prompt before clearing all features (`layer.clear`, `MainWindowEditing.cpp:1491-1497`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClearAskState {
    pub(crate) layer_key: String,
    pub(crate) layer_name: String,
    pub(crate) count: usize,
}

/// Pending confirmation prompt for offline tile saving (`layer.offline`, `MainWindowOffline.cpp:239-297`).
#[derive(Debug, Clone)]
pub(crate) struct OfflineAskState {
    pub(crate) layer_key: String,
    pub(crate) layer_name: String,
    pub(crate) title: String,
    pub(crate) message: String,
    pub(crate) ask_policy_first: bool,
    pub(crate) bbox_3857: [f64; 4],
    pub(crate) min_zoom: u8,
    pub(crate) max_zoom: u8,
    pub(crate) jpeg: bool,
    pub(crate) default_out_path: Option<PathBuf>,
}

/// Result returned by the background MBTiles pack builder thread.
#[derive(Debug, Clone)]
pub(crate) struct OfflinePackOutcome {
    pub(crate) out_path: PathBuf,
    pub(crate) result: Result<usize, String>,
}

/// Running background offline tile pack job, tagged with the survey path that launched it.
pub(crate) struct OfflineJobState {
    pub(crate) survey_path: Option<PathBuf>,
    pub(crate) layer_name: String,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) rx: Receiver<OfflinePackOutcome>,
}

/// Result returned by the background single-layer EPSG:5179 SHP export worker (`S3-EXP5179`).
#[derive(Debug, Clone)]
pub(crate) struct Export5179Outcome {
    pub(crate) layer_name: String,
    pub(crate) summary: Option<String>,
    pub(crate) result: Result<(PathBuf, u64), String>,
}

/// Running background single-layer EPSG:5179 SHP export job.
/// Kept alive across Save / Save-As / title changes so `is_export5179_running` stays accurate and
/// the worker thread is always joined cleanly rather than orphaned.
pub(crate) struct Export5179JobState {
    pub(crate) layer_name: String,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) rx: Receiver<Export5179Outcome>,
    pub(crate) handle: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub(crate) struct LayerMenuUiState {
    pub(crate) survey_path: Option<PathBuf>,
    pub(crate) ctx_wake: Option<egui::Context>,
    pub(crate) attr_picker: Option<AttrPickerState>,
    pub(crate) clear_ask: Option<ClearAskState>,
    pub(crate) offline_ask: Option<OfflineAskState>,
    pub(crate) offline_job: Option<OfflineJobState>,
    pub(crate) export5179_job: Option<Export5179JobState>,
}

thread_local! {
    static UI_STATE: RefCell<LayerMenuUiState> = RefCell::new(LayerMenuUiState::default());
}

pub(crate) fn with_ui_state<R>(app: &StrataAppState, f: impl FnOnce(&mut LayerMenuUiState) -> R) -> R {
    UI_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.survey_path != app.survey_path {
            st.survey_path.clone_from(&app.survey_path);
            st.attr_picker = None;
            st.clear_ask = None;
            st.offline_ask = None;
        }
        if st.offline_job.as_ref().is_some_and(|j| j.survey_path != app.survey_path) {
            if let Some(job) = st.offline_job.take() {
                job.cancel.store(true, Ordering::Relaxed);
            }
        }
        // NOTE (S3-EXP5179-FIX1 P0-3): never drop `st.export5179_job` on Save / Save-As / title
        // change; the worker writes an immutable snapshot to the chosen output SHP and is tracked
        // until completion or bounded shutdown in `on_exit`.
        f(&mut st)
    })
}

/// Returns true if any layer-menu overlay modal currently owns Escape / input.
pub(crate) fn layer_menu_overlay_open(app: &StrataAppState) -> bool {
    with_ui_state(app, |st| {
        st.attr_picker.is_some() || st.clear_ask.is_some() || st.offline_ask.is_some()
    })
}

#[cfg(test)]
pub(crate) fn reset_ui_state_for_test() {
    let old_job = UI_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        let job = st.export5179_job.take();
        *st = LayerMenuUiState::default();
        job
    });
    if let Some(mut job) = old_job {
        job.cancel.store(true, Ordering::Relaxed);
        if let Some(h) = job.handle.take() {
            let _ = h.join();
        }
    }
}
