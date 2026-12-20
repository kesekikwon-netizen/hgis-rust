//! Owned modal state for More menu dialogs (`extract`, `hygiene`, `csv_gcp`, `google_notice`)
//! so `StrataAppState::non_search_overlay_modal_open()` blocks map clicks, Delete, wheel zoom,
//! and shortcuts without touching `app_state.rs`.

use std::cell::RefCell;

use super::csv_gcp::ControlCsvPreview;
use super::extract::PendingExtract;
use super::hygiene::PendingHygiene;

#[derive(Default)]
struct MoreMenuUiState {
    extract: Option<PendingExtract>,
    hygiene: Option<PendingHygiene>,
    csv_gcp: Option<ControlCsvPreview>,
    google_notice: bool,
}

thread_local! {
    static STATE: RefCell<MoreMenuUiState> = RefCell::new(MoreMenuUiState::default());
}

pub(super) fn any_open() -> bool {
    STATE.with(|s| {
        let st = s.borrow();
        st.extract.is_some() || st.hygiene.is_some() || st.csv_gcp.is_some() || st.google_notice
    })
}

pub(super) fn set_extract(val: Option<PendingExtract>) {
    STATE.with(|s| s.borrow_mut().extract = val);
}

pub(super) fn get_extract() -> Option<PendingExtract> {
    STATE.with(|s| s.borrow().extract.clone())
}

pub(super) fn set_hygiene(val: Option<PendingHygiene>) {
    STATE.with(|s| s.borrow_mut().hygiene = val);
}

pub(super) fn get_hygiene() -> Option<PendingHygiene> {
    STATE.with(|s| s.borrow().hygiene.clone())
}

pub(super) fn set_csv_gcp(val: Option<ControlCsvPreview>) {
    STATE.with(|s| s.borrow_mut().csv_gcp = val);
}

pub(super) fn get_csv_gcp() -> Option<ControlCsvPreview> {
    STATE.with(|s| s.borrow().csv_gcp.clone())
}

pub(super) fn set_google_notice(open: bool) {
    STATE.with(|s| s.borrow_mut().google_notice = open);
}

pub(super) fn google_notice_open() -> bool {
    STATE.with(|s| s.borrow().google_notice)
}

#[cfg(test)]
pub(super) fn clear_all() {
    STATE.with(|s| *s.borrow_mut() = MoreMenuUiState::default());
}
