//! Cached, non-blocking terrain upslope calculation for 「시굴격자 속성」
//! (`AGENTS.md`: nothing waits on the UI thread; `TrenchTerrain.cpp:24-74`).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use eframe::egui;
use strata_geo::trench_plan::{upslope_aspect, SlopeAspect, DEFAULT_MIN_SLOPE_PCT};

use crate::app_state::StrataAppState;
use crate::ref_vector::snap::scan_contour_specs;

use super::{guard, selected_survey_fids};

#[derive(Clone)]
struct SlopeInFlight {
    stamp: u64,
    rx: Arc<Mutex<Receiver<(u64, SlopeAspect)>>>,
}

impl std::fmt::Debug for SlopeInFlight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlopeInFlight").field("stamp", &self.stamp).finish_non_exhaustive()
    }
}

/// Per-survey terrain upslope cache + single in-flight background contour worker slot.
#[derive(Debug, Clone, Default)]
pub(crate) struct TrenchSlopeCache {
    cached: Option<(u64, SlopeAspect)>,
    in_flight: Option<SlopeInFlight>,
    contour_scans: Arc<AtomicUsize>,
}

impl TrenchSlopeCache {
    #[cfg(test)]
    pub(crate) fn contour_scan_count(&self) -> usize {
        self.contour_scans.load(Ordering::Relaxed)
    }
}

/// Pure in-memory cache key covering `(survey_area_stamp, work_crs, dem_stamp, ref_layers_stamp)`.
pub(crate) fn slope_stamp(app: &StrataAppState) -> u64 {
    let mut h = DefaultHasher::new();
    app.work_crs.epsg_code().hash(&mut h);
    if let Some(t) = app.survey_tables.iter().find(|t| t.table == "survey_area") {
        t.srs_id.hash(&mut h);
        for f in &t.layer.features {
            f.fid.hash(&mut h);
            f.wkt_geom.hash(&mut h);
        }
    }
    selected_survey_fids(app).hash(&mut h);
    if let Some((tf, heights)) = &app.home_map.dem_grid {
        true.hash(&mut h);
        tf.width.hash(&mut h);
        tf.height.hash(&mut h);
        tf.origin_x.to_bits().hash(&mut h);
        tf.origin_y.to_bits().hash(&mut h);
        tf.cell_size.to_bits().hash(&mut h);
        heights.len().hash(&mut h);
        let step = (heights.len() / 64).max(1);
        for v in heights.iter().step_by(step) {
            v.to_bits().hash(&mut h);
        }
    } else {
        false.hash(&mut h);
    }
    if let Some(grid) = app.ref_vectors.elevation_grid(crate::topo_download::dem::DEM_KEY) {
        true.hash(&mut h);
        grid.width.hash(&mut h);
        grid.height.hash(&mut h);
        grid.left.to_bits().hash(&mut h);
        grid.top.to_bits().hash(&mut h);
        grid.cell.to_bits().hash(&mut h);
        Arc::as_ptr(&grid).hash(&mut h);
    } else {
        false.hash(&mut h);
    }
    for spec in app.ref_vectors.contour_line_specs() {
        spec.hash(&mut h);
    }
    h.finish()
}

/// Polls any completed background contour scan, serves cached results on matching stamp,
/// computes in-memory DEM immediately, or spawns a single background contour scan without blocking UI.
pub(crate) fn poll_trench_slope(app: &mut StrataAppState, ctx: Option<&egui::Context>) -> SlopeAspect {
    let stamp = slope_stamp(app);
    if let Some(job) = app.home_map.real_survey.trench_slope_cache.in_flight.clone() {
        let recv = job
            .rx
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .try_recv();
        match recv {
            Ok((done_stamp, aspect)) => {
                app.home_map.real_survey.trench_slope_cache.in_flight = None;
                app.home_map.real_survey.trench_slope_cache.cached = Some((done_stamp, aspect));
            }
            Err(TryRecvError::Disconnected) => {
                app.home_map.real_survey.trench_slope_cache.in_flight = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }
    if let Some((_, aspect)) = app
        .home_map
        .real_survey
        .trench_slope_cache
        .cached
        .filter(|(s, _)| *s == stamp)
    {
        return aspect;
    }
    let Some(bbox) = guard::survey_area_work_bbox(app) else {
        let empty = SlopeAspect::default();
        app.home_map.real_survey.trench_slope_cache.in_flight = None;
        app.home_map.real_survey.trench_slope_cache.cached = Some((stamp, empty));
        return empty;
    };
    let dem_samples = guard::sample_in_memory_dem(app, bbox);
    if dem_samples.len() >= 3 {
        let aspect = upslope_aspect(&dem_samples, DEFAULT_MIN_SLOPE_PCT);
        app.home_map.real_survey.trench_slope_cache.in_flight = None;
        app.home_map.real_survey.trench_slope_cache.cached = Some((stamp, aspect));
        return aspect;
    }
    let specs = app.ref_vectors.contour_line_specs();
    if specs.is_empty() {
        let empty = SlopeAspect::default();
        app.home_map.real_survey.trench_slope_cache.in_flight = None;
        app.home_map.real_survey.trench_slope_cache.cached = Some((stamp, empty));
        return empty;
    }
    let already_running = app
        .home_map
        .real_survey
        .trench_slope_cache
        .in_flight
        .as_ref()
        .is_some_and(|job| job.stamp == stamp);
    if !already_running {
        let work_epsg = app.work_crs.epsg_code();
        let wake = ctx.cloned();
        let (tx, rx) = mpsc::channel();
        app.home_map.real_survey.trench_slope_cache.contour_scans.fetch_add(1, Ordering::Relaxed);
        std::thread::spawn(move || {
            let samples = scan_contour_specs(&specs, bbox, work_epsg);
            let aspect = upslope_aspect(&samples, DEFAULT_MIN_SLOPE_PCT);
            let _ = tx.send((stamp, aspect));
            if let Some(c) = wake {
                c.request_repaint();
            }
        });
        app.home_map.real_survey.trench_slope_cache.in_flight = Some(SlopeInFlight {
            stamp,
            rx: Arc::new(Mutex::new(rx)),
        });
    }
    SlopeAspect::default()
}

/// Non-blocking slope read for `effective_trench_azimuth`: uses cache if fresh, else in-memory DEM only.
pub(crate) fn cached_or_dem_slope(app: &StrataAppState) -> SlopeAspect {
    let stamp = slope_stamp(app);
    if let Some((_, aspect)) = app
        .home_map
        .real_survey
        .trench_slope_cache
        .cached
        .filter(|(s, _)| *s == stamp)
    {
        return aspect;
    }
    let Some(bbox) = guard::survey_area_work_bbox(app) else {
        return SlopeAspect::default();
    };
    let dem_samples = guard::sample_in_memory_dem(app, bbox);
    if dem_samples.len() >= 3 {
        upslope_aspect(&dem_samples, DEFAULT_MIN_SLOPE_PCT)
    } else {
        SlopeAspect::default()
    }
}
