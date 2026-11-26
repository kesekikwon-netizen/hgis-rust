//! Terrain slope sampling, coordinate-grid lock, and hand-edit overwrite protection for `trial_trench`
//! (`target/cpp-ref/src/core/TrenchTerrain.cpp:24-74`, `TrenchLayerEdit.cpp:30-100,194-207`,
//! `KaTrenchDialogPlan.cpp:43-51,199-214`).

use eframe::egui;
use geo::BoundingRect;
use strata_geo::trench_grid_snap::Grid;
use strata_geo::trench_plan::{upslope_aspect, ElevSample, SlopeAspect, DEFAULT_MIN_SLOPE_PCT};
use strata_paleo::terrain_edt_tpi::HGIS_NODATA_FLOAT;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_storage::wkb_codec::WkbGeometry;

use crate::app_state::StrataAppState;
use crate::gui_tab_map::ShellGridConfig;

use super::{commit_cells_confirmed, picked_area, trench_index};

/// Standard L-shape arm length (15 m) and trench width (2 m) (`KaTrenchDialog.cpp:253-255`).
pub(crate) const L_ARM_M: f64 = 15.0;
pub(crate) const TRENCH_WIDTH_M: f64 = 2.0;

const PLACED_HISTORY: usize = 8;
const TERRAIN_REACH_M: f64 = 30.0;
const MAX_DEM_SAMPLES: usize = 4000;

