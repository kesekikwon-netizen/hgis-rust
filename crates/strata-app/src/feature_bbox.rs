//! Zero-allocation WKT bounding-box pre-filter and per-table `FeatureSnapshot` cache for
//! `pick_at_work_xy` and `select_in_box` (PERF-16(1)).
//!
//! Soundness invariant: linear OGC WKT geometries (`POINT`, `LINESTRING`, `POLYGON`, `MULTI*`,
//! `GEOMETRYCOLLECTION`) lie inside the axis-aligned bounding box of their vertices. Curved,
//! empty, non-finite, or unrecognized WKT returns `FeatureBbox::Unknown` so it is never skipped.

use std::cell::RefCell;
use std::collections::BTreeMap;

use strata_storage::edit_buffer::{FeatureRecord, FeatureSnapshot};
use strata_storage::survey_gpkg_read::SurveyFileTable;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FeatureBbox {
    Empty,
    Bounds([f64; 4]),
    Unknown,
}

#[derive(Debug)]
struct CachedTableBboxes {
    snapshot: FeatureSnapshot,
    table_bbox: Option<[f64; 4]>,
    has_unknown: bool,
    features: Vec<FeatureBbox>,
}

/// Per-table feature bounding-box cache invalidated automatically by `FeatureSnapshot::same_revision`.
#[derive(Debug, Default)]
pub(crate) struct FeatureBboxCache {
    tables: RefCell<BTreeMap<String, CachedTableBboxes>>,
}

impl Clone for FeatureBboxCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

fn is_linear_wkt_keyword(token: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "POINT",
        "LINESTRING",
        "POLYGON",
        "MULTIPOINT",
        "MULTILINESTRING",
        "MULTIPOLYGON",
        "GEOMETRYCOLLECTION",
        "EMPTY",
        "Z",
        "M",
        "ZM",
    ];
    KEYWORDS.iter().any(|kw| token.eq_ignore_ascii_case(kw))
}

/// Computes the 2D XY bounding box of a linear WKT string without heap allocation.
/// Returns `FeatureBbox::Unknown` for curved, empty, malformed, or non-finite geometries.
#[must_use]
pub(crate) fn wkt_bbox(wkt: &str) -> FeatureBbox {
    let trimmed = wkt.trim();
    if trimmed.is_empty() {
        return FeatureBbox::Empty;
    }
    let body_src = match trimmed.find(';') {
        Some(semi) if trimmed.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("SRID=")) => {
            trimmed[semi + 1..].trim_start()
        }
        _ => trimmed,
    };
    let Some(open) = body_src.find('(') else {
        return FeatureBbox::Unknown;
    };
    let header = body_src[..open].trim();
    let mut header_tokens = header.split_ascii_whitespace();
    let Some(first_kw) = header_tokens.next() else {
        return FeatureBbox::Unknown;
    };
    if !is_linear_wkt_keyword(first_kw) || !header_tokens.all(is_linear_wkt_keyword) {
        return FeatureBbox::Unknown;
    }
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for chunk in body_src[open..].split(['(', ')', ',']) {
        let part = chunk.trim();
        if part.is_empty() {
            continue;
        }
        let mut it = part.split_ascii_whitespace();
        let Some(t0) = it.next() else { continue };
        if is_linear_wkt_keyword(t0) {
            if !it.all(is_linear_wkt_keyword) {
                return FeatureBbox::Unknown;
            }
            continue;
        }
        let Ok(x) = t0.parse::<f64>() else { return FeatureBbox::Unknown };
        let Some(t1) = it.next() else { return FeatureBbox::Unknown };
        let Ok(y) = t1.parse::<f64>() else { return FeatureBbox::Unknown };
        if !x.is_finite() || !y.is_finite() {
            return FeatureBbox::Unknown;
        }
        let mut extra = 0usize;
        for tk in it {
            extra += 1;
            if extra > 2 || !tk.parse::<f64>().is_ok_and(f64::is_finite) {
                return FeatureBbox::Unknown;
            }
        }
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    if b[0] <= b[2] && b[1] <= b[3] {
        FeatureBbox::Bounds(b)
    } else {
        FeatureBbox::Unknown
    }
}

