//! Exact 2D planar Euclidean geometry helpers for `nearby_collect` (work CRS metres).
//! Algorithm: ray-casting point-in-polygon + scale-invariant segment intersection + vertex-to-segment
//! distance (`NearbyHeritageCollect.cpp:99-111, 233-249`), O(|V_site| * |V_target|) per export.

use super::NearbyShape;

/// Distance tolerance (1 micrometre in work CRS metres) for collinear point-on-segment tests.
const COLLINEAR_EPS_M: f64 = 1e-6;

/// Computes exact 2D planar relation between union of site polygons and a grouped target shape list.
/// Returns `(intersects, distance_m, closest_on_site, closest_on_target)`.
pub(super) fn closest_relation(
    site_polygons: &[Vec<Vec<[f64; 2]>>],
    shapes: &[&NearbyShape],
) -> Option<(bool, f64, [f64; 2], [f64; 2])> {
    let mut best: Option<(f64, [f64; 2], [f64; 2])> = None;
    let mut update = |a: [f64; 2], b: [f64; 2]| {
        if !is_finite_pt(a) || !is_finite_pt(b) {
            return;
        }
        let d2 = dist_sq(a, b);
        if !d2.is_finite() {
            return;
        }
        if best.is_none_or(|(cur, ..)| d2 < cur) {
            best = Some((d2, a, b));
        }
    };

    for shape in shapes {
        match shape {
            NearbyShape::Points(pts) => {
                for &pt in pts {
                    if !is_finite_pt(pt) {
                        continue;
                    }
                    if site_polygons.iter().any(|sp| point_in_polygon(pt, sp)) {
                        return Some((true, 0.0, pt, pt));
                    }
                    for_each_polygon_edge(site_polygons, |a, b| {
                        update(closest_point_on_segment(pt, a, b), pt);
                    });
                }
            }
            NearbyShape::Lines(lines) => {
                for line in lines {
                    for &pt in line {
                        if !is_finite_pt(pt) {
                            continue;
                        }
                        if site_polygons.iter().any(|sp| point_in_polygon(pt, sp)) {
                            return Some((true, 0.0, pt, pt));
                        }
                    }
                    if line.len() == 1 && is_finite_pt(line[0]) {
                        let pt = line[0];
                        for_each_polygon_edge(site_polygons, |a, b| {
                            update(closest_point_on_segment(pt, a, b), pt);
                        });
                        continue;
                    }
                    for seg in line.windows(2) {
                        if !is_finite_pt(seg[0]) || !is_finite_pt(seg[1]) {
                            continue;
                        }
                        if segment_vs_site(site_polygons, seg[0], seg[1], &mut update) {
                            return Some((true, 0.0, seg[0], seg[0]));
                        }
                    }
                }
            }
            NearbyShape::Polygons(polys) => {
                for poly in polys {
                    if !has_valid_exterior(poly) {
                        continue;
                    }
                    for &pt in poly.iter().flatten() {
                        if is_finite_pt(pt) && site_polygons.iter().any(|sp| point_in_polygon(pt, sp)) {
                            return Some((true, 0.0, pt, pt));
                        }
                    }
                    for &pt in site_polygons.iter().filter(|sp| has_valid_exterior(sp)).flat_map(|sp| sp.iter().flatten()) {
                        if is_finite_pt(pt) && point_in_polygon(pt, poly) {
                            return Some((true, 0.0, pt, pt));
                        }
                    }
                    for ring in poly {
                        if ring.len() == 1 && is_finite_pt(ring[0]) {
                            let pt = ring[0];
                            for_each_polygon_edge(site_polygons, |a, b| {
                                update(closest_point_on_segment(pt, a, b), pt);
                            });
                            continue;
                        }
                        for seg in ring.windows(2) {
                            if is_finite_pt(seg[0])
                                && is_finite_pt(seg[1])
                                && segment_vs_site(site_polygons, seg[0], seg[1], &mut update)
                            {
                                return Some((true, 0.0, seg[0], seg[0]));
                            }
                        }
                        if let (Some(&first), Some(&last)) = (ring.first(), ring.last()) {
                            if first != last
                                && is_finite_pt(first)
                                && is_finite_pt(last)
                                && segment_vs_site(site_polygons, last, first, &mut update)
                            {
                                return Some((true, 0.0, last, last));
                            }
                        }
                    }
                }
            }
        }
    }

    best.map(|(d2, a, b)| (false, d2.sqrt(), a, b))
}

