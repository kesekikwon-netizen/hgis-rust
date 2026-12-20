//! Coordinate-grid lock and hand-edit overwrite protection for `trial_trench`
//! (`target/cpp-ref/src/core/TrenchLayerEdit.cpp:30-100,194-207`,
//! `KaTrenchDialogPlan.cpp:43-51,199-214`).

use eframe::egui;
use strata_geo::trench_grid_snap::Grid;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_storage::wkb_codec::WkbGeometry;

use crate::app_state::StrataAppState;
use crate::gui_tab_map::ShellGridConfig;

use super::{commit_cells_confirmed, trench_index};

#[path = "trench_slope_sample.rs"]
mod slope_sample;
#[cfg(test)]
pub(crate) use slope_sample::compute_trench_slope;
pub(super) use slope_sample::{sample_in_memory_dem, survey_area_work_bbox};

/// Standard L-shape arm length (15 m) and trench width (2 m) (`KaTrenchDialog.cpp:253-255`).
pub(crate) const L_ARM_M: f64 = 15.0;
pub(crate) const TRENCH_WIDTH_M: f64 = 2.0;

const PLACED_HISTORY: usize = 8;

/// Syncs projected coordinate-grid settings from egui temp state when the dialog renders.
pub(crate) fn sync_coord_grid_from_ctx(app: &mut StrataAppState, ctx: &egui::Context) {
    let maybe_cfg = ctx.data(|d| d.get_temp::<ShellGridConfig>(egui::Id::unique("ka_shell_grid_cfg")));
    if let Some(cfg) = maybe_cfg {
        app.home_map.real_survey.coord_grid_step_m = cfg.step_m;
        app.home_map.real_survey.coord_grid_rotation_deg = f64::from(cfg.rotation_deg);
        app.home_map.real_survey.coord_grid_is_geo = cfg.is_geo;
    }
}

/// True when a projected metre coordinate grid is active on the map (`KaTrenchDialogPlan.cpp:44`).
pub(crate) fn grid_available(app: &StrataAppState) -> bool {
    let rs = &app.home_map.real_survey;
    app.home_map.grid_enabled
        && !rs.coord_grid_is_geo
        && rs.coord_grid_step_m.is_finite()
        && rs.coord_grid_step_m > 0.0
}

/// Active coordinate-grid lock for L-shape 10%/2% plans (`KaTrenchDialogPlan.cpp:49-51,74`).
pub(crate) fn grid_lock(app: &StrataAppState) -> Option<Grid> {
    let l_shape = app.modals.trench_shape.arm_bend().is_some();
    let ratio_mode = app.modals.trench_auto_place && app.modals.trench_survey_kind_idx < 2;
    if !(grid_available(app) && app.modals.trench_grid_snap && ratio_mode && l_shape) {
        return None;
    }
    let rs = &app.home_map.real_survey;
    Some(Grid {
        origin_x: rs.coord_grid_origin[0],
        origin_y: rs.coord_grid_origin[1],
        rotation_deg: rs.coord_grid_rotation_deg,
        step: rs.coord_grid_step_m,
    })
}

/// Effective azimuth (`KaTrenchDialog.cpp:247-249`): grid lock > terrain upslope > manual spin.
pub(crate) fn effective_trench_azimuth(app: &StrataAppState) -> f64 {
    if let Some(grid) = grid_lock(app) {
        return grid.rotation_deg;
    }
    if app.modals.trench_slope_align {
        let aspect = super::slope_job::cached_or_dem_slope(app);
        if aspect.valid {
            return aspect.azimuth_deg;
        }
    }
    app.modals.trench_azimuth_deg
}

/// Deterministic millimetre-rounded layout signature (`TrenchLayerEdit.cpp:43-81`).
pub(crate) fn layout_signature(table: &SurveyFileTable) -> String {
    let mut rows = Vec::with_capacity(table.layer.features.len());
    for f in &table.layer.features {
        let mut row = f.attributes.get("name").cloned().unwrap_or_default();
        if let Ok(parts) = strata_storage::gpkg_wkt::wkt_to_parts(&f.wkt_geom) {
            for part in parts {
                if let WkbGeometry::Polygon(rings) = part {
                    for ring in rings {
                        for pt in ring {
                            row.push_str(&format!(
                                "|{},{}",
                                (pt[0] * 1000.0).round() as i64,
                                (pt[1] * 1000.0).round() as i64
                            ));
                        }
                    }
                }
            }
        }
        rows.push(row);
    }
    rows.sort();
    fnv1a_128_hex(&rows.join("\n"))
}

