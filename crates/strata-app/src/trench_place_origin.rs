//! Manual trench grid origin-pick workflow (`target/cpp-ref/src/app/MainWindow.cpp:1998-2031`).
//!
//! Canvas clicks arrive in `work_crs` (`EPSG:5186` or `EPSG:5187` metres, x then y) and are
//! transformed via PROJ (`strata_engine::Transformer`, fail-closed) into the `trial_trench`
//! table CRS before building the grid cells and committing through `trench_place::commit_cells`.

use eframe::egui;
use strata_canvas2d::map_tools::MapToolKind;
use strata_engine::Transformer;
use strata_geo::trench_plan::build;
use strata_types::crs::CrsCode;

use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;

use super::{commit_cells, guard, picked_area, spec_from_dialog, trench_index, NO_LAYER};

/// Guide text set by `dlg_trench_generator.rs` when clicking 「맵에 찍기」.
const DLG_PICK_SENTINEL: &str = "맵을 한 번 찍어 시굴격자 원점을 지정하세요.";
/// C++ `MainWindow::beginTrenchOriginPick` (`MainWindow.cpp:2016`).
const PICK_PROMPT: &str = "시굴격자: 놓을 자리(원점)를 지도에서 누르세요.";
const EMPTY_GRID_MSG: &str = "격자를 계산하지 못했습니다. 간격과 범위를 확인하세요.";
const BAD_CRS_MSG: &str = "시굴격자 레이어의 좌표계를 확인할 수 없어 격자를 놓지 못했습니다.";

/// True when `draw_guide_message` currently holds the `dlg_trench_generator` 「맵에 찍기」 sentinel.
pub(crate) fn has_pick_sentinel(app: &StrataAppState) -> bool {
    app.home_map.draw_guide_message.as_deref() == Some(DLG_PICK_SENTINEL)
}

/// Enters manual trench origin-pick mode (`MainWindow.cpp:1998-2017`).
pub(crate) fn begin_trench_origin_pick(app: &mut StrataAppState) {
    app.active_tab = MainTab::Map;
    app.active_tool = MapToolKind::TrenchPlace;
    app.show_status_message(PICK_PROMPT);
}

/// Places a trench grid anchored at `origin_work` (`work_crs` metres, x then y)
/// (`MainWindow.cpp:2019-2031`).
pub(crate) fn place_trench_grid_at(app: &mut StrataAppState, origin_work: [f64; 2]) {
    if app.survey_path.is_none() {
        app.show_status_message("먼저 「새 조사」를 만들거나 「열기」로 조사를 여세요.");
        return;
    }
    let Some(trench_i) = trench_index(app) else {
        app.show_status_message(NO_LAYER);
        return;
    };
    let work_epsg = CrsCode::from(app.work_crs).epsg_number();
    let trench_srs = app.survey_tables[trench_i].srs_id;
    let Ok(trench_epsg) = u32::try_from(trench_srs) else {
        app.show_status_message(BAD_CRS_MSG);
        return;
    };
    if trench_epsg == 0 || trench_epsg == 4326 {
        app.show_status_message(BAD_CRS_MSG);
        return;
    }
    let origin = if trench_epsg == work_epsg {
        origin_work
    } else {
        match Transformer::new(work_epsg, trench_epsg).and_then(|tr| tr.transform(origin_work)) {
            Ok(pt) => pt,
            Err(_) => {
                app.show_status_message(BAD_CRS_MSG);
                return;
            }
        }
    };
    if !origin[0].is_finite() || !origin[1].is_finite() {
        app.show_status_message(EMPTY_GRID_MSG);
        return;
    }
    let mut spec = spec_from_dialog(app);
    spec.origin_x = origin[0];
    spec.origin_y = origin[1];
    let cells = build(&spec);
    if cells.is_empty() {
        app.show_status_message(EMPTY_GRID_MSG);
        return;
    }
    let area_m2 = picked_area(app).area_m2;
    commit_cells(app, &cells, area_m2, 0.0);
}

/// Intercepts canvas primary clicks when `MapToolKind::TrenchPlace` is active.
/// Returns `true` only when a click was handled or blocked so drag-panning still works
/// while preventing any legacy canvas click fallback.
pub(crate) fn handle_origin_click(
    app: &mut StrataAppState,
    response: &egui::Response,
    rect: egui::Rect,
) -> bool {
    if app.active_tab != MainTab::Map || app.active_tool != MapToolKind::TrenchPlace {
        return false;
    }
    // Check app-owned modal/popup state only (never `egui::Memory::any_popup_open()`, which can stay stale after a modal ComboBox closes).
    let blocked = !app.map_rendering_enabled
        || app.modal_window_open()
        || app.home_map.real_survey.trench_replace_ask.is_some()
        || app.app_popup_menu_open()
        || app.ribbon.app_bar.address_popup_open
        || app.home_map.section_split_open
        || app.modals.active.is_some_and(|m| m != ActiveModalDialog::TrenchGenerator);
    if blocked {
        return response.clicked();
    }
    if response.clicked_by(egui::PointerButton::Primary) {
        if let Some(pos) = response.interact_pointer_pos() {
            let origin_work = crate::gui_tab_map::s2w(rect, &app.home_map.viewport, pos);
            place_trench_grid_at(app, origin_work);
        }
        return true;
    }
    false
}

/// Post-modal synchronization from `shell_workspace.rs`:
/// 1) Activates manual trench origin-pick when 「맵에 찍기」 closes `TrenchGenerator`.
/// 2) Renders `trench_replace_ask` reliably even if modal controller paths change
///    (per-pass deduplicated inside `guard::render_trench_replace_ask`).
pub(crate) fn sync_after_modal(
    app: &mut StrataAppState,
    ctx: &egui::Context,
    trench_dlg_was_open: bool,
    sentinel_before: bool,
) {
    let pick_triggered = !sentinel_before
        && trench_dlg_was_open
        && app.modals.active.is_none()
        && !app.modals.trench_auto_place
        && has_pick_sentinel(app);
    if pick_triggered {
        begin_trench_origin_pick(app);
    }
    guard::render_trench_replace_ask(app, ctx);
}
