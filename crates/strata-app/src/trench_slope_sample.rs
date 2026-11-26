//! Work-CRS survey-area bounding box transform and DEM/contour terrain sampling
//! (`target/cpp-ref/src/core/TrenchTerrain.cpp:24-74`).

use geo::BoundingRect;
use strata_geo::trench_plan::ElevSample;
#[cfg(test)]
use strata_geo::trench_plan::{upslope_aspect, SlopeAspect, DEFAULT_MIN_SLOPE_PCT};
use strata_paleo::terrain_edt_tpi::HGIS_NODATA_FLOAT;

use crate::app_state::StrataAppState;

use super::super::picked_area;

const TERRAIN_REACH_M: f64 = 30.0;
const MAX_DEM_SAMPLES: usize = 4000;

/// Transforms the active `survey_area` bounding box into `work_crs` and pads by `TERRAIN_REACH_M`.
/// Fail-Closed (`None`) when `survey_area.srs_id <= 0`, `work_epsg == 0`, or PROJ transform fails.
pub(in crate::trench_place) fn survey_area_work_bbox(app: &StrataAppState) -> Option<[f64; 4]> {
    let table = app.survey_tables.iter().find(|t| t.table == "survey_area")?;
    let work_epsg = app.work_crs.epsg_code();
    if table.srs_id <= 0 || work_epsg == 0 {
        return None;
    }
    let area_epsg = u32::try_from(table.srs_id).ok()?;
    let picked = picked_area(app);
    let area = picked.area?;
    let env = area.bounding_rect()?;
    let [min_x, min_y, max_x, max_y] = if area_epsg == work_epsg {
        [env.min().x, env.min().y, env.max().x, env.max().y]
    } else {
        let tr = strata_engine::Transformer::new(area_epsg, work_epsg).ok()?;
        let corners = [
            [env.min().x, env.min().y],
            [env.max().x, env.min().y],
            [env.max().x, env.max().y],
            [env.min().x, env.max().y],
        ];
        let carried = tr.transform_all(&corners).ok()?;
        let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) =
            (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in carried {
            if !p[0].is_finite() || !p[1].is_finite() {
                return None;
            }
            lo_x = lo_x.min(p[0]);
            lo_y = lo_y.min(p[1]);
            hi_x = hi_x.max(p[0]);
            hi_y = hi_y.max(p[1]);
        }
        [lo_x, lo_y, hi_x, hi_y]
    };
    Some([
        min_x - TERRAIN_REACH_M,
        min_y - TERRAIN_REACH_M,
        max_x + TERRAIN_REACH_M,
        max_y + TERRAIN_REACH_M,
    ])
}

/// Samples in-memory DEM (`home_map.dem_grid`, then loaded `ref_vectors` DEM) inside `work_crs` `bbox`.
pub(in crate::trench_place) fn sample_in_memory_dem(app: &StrataAppState, bbox: [f64; 4]) -> Vec<ElevSample> {
    let mut samples = sample_home_dem(app, bbox);
    if samples.len() < 3 {
        samples = sample_ref_dem(app, bbox);
    }
    samples
}

/// Computes actual terrain upslope aspect from `home_map.dem_grid`, loaded DEM `ref_vectors`,
/// or contour `elevation` lines (`TrenchTerrain.cpp:24-74`).
#[cfg(test)]
pub(crate) fn compute_trench_slope(app: &StrataAppState) -> SlopeAspect {
    let Some(bbox) = survey_area_work_bbox(app) else {
        return SlopeAspect::default();
    };
    let mut samples = sample_in_memory_dem(app, bbox);
    if samples.len() < 3 {
        let specs = app.ref_vectors.contour_line_specs();
        samples = crate::ref_vector::snap::scan_contour_specs(&specs, bbox, app.work_crs.epsg_code());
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
