//! Ported from `target/cpp-ref/tests/test_trench_lshape.cpp:86-235`.

use geo::{Area, BooleanOps, Coord, Distance, Euclidean, Geometry, LineString, MultiPolygon, Polygon};

use crate::trench_lshape::{build_for_target_ratio, valid_cell};
use crate::trench_plan::{build, cells_valid, meets_target, total_area, Cell, Spec};

fn square_geom(x0: f64, y0: f64, x1: f64, y1: f64) -> Geometry<f64> {
    Geometry::Polygon(Polygon::new(
        LineString::from(vec![
            Coord { x: x0, y: y0 },
            Coord { x: x1, y: y0 },
            Coord { x: x1, y: y1 },
            Coord { x: x0, y: y1 },
            Coord { x: x0, y: y0 },
        ]),
        vec![],
    ))
}

fn cell_polygon(cell: &Cell) -> Polygon<f64> {
    Polygon::new(
        LineString::from(
            cell.ring
                .iter()
                .map(|p| Coord { x: p[0], y: p[1] })
                .collect::<Vec<_>>(),
        ),
        vec![],
    )
}

fn edge(cell: &Cell, from: usize, to: usize) -> f64 {
    (cell.ring[to][0] - cell.ring[from][0]).hypot(cell.ring[to][1] - cell.ring[from][1])
}

fn l_spec() -> Spec {
    Spec {
        origin_x: 200_000.0,
        origin_y: 450_000.0,
        trench_width: 2.0,
        arm_length: 15.0,
        balk_width: 5.0,
        ..Spec::default()
    }
}

#[test]
fn trench_lshape_one_l_has_two_fifteen_metre_arms() {
    let cells = build(&l_spec());
    assert_eq!(cells.len(), 1);
    let cell = &cells[0];
    assert_eq!(cell.ring.len(), 7);
    assert!((cell.arm - 15.0).abs() < 1e-9);
    assert!((cell.width - 2.0).abs() < 1e-9);
    assert!((cell.length - 28.0).abs() < 1e-9);
    assert!((edge(cell, 0, 1) - 15.0).abs() < 1e-9);
    assert!((edge(cell, 0, 5) - 15.0).abs() < 1e-9);
    assert!(cell.ring[1][0] > cell.ring[0][0]);
    assert!(cell.ring[5][1] > cell.ring[0][1]);
    assert!((cell_polygon(cell).unsigned_area() - 56.0).abs() < 1e-6);
    assert!((total_area(&cells) - 56.0).abs() < 1e-9);
    assert!(cells_valid(&cells).is_ok());
    assert!(valid_cell(cell));
}

#[test]
fn trench_lshape_bend_turns_arms_four_ways() {
    for (bend, arm_x, arm_y) in [(0, 1.0, 1.0), (1, -1.0, -1.0), (2, -1.0, 1.0), (3, 1.0, -1.0)] {
        let mut spec = l_spec();
        spec.arm_bend = bend;
        let cells = build(&spec);
        assert_eq!(cells.len(), 1);
        let r = &cells[0].ring;
        assert!(cells_valid(&cells).is_ok());
        assert!(((r[1][0] - r[0][0]) / 15.0 - arm_x).abs() < 1e-9);
        assert!(((r[5][1] - r[0][1]) / 15.0 - arm_y).abs() < 1e-9);
        for pt in r {
            assert!(pt[0] >= 200_000.0 - 1e-9 && pt[0] <= 200_015.0 + 1e-9);
            assert!(pt[1] >= 450_000.0 - 1e-9 && pt[1] <= 450_015.0 + 1e-9);
        }
        assert!((cell_polygon(&cells[0]).unsigned_area() - 56.0).abs() < 1e-6);
    }
}

#[test]
fn trench_lshape_target_check_is_exact_for_straight_and_just_over_for_l() {
    let straight = build(&Spec::default());
    assert!(meets_target(&straight, 400.0, 10.0));
    assert!(!meets_target(&straight, 390.0, 10.0));
    let ls = build(&l_spec());
    assert!(meets_target(&ls, 560.0, 10.0));
    assert!(meets_target(&ls, 300.0, 10.0));
    assert!(!meets_target(&ls, 600.0, 10.0));
    let two = Spec { cols: 2, ..l_spec() };
    assert!(!meets_target(&build(&two), 200.0, 10.0));
    assert!(meets_target(&ls, 1000.0, 0.0));
}