#[must_use]
pub(crate) fn bbox_intersects(b: [f64; 4], min: [f64; 2], max: [f64; 2]) -> bool {
    b[2] >= min[0] && b[0] <= max[0] && b[3] >= min[1] && b[1] <= max[1]
}

/// Expands a point query `[x, y]` by tolerance `tol` plus a small IEEE-754 safety margin so
/// features right on the tolerance boundary are never falsely excluded.
#[must_use]
pub(crate) fn point_tol_bounds(xy: [f64; 2], tol: f64) -> ([f64; 2], [f64; 2]) {
    let pad = tol + 1e-9 * tol.abs().max(1.0);
    ([xy[0] - pad, xy[1] - pad], [xy[0] + pad, xy[1] + pad])
}

fn build_table_cache(snapshot: FeatureSnapshot) -> CachedTableBboxes {
    let mut table_bbox: Option<[f64; 4]> = None;
    let mut has_unknown = false;
    let mut features = Vec::with_capacity(snapshot.records().len());
    for rec in snapshot.records() {
        let fb = wkt_bbox(&rec.wkt_geom);
        match fb {
            FeatureBbox::Bounds(b) => {
                table_bbox = Some(match table_bbox {
                    Some(t) => [t[0].min(b[0]), t[1].min(b[1]), t[2].max(b[2]), t[3].max(b[3])],
                    None => b,
                });
            }
            FeatureBbox::Unknown => has_unknown = true,
            FeatureBbox::Empty => {}
        }
        features.push(fb);
    }
    CachedTableBboxes { snapshot, table_bbox, has_unknown, features }
}

fn scan_uncached(records: &[FeatureRecord], min: [f64; 2], max: [f64; 2]) -> Vec<usize> {
    records
        .iter()
        .enumerate()
        .filter_map(|(i, rec)| match wkt_bbox(&rec.wkt_geom) {
            FeatureBbox::Empty => None,
            FeatureBbox::Bounds(b) if !bbox_intersects(b, min, max) => None,
            FeatureBbox::Bounds(_) | FeatureBbox::Unknown => Some(i),
        })
        .collect()
}

impl FeatureBboxCache {
    /// Returns indices of features in `table` whose bounding box intersects `[min, max]`
    /// (plus any `Unknown` WKT features that must fall through to exact geometry tests).
    pub(crate) fn candidate_indices(
        &self,
        table: &SurveyFileTable,
        min: [f64; 2],
        max: [f64; 2],
    ) -> Vec<usize> {
        if !(min[0].is_finite() && min[1].is_finite() && max[0].is_finite() && max[1].is_finite()) {
            return (0..table.layer.features.len()).collect();
        }
        let Ok(mut map) = self.tables.try_borrow_mut() else {
            return scan_uncached(&table.layer.features, min, max);
        };
        let snapshot = table.layer.snapshot();
        let needs_rebuild = map.get(&table.table).is_none_or(|c| !c.snapshot.same_revision(&snapshot));
        if needs_rebuild {
            if map.len() >= 64 && !map.contains_key(&table.table) {
                map.clear();
            }
            map.insert(table.table.clone(), build_table_cache(snapshot));
        }
        let Some(cached) = map.get(&table.table) else {
            return scan_uncached(&table.layer.features, min, max);
        };
        if !cached.has_unknown {
            let Some(tb) = cached.table_bbox else { return Vec::new() };
            if !bbox_intersects(tb, min, max) {
                return Vec::new();
            }
        }
        cached
            .features
            .iter()
            .enumerate()
            .filter_map(|(i, fb)| match fb {
                FeatureBbox::Empty => None,
                FeatureBbox::Bounds(b) if !bbox_intersects(*b, min, max) => None,
                FeatureBbox::Bounds(_) | FeatureBbox::Unknown => Some(i),
            })
            .collect()
    }
}