/// Syncs projected coordinate-grid settings from egui temp state when the dialog renders.
pub(crate) fn sync_coord_grid_from_ctx(app: &mut StrataAppState, ctx: &egui::Context) {
    let maybe_cfg = ctx.data(|d| d.get_temp::<ShellGridConfig>(egui::Id::new("ka_shell_grid_cfg")));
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

/// Computes actual terrain upslope aspect from `home_map.dem_grid`, loaded DEM `ref_vectors`,
/// or contour `elevation` lines (`TrenchTerrain.cpp:24-74`).
pub(crate) fn compute_trench_slope(app: &StrataAppState) -> SlopeAspect {
    let picked = picked_area(app);
    let Some(area) = picked.area else {
        return SlopeAspect::default();
    };
    let Some(env) = area.bounding_rect() else {
        return SlopeAspect::default();
    };
    let bbox = [
        env.min().x - TERRAIN_REACH_M,
        env.min().y - TERRAIN_REACH_M,
        env.max().x + TERRAIN_REACH_M,
        env.max().y + TERRAIN_REACH_M,
    ];
    let mut samples = sample_home_dem(app, bbox);
    if samples.len() < 3 {
        samples = sample_ref_dem(app, bbox);
    }
    if samples.len() < 3 {
        samples = app.ref_vectors.contour_elevation_samples(bbox);
    }
    upslope_aspect(&samples, DEFAULT_MIN_SLOPE_PCT)
}

fn sample_home_dem(app: &StrataAppState, bbox: [f64; 4]) -> Vec<ElevSample> {
    let Some((tf, heights)) = &app.home_map.dem_grid else {
        return Vec::new();
    };
    if tf.width == 0 || tf.height == 0 || tf.cell_size <= 0.0 || heights.len() < tf.width * tf.height {
        return Vec::new();
    }
    let c0 = (((bbox[0] - tf.origin_x) / tf.cell_size).floor().max(0.0) as usize).min(tf.width);
    let c1 = (((bbox[2] - tf.origin_x) / tf.cell_size).ceil().max(0.0) as usize).min(tf.width);
    let r0 = (((tf.origin_y - bbox[3]) / tf.cell_size).floor().max(0.0) as usize).min(tf.height);
    let r1 = (((tf.origin_y - bbox[1]) / tf.cell_size).ceil().max(0.0) as usize).min(tf.height);
    if c0 >= c1 || r0 >= r1 {
        return Vec::new();
    }
    let total = (r1 - r0) * (c1 - c0);
    let stride = ((total as f64 / MAX_DEM_SAMPLES as f64).sqrt().ceil() as usize).max(1);
    let mut out = Vec::new();
    let mut r = r0;
    while r < r1 {
        let mut c = c0;
        while c < c1 {
            let z = heights[r * tf.width + c];
            if z.is_finite() && (z - HGIS_NODATA_FLOAT).abs() > 1e-3 && z > -9000.0 {
                let [x, y] = tf.pixel_to_world(r, c);
                out.push(ElevSample { x, y, z });
            }
            c += stride;
        }
        r += stride;
    }
    out
}

fn sample_ref_dem(app: &StrataAppState, bbox: [f64; 4]) -> Vec<ElevSample> {
    let Some(grid) = app.ref_vectors.elevation_grid(crate::topo_download::dem::DEM_KEY) else {
        return Vec::new();
    };
    if grid.width == 0 || grid.height == 0 || grid.cell <= 0.0 || grid.heights.len() < grid.width * grid.height {
        return Vec::new();
    }
    let c0 = (((bbox[0] - grid.left) / grid.cell).floor().max(0.0) as usize).min(grid.width);
    let c1 = (((bbox[2] - grid.left) / grid.cell).ceil().max(0.0) as usize).min(grid.width);
    let r0 = (((grid.top - bbox[3]) / grid.cell).floor().max(0.0) as usize).min(grid.height);
    let r1 = (((grid.top - bbox[1]) / grid.cell).ceil().max(0.0) as usize).min(grid.height);
    if c0 >= c1 || r0 >= r1 {
        return Vec::new();
    }
    let total = (r1 - r0) * (c1 - c0);
    let stride = ((total as f64 / MAX_DEM_SAMPLES as f64).sqrt().ceil() as usize).max(1);
    let mut out = Vec::new();
    let mut r = r0;
    while r < r1 {
        let mut c = c0;
        while c < c1 {
            let z = f64::from(grid.heights[r * grid.width + c]);
            if z.is_finite() && (z - HGIS_NODATA_FLOAT).abs() > 1e-3 && z > -9000.0 {
                let x = grid.left + (c as f64 + 0.5) * grid.cell;
                let y = grid.top - (r as f64 + 0.5) * grid.cell;
                out.push(ElevSample { x, y, z });
            }
            c += stride;
        }
        r += stride;
    }
    out
}

/// Effective azimuth (`KaTrenchDialog.cpp:247-249`): grid lock > terrain upslope > manual spin.
pub(crate) fn effective_trench_azimuth(app: &StrataAppState) -> f64 {
    if let Some(grid) = grid_lock(app) {
        return grid.rotation_deg;
    }
    if app.modals.trench_slope_align {
        let aspect = compute_trench_slope(app);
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

fn differs_from_placed(app: &StrataAppState, table: &SurveyFileTable) -> bool {
    let placed = &app.home_map.real_survey.placed_trench_signatures;
    placed.is_empty() || !placed.iter().any(|sig| sig == &layout_signature(table))
}

/// Records the current `trial_trench` layout signature (keeps up to 8; `TrenchLayerEdit.cpp:83-91`).
pub(crate) fn remember_placed_layout(app: &mut StrataAppState) {
    let Some(i) = trench_index(app) else {
        return;
    };
    let current = layout_signature(&app.survey_tables[i]);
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
    let (mut replace, mut keep) = (false, false);
    egui::Window::new("시굴격자")
        .id(egui::Id::new("ka_trench_replace_ask"))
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
            keep |= ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
    if replace {
        if let Some(pending) = app.home_map.real_survey.trench_replace_ask.take() {
            commit_cells_confirmed(app, &pending.cells, pending.area_m2, pending.target_pct);
        }
    } else if keep {
        app.home_map.real_survey.trench_replace_ask = None;
        app.show_status_message("기존 시굴격자를 그대로 두었습니다.");
    }
}
