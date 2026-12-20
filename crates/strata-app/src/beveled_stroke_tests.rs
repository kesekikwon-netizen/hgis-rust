//! Unit tests for `beveled_closed_line` miter-spike prevention.
//!
//! Bound derivation: in `epaint-0.31.1/src/tessellator.rs:405-413`, `add_open_points`
//! miters obtuse/right corners (`|normal / length_sq| <= sqrt(2)`) and bevels corners
//! sharper than 90 deg (`|n0c / n0c.length_sq()| <= 2.0`). Scaled by `half_width =
//! stroke.width * 0.5` plus <= 1 px feathering, every tessellated vertex stays within
//! `stroke.width + 1.0 px`, strictly inside `polygon_bbox.expand(stroke.width * 2.5)`
//! for `stroke.width = 4.0` (10.0 px margin).

use eframe::egui::{
    epaint::{Mesh, TessellationOptions, Tessellator},
    Color32, Pos2, Rect, Shape, Stroke,
};

use super::beveled_closed_line;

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

/// 100x40 px polygon with a 179.9 deg backtracking turn (0.1 deg interior angle) at `pts[1]`.
/// All consecutive edges and closing gap exceed 5 px so no vertex is filtered.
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
    let limit = bbox.expand(stroke_width * 2.5);
    for v in &mesh.vertices {
        assert!(v.pos.is_finite(), "non-finite vertex in mesh: {:?}", v.pos);
        assert!(
            limit.contains(v.pos),
            "vertex {:?} escaped allowed bbox {:?} (max margin {:.2} px)",
            v.pos,
            limit,
            max_outside_margin(mesh, bbox)
        );
    }
}

#[test]
fn interior_acute_corner_is_beveled_within_bbox() {
    let poly = acute_polygon();
    let stroke = Stroke::new(4.0, Color32::RED);
    let bbox = polygon_bbox(&poly);

    // Reproduce the epaint `add_line_loop` miter explosion (> 1000 px spike on 100x40 px polygon).
    let buggy = tessellate(Shape::closed_line(poly.to_vec(), stroke));
    let buggy_overshoot = max_outside_margin(&buggy, bbox);
    assert!(
        buggy_overshoot > 500.0,
        "expected Shape::closed_line to spike far outside bbox, got {buggy_overshoot:.2} px"
    );

    let fixed = tessellate(beveled_closed_line(&poly, stroke));
    assert_bounded_non_empty(&fixed, bbox, stroke.width);
}

#[test]
fn vertex_zero_acute_corner_is_beveled_within_bbox() {
    let [p0, p1, p2, p3] = acute_polygon();
    // Place the 179.9 deg acute corner at vertex 0.
    let poly = [p1, p2, p3, p0];
    let stroke = Stroke::new(4.0, Color32::BLUE);
    let bbox = polygon_bbox(&poly);

    let buggy = tessellate(Shape::closed_line(poly.to_vec(), stroke));
    let buggy_overshoot = max_outside_margin(&buggy, bbox);
    assert!(
        buggy_overshoot > 500.0,
        "expected Shape::closed_line to spike at vertex 0, got {buggy_overshoot:.2} px"
    );

    let fixed = tessellate(beveled_closed_line(&poly, stroke));
    assert_bounded_non_empty(&fixed, bbox, stroke.width);
}

#[test]
fn near_duplicate_and_closing_vertices_do_not_spike_or_panic() {
    let poly = [
        Pos2::new(100.0, 100.0),
        Pos2::new(100.05, 100.0),
        Pos2::new(180.0, 100.0),
        Pos2::new(179.96, 100.001), // 0.04 px backtracking jitter
        Pos2::new(140.0, 160.0),
        Pos2::new(100.02, 100.03),
    ];
    let stroke = Stroke::new(4.0, Color32::GREEN);
    let bbox = polygon_bbox(&poly);

    let shape = beveled_closed_line(&poly, stroke);
    let Shape::Path(ref path) = shape else {
        panic!("expected beveled closed line path shape");
    };
    assert!(!path.closed, "beveled_closed_line must emit an open path so epaint bevels corners");
    // 3 surviving corners => [mid, p0, p1, p2, mid]
    assert_eq!(path.points.len(), 5, "near-duplicates and closing duplicate must be collapsed");
    assert_eq!(path.points[0], path.points[4], "ring must start and end at the closing midpoint");

    let mesh = tessellate(shape);
    assert_bounded_non_empty(&mesh, bbox, stroke.width);
}

#[test]
fn degenerate_and_non_finite_inputs_do_not_panic_or_spike() {
    let stroke = Stroke::new(4.0, Color32::WHITE);

    // 0 and 1 point -> Noop
    assert!(matches!(beveled_closed_line(&[], stroke), Shape::Noop));
    assert!(matches!(beveled_closed_line(&[Pos2::new(10.0, 20.0)], stroke), Shape::Noop));

    // Zero, negative, or non-finite stroke width -> Noop
    let tri = [Pos2::new(0.0, 0.0), Pos2::new(20.0, 0.0), Pos2::new(10.0, 20.0)];
    assert!(matches!(beveled_closed_line(&tri, Stroke::new(0.0, Color32::WHITE)), Shape::Noop));
    assert!(matches!(beveled_closed_line(&tri, Stroke::new(-2.0, Color32::WHITE)), Shape::Noop));
    assert!(matches!(beveled_closed_line(&tri, Stroke::new(f32::NAN, Color32::WHITE)), Shape::Noop));

    // 2 points -> open segment within bbox
    let seg = [Pos2::new(10.0, 20.0), Pos2::new(60.0, 20.0)];
    let seg_mesh = tessellate(beveled_closed_line(&seg, stroke));
    assert_bounded_non_empty(&seg_mesh, polygon_bbox(&seg), stroke.width);

    // 2 points plus near-duplicate closing vertex collapses cleanly to a 2-point segment
    let seg_closed = [Pos2::new(10.0, 20.0), Pos2::new(60.0, 20.0), Pos2::new(10.1, 20.0)];
    let seg_closed_mesh = tessellate(beveled_closed_line(&seg_closed, stroke));
    assert_bounded_non_empty(&seg_closed_mesh, polygon_bbox(&seg), stroke.width);

    // All non-finite -> Noop
    let bad = [
        Pos2::new(f32::NAN, 0.0),
        Pos2::new(f32::INFINITY, 1.0),
        Pos2::new(0.0, f32::NEG_INFINITY),
    ];
    assert!(matches!(beveled_closed_line(&bad, stroke), Shape::Noop));

    // Mixed non-finite and valid vertices -> filters non-finite and draws valid polygon
    let mixed = [
        Pos2::new(f32::NAN, 10.0),
        Pos2::new(10.0, 10.0),
        Pos2::new(f32::INFINITY, 10.0),
        Pos2::new(50.0, 10.0),
        Pos2::new(30.0, 40.0),
        Pos2::new(10.0, f32::NEG_INFINITY),
    ];
    let mixed_mesh = tessellate(beveled_closed_line(&mixed, stroke));
    assert_bounded_non_empty(&mixed_mesh, polygon_bbox(&mixed), stroke.width);

    // Exact 180 deg backtracking corner stays finite and bounded
    let backtrack = [
        Pos2::new(100.0, 100.0),
        Pos2::new(200.0, 100.0),
        Pos2::new(120.0, 100.0),
        Pos2::new(100.0, 150.0),
    ];
    let backtrack_mesh = tessellate(beveled_closed_line(&backtrack, stroke));
    assert_bounded_non_empty(&backtrack_mesh, polygon_bbox(&backtrack), stroke.width);
}