#[test]
fn trench_lshape_ten_percent_fill_stays_inside_without_overlap() {
    let concave = Geometry::Polygon(Polygon::new(
        LineString::from(vec![
            Coord { x: 0.0, y: 0.0 },
            Coord { x: 160.0, y: 0.0 },
            Coord { x: 160.0, y: 60.0 },
            Coord { x: 60.0, y: 60.0 },
            Coord { x: 60.0, y: 160.0 },
            Coord { x: 0.0, y: 160.0 },
            Coord { x: 0.0, y: 0.0 },
        ]),
        vec![],
    ));
    let sq = square_geom(200_000.0, 450_000.0, 200_200.0, 450_200.0);
    for (area, azimuth, bend) in [(&sq, 0.0, 0), (&sq, 30.0, 1), (&concave, 0.0, 2)] {
        let plan = build_for_target_ratio(Some(area), 10.0, 2.0, azimuth, 15.0, bend);
        assert!(!plan.cells.is_empty(), "{}", plan.error);
        assert!(plan.error.is_empty());
        assert!(cells_valid(&plan.cells).is_ok());
        let Geometry::Polygon(area_poly) = area else {
            panic!("polygon");
        };
        let mut united = MultiPolygon::new(vec![]);
        let mut polys = Vec::with_capacity(plan.cells.len());
        let mut sum = 0.0;
        for cell in &plan.cells {
            assert_eq!(cell.ring.len(), 7);
            assert!((cell.width - 2.0).abs() < 1e-9);
            assert!((cell.arm - 15.0).abs() < 1e-9);
            let poly = cell_polygon(cell);
            let outside = MultiPolygon::new(vec![poly.clone()])
                .difference(&MultiPolygon::new(vec![area_poly.clone()]));
            assert!(outside.unsigned_area() < 1e-7, "trench outside area");
            sum += poly.unsigned_area();
            united = united.union(&MultiPolygon::new(vec![poly.clone()]));
            polys.push(poly);
        }
        for i in 0..polys.len() {
            for j in (i + 1)..polys.len() {
                assert!(
                    Euclidean.distance(&polys[i], &polys[j]) >= 1.0 - 1e-9,
                    "trenches {i} and {j} must stay >= 1.0 m apart"
                );
            }
        }
        let union_area = united.unsigned_area();
        let target_area = area_poly.unsigned_area() * 0.10;
        // `geo::BooleanOps::union` (`i_overlay` fixed-point grid at ~450 km coords) accumulates up to
        // ~3.2e-6 m^2 across 72 rotated cells; 1e-5 m^2 (0.1 cm^2) bounds rounding while pairwise distance proves disjointness.
        assert!(
            (sum - union_area).abs() < 1e-5,
            "trenches must not overlap: azimuth={azimuth} bend={bend} n={} sum={sum} union_area={union_area} diff={}",
            plan.cells.len(),
            (sum - union_area).abs()
        );
        assert!(union_area >= target_area - 1e-6 && union_area - 56.0 < target_area);
        assert!(meets_target(&plan.cells, plan.area_m2, 10.0));
        assert!((plan.arm - 15.0).abs() < 1e-9);
    }
}

#[test]
fn trench_lshape_ten_percent_fill_spreads_over_area_and_rejects_broken() {
    let sq = square_geom(0.0, 0.0, 200.0, 200.0);
    let plan = build_for_target_ratio(Some(&sq), 10.0, 2.0, 0.0, 15.0, 0);
    assert!(!plan.cells.is_empty(), "{}", plan.error);
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for c in &plan.cells {
        for p in &c.ring {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        }
    }
    assert!(max_x - min_x > 180.0 && max_y - min_y > 180.0);

    let valid = build(&l_spec());
    assert!(cells_valid(&valid).is_ok());
    for kind in 0..4 {
        let mut broken = valid.clone();
        match kind {
            0 => broken[0].length = 30.0,
            1 => broken[0].ring[3][0] += 0.5,
            2 => broken[0].arm = 14.0,
            _ => {
                broken[0].ring.pop();
            }
        }
        assert!(cells_valid(&broken).is_err(), "broken kind {kind}");
    }
    assert!(build(&Spec { arm_length: 20.5, ..l_spec() }).is_empty());
    assert!(build(&Spec { arm_length: 2.0, ..l_spec() }).is_empty());
}
