//! Beveled closed-line strokes for egui polygons.
//!
//! In pinned `epaint-0.31.1/src/tessellator.rs:456`, `Shape::closed_line` routes through
//! `Path::add_line_loop` with hardcoded `const CUT_OFF_SHARP_CORNERS: bool = false;`, so acute or
//! backtracking polygon corners extrude unbounded miter joins (`normal / length_sq`) across the
//! viewport. By contrast, `Shape::line` (`Path::add_open_points`,
//! `epaint-0.31.1/src/tessellator.rs:405-420`) automatically bevels corners sharper than 90 deg
//! (`length_sq < 0.5`) to `<= 2.0 * half_width`.
//!
//! Splitting the closing edge at its collinear midpoint `[mid, p0, ..., p_{n-1}, mid]` and
//! emitting an open `Shape::line` lets every real polygon corner (including `p0` and `p_{n-1}`)
//! pass through `add_open_points`'s bevel join with zero seam gap and zero miter explosion.

use eframe::egui::{self, Pos2, Stroke};

/// Squared minimum distance between consecutive screen vertices (`0.5 px` squared).
const MIN_SEG_LEN_SQ: f32 = 0.25;

/// Builds a closed polygon outline in screen-point coordinates using `Shape::line` so sharp
/// corners are beveled instead of miter-extruded (`epaint-0.31.1/src/tessellator.rs:405-420,456`).
pub(crate) fn beveled_closed_line(pts: &[Pos2], stroke: Stroke) -> egui::Shape {
    if !stroke.width.is_finite() || stroke.width <= 0.0 {
        return egui::Shape::Noop;
    }

    let mut clean: Vec<Pos2> = Vec::with_capacity(pts.len());
    for &p in pts {
        if !p.is_finite() {
            continue;
        }
        if clean.last().is_some_and(|last| last.distance_sq(p) < MIN_SEG_LEN_SQ) {
            continue;
        }
        clean.push(p);
    }

    while clean.len() >= 2 && clean[0].distance_sq(clean[clean.len() - 1]) < MIN_SEG_LEN_SQ {
        clean.pop();
    }

    match clean.len() {
        0 | 1 => egui::Shape::Noop,
        2 => egui::Shape::line(clean, stroke),
        _ => {
            let mid = clean[0].lerp(clean[clean.len() - 1], 0.5);
            let mut ring = Vec::with_capacity(clean.len() + 2);
            ring.push(mid);
            ring.extend_from_slice(&clean);
            ring.push(mid);
            egui::Shape::line(ring, stroke)
        }
    }
}

#[cfg(test)]
#[path = "beveled_stroke_tests.rs"]
mod tests;
