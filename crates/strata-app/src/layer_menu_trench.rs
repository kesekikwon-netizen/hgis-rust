//! 「시굴격자」 submenu actions (`layer.trench10`, `layer.trench2`, `layer.trenchCustom`).
//! Mirrors `target/cpp-ref/src/app/MainWindow.cpp:1816-1859` (`startTrenchGrid`) and
//! `:2039-2152` (`applyTrenchByRatio`). Reuses `crate::trench_place` so background planning,
//! `trial_trench` commit, undo step, and hand-edit replacement guards stay unified.

use eframe::egui;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;

/// Opens the custom trench generator dialog (`layer.trenchCustom`, `MainWindow.cpp:1816-1859`).
pub(crate) fn open_trench_custom_dialog(app: &mut StrataAppState) {
    if app.survey_path.is_none() {
        app.show_status_message("먼저 「새 조사」를 만들거나 「열기」로 조사를 여세요.");
        return;
    }
    app.modals.active = Some(ActiveModalDialog::TrenchGenerator);
}

/// Starts automatic ratio trench generation (`10.0` or `2.0` percent) on the background thread
/// via `trench_place::place_trenches_in_area` (`MainWindow.cpp:2039-2152`).
pub(crate) fn apply_trench_ratio(app: &mut StrataAppState, area_key: &str, target_pct: f64) {
    if app.survey_path.is_none() {
        app.show_status_message("먼저 「새 조사」를 만들거나 「열기」로 조사를 여세요.");
        return;
    }
    let has_area = app
        .survey_tables
        .iter()
        .find(|t| t.table == area_key || t.table == "survey_area")
        .is_some_and(|t| !t.layer.features.is_empty());
    if !has_area {
        app.show_status_message("먼저 조사구역을 그린 뒤 그 레이어에서 우클릭하세요.");
        return;
    }
    app.modals.trench_auto_place = true;
    // 0 = 시굴 10%, 1 = 표본 2% (matches trench_place_job.rs:106).
    app.modals.trench_survey_kind_idx = if target_pct < 5.0 { 1 } else { 0 };
    crate::trench_place::place_trenches_in_area(app);
}

/// Polls any background trench-place job and renders the replace confirmation modal when the
/// `TrenchGenerator` dialog itself is not open (avoids double-polling/rendering).
pub(crate) fn poll_trench_outside_dialog(app: &mut StrataAppState, ctx: &egui::Context) {
    if app.modals.active == Some(ActiveModalDialog::TrenchGenerator) {
        return;
    }
    crate::trench_place::poll_trench_place(app, ctx);
    crate::trench_place::guard::render_trench_replace_ask(app, ctx);
}
