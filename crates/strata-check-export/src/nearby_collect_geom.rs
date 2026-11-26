//! Exact 2D planar Euclidean geometry helpers for `nearby_collect` (work CRS metres).
//! Algorithm: ray-casting point-in-polygon + segment-segment intersection + vertex-to-segment distance
//! (`NearbyHeritageCollect.cpp:99-111, 233-249`), O(|V_site| * |V_target|) per export.

use super::NearbyShape;

/// Computes exact 2D planar relation between union of site polygons and a grouped target shape list.
/// Returns `(intersects, distance_m, closest_on_site, closest_on_target)`.
pub(super) fn closest_relation(
    site_polygons: &[Vec<Vec<[f64; 2]>>],
    shapes: &[&NearbyShape],
) -> Option<(bool, f64, [f64; 2], [f64; 2])> {
    let mut best: Option<(f64, [f64; 2], [f64; 2])> = None;
    let mut update = |a: [f64; 2], b: [f64; 2]| {
        let d2 = dist_sq(a, b);
        if best.is_none_or(|(cur, ..)| d2 < cur) {
            best = Some((d2, a, b));
        }
    };

    for shape in shapes {
        match shape {
            NearbyShape::Points(pts) => {
                for &pt in pts {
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
                        if site_polygons.iter().any(|sp| point_in_polygon(pt, sp)) {
                            return Some((true, 0.0, pt, pt));
                        }
                    }
                    for seg in line.windows(2) {
                        if segment_vs_site(site_polygons, seg[0], seg[1], &mut update) {
                            return Some((true, 0.0, seg[0], seg[0]));
                        }
                    }
                }
            }
            NearbyShape::Polygons(polys) => {
                for poly in polys {
                    if poly
                        .iter()
                        .flatten()
                        .any(|&pt| site_polygons.iter().any(|sp| point_in_polygon(pt, sp)))
                    {
                        let p = poly.first().and_then(|r| r.first()).copied().unwrap_or([0.0, 0.0]);
                        return Some((true, 0.0, p, p));
                    }
                    if site_polygons
                        .iter()
                        .flat_map(|sp| sp.iter().flatten())
                        .any(|&pt| point_in_polygon(pt, poly))
                    {
                        let p = poly.first().and_then(|r| r.first()).copied().unwrap_or([0.0, 0.0]);
                        return Some((true, 0.0, p, p));
                    }
                    for ring in poly {
                        for seg in ring.windows(2) {
                            if segment_vs_site(site_polygons, seg[0], seg[1], &mut update) {
                                return Some((true, 0.0, seg[0], seg[0]));
                            }
                        }
                        if let (Some(&first), Some(&last)) = (ring.first(), ring.last()) {
                            if first != last && segment_vs_site(site_polygons, last, first, &mut update) {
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
        for ring in poly {
            for seg in ring.windows(2) {
                f(seg[0], seg[1]);
            }
            if let (Some(&first), Some(&last)) = (ring.first(), ring.last()) {
                if first != last {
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
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-18 {
        return a;
    }
    let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len2).clamp(0.0, 1.0);
    [a[0] + t * abx, a[1] + t * aby]
}

fn point_in_polygon(p: [f64; 2], poly: &[Vec<[f64; 2]>]) -> bool {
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
        let (xi, yi) = (ring[i][0], ring[i][1]);
        let (xj, yj) = (ring[j][0], ring[j][1]);
        if (yi > p[1]) != (yj > p[1]) {
            let x_int = (xj - xi) * (p[1] - yi) / (yj - yi) + xi;
            if p[0] < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn segments_intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let orient = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let on_seg = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        r[0] >= p[0].min(q[0]) - 1e-9
            && r[0] <= p[0].max(q[0]) + 1e-9
            && r[1] >= p[1].min(q[1]) - 1e-9
            && r[1] <= p[1].max(q[1]) + 1e-9
    };
    let (o1, o2, o3, o4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
    if (o1 > 0.0) != (o2 > 0.0) && (o3 > 0.0) != (o4 > 0.0) {
        return true;
    }
    (o1.abs() < 1e-9 && on_seg(a, b, c))
        || (o2.abs() < 1e-9 && on_seg(a, b, d))
        || (o3.abs() < 1e-9 && on_seg(c, d, a))
        || (o4.abs() < 1e-9 && on_seg(c, d, b))
}
