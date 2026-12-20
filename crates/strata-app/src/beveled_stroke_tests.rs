//! Unit tests for `beveled_closed_line` and `beveled_closed_line_tol`.
//!
//! Tight bound derivation (`epaint-0.31.1/src/tessellator.rs:383-427,1009-1199`) at
//! `pixels_per_point = 1.0` (`feathering = 1.0`):
//! - Hairpin splitting guarantees every interior corner has `d0.dot(d1) >= -0.99`, so
//!   `|normal| >= sqrt((1 - 0.99) / 2) ~= 0.0707 >> f32::EPSILON` and every vertex normal in
//!   `add_open_points` (`:404-418`) has magnitude `<= sqrt(2)`.
//! - Thick anti-aliased line (`width > 0.9 * feathering`, `:1067-1199`):
//!   `outer_rad = 0.5 * (width + feathering)`, open end caps extrude `hypot(outer_rad, feathering)`.
//!   Worst-case vertex offset from the polygon bbox is `max(sqrt(2) * outer_rad, hypot(outer_rad, feathering))`.
//! - Thin anti-aliased line (`width <= 0.9 * feathering`, `:1009-1055`):
//!   `outer_rad = feathering` with no end caps; worst-case vertex offset is `sqrt(2) * feathering`.

use eframe::egui::{
    epaint::{Mesh, TessellationOptions, Tessellator},
    Color32, Pos2, Rect, Shape, Stroke,
};

use super::{beveled_closed_line, beveled_closed_line_tol};

fn tessellate(shape: Shape) -> Mesh {
    let mut tess = Tessellator::new(1.0, TessellationOptions::default(), [1, 1], Vec::new());
    let mut mesh = Mesh::default();
    tess.tessellate_shape(shape, &mut mesh);
    mesh
}

fn polygon_bbox(pts: &[Pos2]) -> Rect {
    let mut bbox = Rect::NOTHING;
    for &p in pts {
        if p.is_finite() {
            bbox.extend_with(p);
        }
    }
    bbox
}

fn max_outside_margin(mesh: &Mesh, bbox: Rect) -> f32 {
    let mut worst = 0.0_f32;
    for v in &mesh.vertices {
        let dx = (bbox.min.x - v.pos.x).max(v.pos.x - bbox.max.x).max(0.0);
        let dy = (bbox.min.y - v.pos.y).max(v.pos.y - bbox.max.y).max(0.0);
        worst = worst.max(dx.hypot(dy));
    }
    worst
}

/// Tight vertex offset upper bound (px) for `pixels_per_point = 1.0` (`feathering = 1.0`)
/// plus `1e-2 px` slack for `f32` rounding.
fn tight_bound_margin(stroke_width: f32) -> f32 {
    let feathering = 1.0_f32;
    let slack = 1e-2_f32;
    if stroke_width <= 0.9 * feathering {
        std::f32::consts::SQRT_2 * feathering + slack
    } else {
        let outer_rad = 0.5 * (stroke_width + feathering);
        (std::f32::consts::SQRT_2 * outer_rad).max(outer_rad.hypot(feathering)) + slack
    }
}

/// 100x40 px polygon with a 179.9 deg backtracking turn (0.1 deg interior angle) at `pts[1]`.
fn acute_polygon() -> [Pos2; 4] {
    let angle_rad = 0.1_f32.to_radians();
    let p0 = Pos2::new(100.0, 100.0);
    let p1 = Pos2::new(200.0, 100.0);
    let back_len = 95.0_f32;
    let p2 = Pos2::new(p1.x - back_len * angle_rad.cos(), p1.y + back_len * angle_rad.sin());
    let p3 = Pos2::new(100.0, 140.0);
    [p0, p1, p2, p3]
}

fn assert_bounded_non_empty(mesh: &Mesh, bbox: Rect, stroke_width: f32) {
    assert!(!mesh.indices.is_empty(), "expected non-empty tessellated triangles");
    assert_eq!(mesh.indices.len() % 3, 0, "mesh indices must form triangles");
    let margin = tight_bound_margin(stroke_width);
    let limit = bbox.expand(margin);
    for v in &mesh.vertices {
        assert!(v.pos.is_finite(), "non-finite vertex in mesh: {:?}", v.pos);
        assert!(
            limit.contains(v.pos),
            "vertex {:?} escaped tight bbox {:?} (margin {:.3} px > bound {:.3} px)",
            v.pos,
            limit,
            max_outside_margin(mesh, bbox),
            margin
        );
    }
}