fn fnv1a_128_hex(text: &str) -> String {
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for b in text.as_bytes() {
        hash ^= u128::from(*b);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    format!("{hash:032x}")
}

fn cached_layout_signature(app: &StrataAppState, table: &SurveyFileTable) -> String {
    let snapshot = table.layer.snapshot();
    if let Ok(guard) = app.drawing.pdf.1.trench_sig_cache.try_borrow() {
        if let Some((_, sig)) = guard.as_ref().filter(|(s, _)| s.same_revision(&snapshot)) {
            return sig.clone();
        }
    }
    let sig = layout_signature(table);
    if let Ok(mut guard) = app.drawing.pdf.1.trench_sig_cache.try_borrow_mut() {
        *guard = Some((snapshot, sig.clone()));
    }
    sig
}

fn differs_from_placed(app: &StrataAppState, table: &SurveyFileTable) -> bool {
    let placed = &app.home_map.real_survey.placed_trench_signatures;
    if placed.is_empty() {
        return true;
    }
    let current = cached_layout_signature(app, table);
    !placed.iter().any(|sig| sig == &current)
}

/// Records the current `trial_trench` layout signature (keeps up to 8; `TrenchLayerEdit.cpp:83-91`).
pub(crate) fn remember_placed_layout(app: &mut StrataAppState) {
    let Some(i) = trench_index(app) else {
        return;
    };
    let current = cached_layout_signature(app, &app.survey_tables[i]);
    let placed = &mut app.home_map.real_survey.placed_trench_signatures;
    placed.retain(|sig| sig != &current);
    placed.insert(0, current);
    placed.truncate(PLACED_HISTORY);
}

/// True when `trial_trench` has unsaved edits differing from generated grids (`TrenchLayerEdit.cpp:97-99`).
pub(crate) fn has_unsaved_hand_edits(app: &StrataAppState, table: &SurveyFileTable) -> bool {
    table.baseline.as_slice() != table.layer.features.as_slice() && differs_from_placed(app, table)
}

/// True when `trial_trench` has existing trenches differing from generated grids (`TrenchLayerEdit.cpp:93-95`).
pub(crate) fn has_hand_adjustments(app: &StrataAppState, table: &SurveyFileTable) -> bool {
    !table.layer.features.is_empty() && differs_from_placed(app, table)
}

/// Confirmation dialog before replacing hand-adjusted trenches (`KaTrenchDialogPlan.cpp:199-214`).
pub(crate) fn render_trench_replace_ask(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(existing_count) = app.home_map.real_survey.trench_replace_ask.as_ref().map(|p| p.existing_count) else {
        return;
    };
    let pass = ctx.cumulative_pass_nr();
    let pass_id = egui::Id::unique("ka_trench_replace_ask_pass");
    let already_rendered = ctx.data_mut(|d| {
        let seen = d.get_temp::<u64>(pass_id) == Some(pass);
        if !seen {
            d.insert_temp(pass_id, pass);
        }
        seen
    });
    if already_rendered {
        return;
    }
    let (mut replace, mut keep) = (false, false);
    egui::Window::new("시굴격자")
        .id(egui::Id::unique("ka_trench_replace_ask"))
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(egui::RichText::new("이미 깔린 시굴격자를 새 격자로 바꿀까요?").strong());
            ui.add_space(4.0);
            ui.label(format!(
                "지금 격자(트렌치 {existing_count}개)는 손으로 옮기거나 지운 배치까지 새 배치로 바뀝니다.\n바꾼 뒤에도 Ctrl+Z로 지금 격자를 되살릴 수 있습니다."
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                replace = ui.button("새 격자로 바꾸기").clicked();
                keep = ui.button("그대로 두기").clicked();
            });
        });
    keep |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if replace {
        if let Some(pending) = app.home_map.real_survey.trench_replace_ask.take() {
            commit_cells_confirmed(app, &pending.cells, pending.area_m2, pending.target_pct);
        }
    } else if keep {
        app.home_map.real_survey.trench_replace_ask = None;
        app.show_status_message("기존 시굴격자를 그대로 두었습니다.");
    }
}