fn is_finite_pt(p: [f64; 2]) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

fn has_valid_exterior(poly: &[Vec<[f64; 2]>]) -> bool {
    poly.first().is_some_and(|ring| ring.len() >= 3)
}

fn segment_vs_site(
    site_polygons: &[Vec<Vec<[f64; 2]>>],
    c: [f64; 2],
    d: [f64; 2],
    update: &mut impl FnMut([f64; 2], [f64; 2]),
) -> bool {
    let mut hit = false;
    for_each_polygon_edge(site_polygons, |a, b| {
        if !hit && segments_intersect(a, b, c, d) {
            hit = true;
        }
        update(closest_point_on_segment(c, a, b), c);
        update(closest_point_on_segment(d, a, b), d);
        update(a, closest_point_on_segment(a, c, d));
        update(b, closest_point_on_segment(b, c, d));
    });
    hit
}

fn for_each_polygon_edge(polygons: &[Vec<Vec<[f64; 2]>>], mut f: impl FnMut([f64; 2], [f64; 2])) {
    for poly in polygons {
        if !has_valid_exterior(poly) {
            continue;
        }
        for ring in poly {
            for seg in ring.windows(2) {
                if is_finite_pt(seg[0]) && is_finite_pt(seg[1]) {
                    f(seg[0], seg[1]);
                }
            }
            if let (Some(&first), Some(&last)) = (ring.first(), ring.last()) {
                if first != last && is_finite_pt(first) && is_finite_pt(last) {
                    f(last, first);
                }
            }
        }
    }
}

fn dist_sq(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

fn closest_point_on_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    if !is_finite_pt(p) || !is_finite_pt(a) || !is_finite_pt(b) {
        return a;
    }
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len2 = abx * abx + aby * aby;
    if !len2.is_finite() || len2 <= 1e-18 {
        return a;
    }
    let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len2).clamp(0.0, 1.0);
    if !t.is_finite() {
        return a;
    }
    [a[0] + t * abx, a[1] + t * aby]
}

fn point_in_polygon(p: [f64; 2], poly: &[Vec<[f64; 2]>]) -> bool {
    if !is_finite_pt(p) {
        return false;
    }
    let Some(exterior) = poly.first() else {
        return false;
    };
    if !point_in_ring(p, exterior) {
        return false;
    }
    !poly[1..].iter().any(|hole| point_in_ring(p, hole))
}

fn point_in_ring(p: [f64; 2], ring: &[[f64; 2]]) -> bool {
    if ring.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = ring.len() - 1;
    for i in 0..ring.len() {
        let (pi, pj) = (ring[i], ring[j]);
        if !is_finite_pt(pi) || !is_finite_pt(pj) {
            j = i;
            continue;
        }
        if (pi[1] > p[1]) != (pj[1] > p[1]) {
            let x_int = (pj[0] - pi[0]) * (p[1] - pi[1]) / (pj[1] - pi[1]) + pi[0];
            if p[0] < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Scale-invariant collinear point-on-segment predicate: perpendicular distance <= `COLLINEAR_EPS_M`
/// and projection falls within segment bounding box.
fn point_on_segment(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len2 = abx * abx + aby * aby;
    let eps2 = COLLINEAR_EPS_M * COLLINEAR_EPS_M;
    if len2 <= 1e-18 {
        return dist_sq(a, p) <= eps2;
    }
    let cross = abx * (p[1] - a[1]) - aby * (p[0] - a[0]);
    if cross * cross > eps2 * len2 {
        return false;
    }
    p[0] >= a[0].min(b[0]) - COLLINEAR_EPS_M
        && p[0] <= a[0].max(b[0]) + COLLINEAR_EPS_M
        && p[1] >= a[1].min(b[1]) - COLLINEAR_EPS_M
        && p[1] <= a[1].max(b[1]) + COLLINEAR_EPS_M
}

fn segments_intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    if !is_finite_pt(a) || !is_finite_pt(b) || !is_finite_pt(c) || !is_finite_pt(d) {
        return false;
    }
    let orient = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let (o1, o2, o3, o4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
    if (o1 > 0.0) != (o2 > 0.0) && (o3 > 0.0) != (o4 > 0.0) {
        return true;
    }
    point_on_segment(a, b, c)
        || point_on_segment(a, b, d)
        || point_on_segment(c, d, a)
        || point_on_segment(c, d, b)
}