#[test]
fn interior_acute_corner_is_beveled_within_bbox() {
    let poly = acute_polygon();
    let stroke = Stroke::new(4.0, Color32::RED);
    let bbox = polygon_bbox(&poly);

    // Reproduce epaint `add_line_loop` (`CUT_OFF_SHARP_CORNERS = false`) miter explosion.
    let buggy = tessellate(Shape::closed_line(poly.to_vec(), stroke));
    assert!(
        max_outside_margin(&buggy, bbox) > 500.0,
        "expected Shape::closed_line to spike far outside bbox"
    );

    let fixed = tessellate(beveled_closed_line(&poly, stroke));
    assert_bounded_non_empty(&fixed, bbox, stroke.width);

    // A 150 deg acute turn (`dot = -0.866 >= -0.99`) stays a single open PathShape and bevels cleanly.
    let angle = 30.0_f32.to_radians();
    let non_hairpin = [
        Pos2::new(100.0, 100.0),
        Pos2::new(200.0, 100.0),
        Pos2::new(200.0 - 80.0 * angle.cos(), 100.0 + 80.0 * angle.sin()),
        Pos2::new(100.0, 160.0),
    ];
    let shape = beveled_closed_line(&non_hairpin, stroke);
    assert!(
        matches!(&shape, Shape::Path(p) if !p.closed && p.points.len() == 6 && p.points.first() == p.points.last()),
        "normal/150-deg polygon must emit a single midpoint-closed open PathShape"
    );
    assert_bounded_non_empty(&tessellate(shape), polygon_bbox(&non_hairpin), stroke.width);
}

#[test]
fn vertex_zero_and_last_vertex_acute_corners_are_beveled_within_bbox() {
    let [p0, p1, p2, p3] = acute_polygon();
    let stroke = Stroke::new(4.0, Color32::BLUE);

    // Rotate the 179.9 deg corner to vertex 0 and to vertex n-1.
    for poly in [[p1, p2, p3, p0], [p2, p3, p0, p1]] {
        let bbox = polygon_bbox(&poly);
        let buggy = tessellate(Shape::closed_line(poly.to_vec(), stroke));
        assert!(
            max_outside_margin(&buggy, bbox) > 500.0,
            "expected Shape::closed_line to spike on rotated acute corner"
        );
        let fixed = tessellate(beveled_closed_line(&poly, stroke));
        assert_bounded_non_empty(&fixed, bbox, stroke.width);
    }
}

#[test]
fn tilted_hairpin_corners_produce_finite_bounded_vertices() {
    let stroke = Stroke::new(4.0, Color32::RED);
    let cases = [
        // Tilted 180 deg reversal (f32 ULP difference in normalized diagonal edges)
        [
            Pos2::new(100.0, 100.0),
            Pos2::new(116.0, 116.0),
            Pos2::new(68.0, 68.0),
            Pos2::new(100.0, 150.0),
        ],
        // 179.999 deg near-vertical hairpin
        [
            Pos2::new(0.0, 0.0),
            Pos2::new(0.05, 100.0),
            Pos2::new(-0.01, -20.0),
            Pos2::new(50.0, 0.0),
        ],
    ];
    for poly in cases {
        let shape = beveled_closed_line(&poly, stroke);
        assert!(matches!(shape, Shape::Vec(_)), "hairpin corner must split into Shape::Vec runs");
        let mesh = tessellate(shape);
        assert_bounded_non_empty(&mesh, polygon_bbox(&poly), stroke.width);
    }
}

#[test]
fn near_duplicate_and_closing_vertices_do_not_spike_or_panic() {
    let poly = [
        Pos2::new(100.0, 100.0),
        Pos2::new(100.05, 100.0),
        Pos2::new(180.0, 100.0),
        Pos2::new(179.96, 100.001),
        Pos2::new(140.0, 160.0),
        Pos2::new(100.02, 100.03),
    ];
    let stroke = Stroke::new(4.0, Color32::GREEN);
    let bbox = polygon_bbox(&poly);

    let shape = beveled_closed_line(&poly, stroke);
    let Shape::Path(ref path) = shape else {
        panic!("expected single beveled closed line path shape");
    };
    assert!(!path.closed, "beveled_closed_line must emit an open path");
    assert_eq!(path.points.len(), 5, "3 surviving corners => [mid, p0, p1, p2, mid]");
    assert_eq!(path.points[0], path.points[4], "ring must start and end at the longest-edge midpoint");

    let mesh = tessellate(shape);
    assert_bounded_non_empty(&mesh, bbox, stroke.width);
}

