//! Ported from `target/cpp-ref/tests/test_trench_grid_snap.cpp:1-156`.

use geo::{Contains, Coord, Distance, Euclidean, Geometry, LineString, Polygon};

use crate::trench_grid_snap::{build_for_target_ratio, Grid, MIN_BALK};
use crate::trench_plan::{cells_valid, meets_target, Cell, RatioFill};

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

fn on_node(grid: Grid, x: f64, y: f64) -> bool {
    let rad = grid.rotation_deg * std::f64::consts::PI / 180.0;
    let (c, s) = (rad.cos(), rad.sin());
    let (dx, dy) = (x - grid.origin_x, y - grid.origin_y);
    let u = dx * c - dy * s;
    let v = dx * s + dy * c;
    (u / grid.step - (u / grid.step).round()).abs() < 1e-6
        && (v / grid.step - (v / grid.step).round()).abs() < 1e-6
}

fn check_plan(plan: &RatioFill, area: &Geometry<f64>, grid: Grid, target_pct: f64) {
    assert!(!plan.cells.is_empty(), "empty plan: {}", plan.error);
    assert!(cells_valid(&plan.cells).is_ok());
    assert!(meets_target(&plan.cells, plan.area_m2, target_pct));
    let Geometry::Polygon(area_poly) = area else {
        panic!("expected polygon");
    };
    let mut polys = Vec::with_capacity(plan.cells.len());
    for cell in &plan.cells {
        assert!((cell.arm - 15.0).abs() < 1e-9);
        assert!(
            on_node(grid, cell.ring[0][0], cell.ring[0][1]),
            "{} corner {:?} not on grid node",
            cell.name,
            cell.ring[0]
        );
        let poly = cell_polygon(cell);
        assert!(area_poly.contains(&poly), "{} outside area", cell.name);
        polys.push(poly);
    }
    for i in 0..polys.len() {
        for j in (i + 1)..polys.len() {
            let d = Euclidean.distance(&polys[i], &polys[j]);
            assert!(d >= MIN_BALK - 1e-9, "{} and {} too close: {d}", plan.cells[i].name, plan.cells[j].name);
        }
    }
    assert!(plan.balk >= MIN_BALK - 1e-9);
}

#[test]
fn trench_grid_snap_corners_sit_on_grid_nodes() {
    let area = square_geom(219_700.3, 450_000.7, 219_900.3, 450_200.7);
    for (step, bend) in [(5.0, 0), (10.0, 1), (1.0, 2)] {
        let grid = Grid { origin_x: 0.0, origin_y: 0.0, rotation_deg: 0.0, step };
        let plan = build_for_target_ratio(Some(&area), 10.0, 2.0, 15.0, bend, grid);
        check_plan(&plan, &area, grid, 10.0);
        assert!(plan.ratio_pct >= 10.0 - 1e-9);
        assert!((plan.azimuth_deg - 0.0).abs() < 1e-9);
    }
}

#[test]
fn trench_grid_snap_turned_grid_turns_trenches() {
    let area = square_geom(200_000.0, 450_000.0, 200_200.0, 450_200.0);
    let grid = Grid { origin_x: 200_003.0, origin_y: 450_007.0, rotation_deg: 30.0, step: 5.0 };
    let plan = build_for_target_ratio(Some(&area), 10.0, 2.0, 15.0, 0, grid);
    check_plan(&plan, &area, grid, 10.0);
    assert!((plan.azimuth_deg - 30.0).abs() < 1e-9);
    let r = &plan.cells[0].ring;
    let turn = (-(r[1][1] - r[0][1])).atan2(r[1][0] - r[0][0]) * 180.0 / std::f64::consts::PI;
    assert!((turn - 30.0).abs() < 1e-6, "turn={turn}");
}

#[test]
fn trench_grid_snap_coarse_grid_says_why_ten_percent_does_not_fit() {
    let area = square_geom(219_700.0, 450_000.0, 219_910.0, 450_210.0);
    let grid = Grid { origin_x: 0.0, origin_y: 0.0, rotation_deg: 0.0, step: 15.0 };
    let too_much = build_for_target_ratio(Some(&area), 10.0, 2.0, 15.0, 0, grid);
    assert!(too_much.cells.is_empty());
    assert!(
        too_much.error.contains("15 m") && too_much.error.contains("5 m"),
        "error={}",
        too_much.error
    );
    let seven = build_for_target_ratio(Some(&area), 7.0, 2.0, 15.0, 0, grid);
    check_plan(&seven, &area, grid, 7.0);
}

#[test]
fn trench_grid_snap_fine_grid_clearance_and_tiny_area_safe() {
    // 0.25m fine grid requires dynamic clearance search bounds beyond +/-3 lattice steps.
    let area = square_geom(200_000.0, 450_000.0, 200_120.0, 450_120.0);
    let fine = Grid { origin_x: 0.0, origin_y: 0.0, rotation_deg: 0.0, step: 0.5 };
    let plan = build_for_target_ratio(Some(&area), 10.0, 2.0, 15.0, 0, fine);
    check_plan(&plan, &area, fine, 10.0);
    // Tiny area smaller than one L-arm returns a clean empty error without false MAX_CELLS overflow.
    let tiny = square_geom(200_000.0, 450_000.0, 200_005.0, 450_005.0);
    let none = build_for_target_ratio(Some(&tiny), 10.0, 2.0, 15.0, 0, fine);
    assert!(none.cells.is_empty());
    assert!(!none.error.is_empty());
}

#[test]
fn trench_grid_snap_tiny_step_does_not_hang_or_overflow() {
    for step in [1e-4_f64, 1e-12_f64] {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let area = square_geom(200_000.0, 450_000.0, 200_100.0, 450_100.0);
            let grid = Grid { origin_x: 0.0, origin_y: 0.0, rotation_deg: 0.0, step };
            let _ = tx.send(build_for_target_ratio(Some(&area), 10.0, 2.0, 15.0, 0, grid));
        });
        let plan = rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap_or_else(|_| panic!("step={step} hung or overflowed (> 2s)"));
        assert!(plan.cells.is_empty(), "step={step} must not invent cells");
        assert!(!plan.error.is_empty(), "step={step} must return a clear error");
    }
}
