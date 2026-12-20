//! Beveled closed-line strokes for egui polygons.
//!
//! In pinned `epaint-0.31.1/src/tessellator.rs:429-473`, `Shape::closed_line` routes through
//! `Path::add_line_loop` with hardcoded `const CUT_OFF_SHARP_CORNERS: bool = false;` (`:458`),
//! causing acute or backtracking polygon corners to extrude unbounded miter joins across the
//! viewport. By contrast, `Shape::line` (`Path::add_open_points`, `:383-427`, bevel/miter
//! `:404-418`) bevels corners sharper than 90 deg (`length_sq < 0.5`).
//!
//! However, `add_open_points` still divides `n0c / n0c.length_sq()` in `f32`, which can suffer
//! ULP cancellation (`NaN` or >10,000 px spikes) on tilted 180 deg or `>= 179.994 deg` hairpin
//! reversals. To eliminate both failure modes:
//! 1. Clean non-finite and sub-tolerance duplicate/closing vertices.
//! 2. Open the ring at the midpoint of its longest edge (falling back to the edge start vertex
//!    if `f32` ULP collapse makes `mid == a || mid == b`), so normal polygons emit a single open
//!    `Shape::line` with every real corner beveled and zero seam gap.
//! 3. Split at any hairpin corner where `d0.dot(d1) < -0.99` in `f64` (`>= ~171.89 deg` turn)
//!    into separate `Shape::line` runs (`Shape::Vec`). Every remaining interior corner satisfies
//!    `|(n0 + n1) / 2| >= sqrt((1 - 0.99) / 2) ~= 0.0707 >> f32::EPSILON`, guaranteeing finite
//!    normals `<= sqrt(2)` and strict vertex offset bounds:
//!    - Thick lines (`width > 0.9 * feathering`, `:1067-1199`): `outer_rad = 0.5 * (width + feathering)`,
//!      bounded by `max(sqrt(2) * outer_rad, hypot(outer_rad, feathering))`.
//!    - Thin lines (`width <= 0.9 * feathering`, `:1009-1055`): `outer_rad = feathering` (no caps),
//!      bounded by `sqrt(2) * feathering`.

use eframe::egui::{self, Pos2, Stroke};

/// Default minimum segment length in screen pixels for GIS polygon outlines.
const DEFAULT_MIN_SEG_PX: f32 = 0.5;

/// Cosine threshold (`f64`) below which a corner is split into separate open polyline runs.
const HAIRPIN_DOT_LIMIT: f64 = -0.99;

fn dist_sq_f64(a: Pos2, b: Pos2) -> f64 {
    let dx = f64::from(b.x) - f64::from(a.x);
    let dy = f64::from(b.y) - f64::from(a.y);
    dx * dx + dy * dy
}

fn unit_dir_f64(a: Pos2, b: Pos2) -> Option<[f64; 2]> {
    let dx = f64::from(b.x) - f64::from(a.x);
    let dy = f64::from(b.y) - f64::from(a.y);
    let len = dx.hypot(dy);
    if len > 0.0 && len.is_finite() {
        Some([dx / len, dy / len])
    } else {
        None
    }
}

/// Builds a closed polygon outline in screen-point coordinates using `0.5 px` vertex deduping.
pub(crate) fn beveled_closed_line(pts: &[Pos2], stroke: Stroke) -> egui::Shape {
    beveled_closed_line_tol(pts, stroke, DEFAULT_MIN_SEG_PX)
}

/// Builds a closed polygon outline in screen-point coordinates with a caller-specified minimum
/// segment length `min_seg_px` (e.g. `0.5` for GIS polygons, `1e-3` for small rounded SVG arcs).
pub(crate) fn beveled_closed_line_tol(
    pts: &[Pos2],
    stroke: Stroke,
    min_seg_px: f32,
) -> egui::Shape {
    if !stroke.width.is_finite() || stroke.width <= 0.0 {
        return egui::Shape::Noop;
    }

    let min_sq = if min_seg_px.is_finite() && min_seg_px > 0.0 {
        let t = f64::from(min_seg_px);
        t * t
    } else {
        0.0
    };
    let is_too_close = |a: Pos2, b: Pos2| {
        let d2 = dist_sq_f64(a, b);
        d2 == 0.0 || d2 < min_sq
    };

    let mut clean: Vec<Pos2> = Vec::with_capacity(pts.len());
    for &p in pts {
        if !p.is_finite() {
            continue;
        }
        if clean.last().is_some_and(|&last| is_too_close(last, p)) {
            continue;
        }
        clean.push(p);
    }

    while clean.len() >= 2 && is_too_close(clean[0], clean[clean.len() - 1]) {
        clean.pop();
    }

    match clean.len() {
        0 | 1 => egui::Shape::Noop,
        2 => egui::Shape::line(clean, stroke),
        n => {
            let mut best_edge = 0usize;
            let mut best_len_sq = -1.0_f64;
            for i in 0..n {
                let d2 = dist_sq_f64(clean[i], clean[(i + 1) % n]);
                if d2 > best_len_sq {
                    best_len_sq = d2;
                    best_edge = i;
                }
            }

            let a = clean[best_edge];
            let b = clean[(best_edge + 1) % n];
            let mid = Pos2::new(
                (0.5 * (f64::from(a.x) + f64::from(b.x))) as f32,
                (0.5 * (f64::from(a.y) + f64::from(b.y))) as f32,
            );

            let mid_valid = mid.is_finite()
                && mid != a
                && mid != b
                && match (unit_dir_f64(a, mid), unit_dir_f64(mid, b)) {
                    (Some(d0), Some(d1)) => d0[0] * d1[0] + d0[1] * d1[1] > 0.999,
                    _ => false,
                };

            let mut ring = Vec::with_capacity(n + 2);
            if mid_valid {
                ring.push(mid);
                for offset in 1..=n {
                    ring.push(clean[(best_edge + offset) % n]);
                }
                ring.push(mid);
            } else {
                // Fallback when f32 ULP spacing collapses or skews the midpoint.
                for offset in 0..=n {
                    ring.push(clean[(best_edge + offset) % n]);
                }
            }

            split_hairpin_runs(&ring, stroke)
        }
    }
}

fn split_hairpin_runs(ring: &[Pos2], stroke: Stroke) -> egui::Shape {
    let mut runs: Vec<Vec<Pos2>> = Vec::new();
    let mut cur: Vec<Pos2> = Vec::with_capacity(ring.len());
    cur.push(ring[0]);
    cur.push(ring[1]);

    for i in 1..ring.len() - 1 {
        let p_prev = ring[i - 1];
        let p_curr = ring[i];
        let p_next = ring[i + 1];
        let is_hairpin = match (unit_dir_f64(p_prev, p_curr), unit_dir_f64(p_curr, p_next)) {
            (Some(d0), Some(d1)) => d0[0] * d1[0] + d0[1] * d1[1] < HAIRPIN_DOT_LIMIT,
            _ => true,
        };
        if is_hairpin {
            runs.push(cur);
            cur = Vec::with_capacity(ring.len() - i);
            cur.push(p_curr);
        }
        cur.push(p_next);
    }
    runs.push(cur);

    if runs.len() == 1 {
        egui::Shape::line(runs.swap_remove(0), stroke)
    } else {
        egui::Shape::Vec(
            runs.into_iter()
                .map(|run| egui::Shape::line(run, stroke))
                .collect(),
        )
    }
}

#[cfg(test)]
#[path = "beveled_stroke_tests.rs"]
mod tests;