#[test]
fn svg_tolerance_preserves_small_rounded_arc_samples() {
    // Closed rounded icon outline with 24 samples at radius 0.4 px (chord ~= 0.104 px < 0.5 px).
    let n = 24usize;
    let r = 0.4_f32;
    let mut arc: Vec<Pos2> = (0..n)
        .map(|i| {
            let t = (i as f32) * std::f32::consts::TAU / (n as f32);
            Pos2::new(12.0 + r * t.cos(), 12.0 + r * t.sin())
        })
        .collect();
    arc.push(arc[0]); // explicit closing duplicate

    let stroke = Stroke::new(1.5, Color32::BLACK);
    let preserved = beveled_closed_line_tol(&arc, stroke, 1e-3);
    let Shape::Path(ref path) = preserved else {
        panic!("small rounded SVG arc must stay a single smooth open PathShape");
    };
    assert!(!path.closed);
    // All 24 unique arc samples preserved => [mid, p0..p23, mid] = 26 points.
    assert_eq!(path.points.len(), n + 2, "1e-3 tolerance must preserve 0.1 px arc samples");
    assert_bounded_non_empty(&tessellate(preserved), polygon_bbox(&arc), stroke.width);
}

#[test]
fn degenerate_thin_and_fold_inputs_do_not_panic_or_spike() {
    let stroke = Stroke::new(4.0, Color32::WHITE);
    let tri = [Pos2::new(0.0, 0.0), Pos2::new(20.0, 0.0), Pos2::new(10.0, 20.0)];

    // 0/1 point and non-positive/non-finite stroke widths -> Noop
    assert!(matches!(beveled_closed_line(&[], stroke), Shape::Noop));
    assert!(matches!(beveled_closed_line(&[Pos2::new(10.0, 20.0)], stroke), Shape::Noop));
    for bad_w in [0.0, -2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(matches!(beveled_closed_line(&tri, Stroke::new(bad_w, Color32::WHITE)), Shape::Noop));
    }

    // 2 points & 2 points + closing duplicate
    let seg = [Pos2::new(10.0, 20.0), Pos2::new(60.0, 20.0)];
    assert_bounded_non_empty(&tessellate(beveled_closed_line(&seg, stroke)), polygon_bbox(&seg), stroke.width);
    let seg_closed = [seg[0], seg[1], Pos2::new(10.1, 20.0)];
    assert_bounded_non_empty(&tessellate(beveled_closed_line(&seg_closed, stroke)), polygon_bbox(&seg), stroke.width);

    // Non-finite inputs (all invalid -> Noop; mixed -> valid subset bounded)
    let bad = [Pos2::new(f32::NAN, 0.0), Pos2::new(f32::INFINITY, 1.0), Pos2::new(0.0, f32::NEG_INFINITY)];
    assert!(matches!(beveled_closed_line(&bad, stroke), Shape::Noop));
    let mixed = [
        Pos2::new(f32::NAN, 10.0),
        Pos2::new(10.0, 10.0),
        Pos2::new(f32::INFINITY, 10.0),
        Pos2::new(50.0, 10.0),
        Pos2::new(30.0, 40.0),
        Pos2::new(10.0, f32::NEG_INFINITY),
    ];
    assert_bounded_non_empty(&tessellate(beveled_closed_line(&mixed, stroke)), polygon_bbox(&mixed), stroke.width);

    // Thin stroke (width = 0.5 <= 0.9 * feathering)
    let thin = Stroke::new(0.5, Color32::WHITE);
    assert_bounded_non_empty(&tessellate(beveled_closed_line(&tri, thin)), polygon_bbox(&tri), thin.width);

    // Non-consecutive fold [A, B, A, C]
    let fold = [Pos2::new(10.0, 10.0), Pos2::new(80.0, 10.0), Pos2::new(10.0, 10.0), Pos2::new(40.0, 70.0)];
    assert_bounded_non_empty(&tessellate(beveled_closed_line(&fold, stroke)), polygon_bbox(&fold), stroke.width);

    // Collinear 3-point ring
    let collinear = [Pos2::new(10.0, 10.0), Pos2::new(45.0, 27.5), Pos2::new(80.0, 45.0)];
    assert_bounded_non_empty(&tessellate(beveled_closed_line(&collinear, stroke)), polygon_bbox(&collinear), stroke.width);

    // Large-coordinate polygons where f32 ULP spacing collapses or skews the longest-edge midpoint
    let base = 16_777_216.0_f32; // 2^24: ULP = 2.0 above
    let ulp_rect = [
        Pos2::new(base, 0.0),
        Pos2::new(base + 2.0, 0.0),
        Pos2::new(base + 2.0, 0.6),
        Pos2::new(base, 0.6),
    ];
    assert_bounded_non_empty(&tessellate(beveled_closed_line(&ulp_rect, stroke)), polygon_bbox(&ulp_rect), stroke.width);
    let ulp_tri = [Pos2::new(base, base), Pos2::new(base + 2.0, base), Pos2::new(base, base + 2.0)];
    assert_bounded_non_empty(&tessellate(beveled_closed_line(&ulp_tri, stroke)), polygon_bbox(&ulp_tri), stroke.width);
}
