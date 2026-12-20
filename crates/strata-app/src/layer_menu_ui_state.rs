//! Shared UI state for layer context menu dialogs and background tasks.
//! Kept thread-local and scoped to the active survey path so we do not touch
//! `app_state.rs` or `tabs_home_map_state.rs`, and parallel unit tests remain isolated.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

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

#[derive(Default)]
pub(crate) struct LayerMenuUiState {
    pub(crate) survey_path: Option<PathBuf>,
    pub(crate) attr_picker: Option<AttrPickerState>,
    pub(crate) clear_ask: Option<ClearAskState>,
    pub(crate) offline_ask: Option<OfflineAskState>,
    pub(crate) offline_job: Option<OfflineJobState>,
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
                job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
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
    UI_STATE.with(|cell| {
        *cell.borrow_mut() = LayerMenuUiState::default();
    });
}
