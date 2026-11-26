//! Coordinate-grid snapped L-shape trench planner (`target/cpp-ref/src/core/TrenchGridSnap.cpp:1-239`).

use geo::{Area, BoundingRect, Contains, Distance, Euclidean, Geometry, MultiPolygon};

use crate::trench_lshape::{build as build_lshape, polygon_of};
use crate::trench_plan::{total_area, Cell, RatioFill, Spec, MAX_CELLS};
use crate::trench_plan_area::{area_problem, as_multipolygon, AREA_NOT_POLYGON};
use crate::trench_plan_ratio::{fmt_qstring_arg, number_from_high_side};

/// Projected coordinate grid (`target/cpp-ref/src/core/TrenchGridSnap.h:14-19`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub origin_x: f64,
    pub origin_y: f64,
    pub rotation_deg: f64,
    pub step: f64,
}

impl Default for Grid {
    fn default() -> Self {
        Self { origin_x: 0.0, origin_y: 0.0, rotation_deg: 0.0, step: 0.0 }
    }
}

/// Minimum ground clearance between two snapped trenches in metres (`TrenchGridSnap.h:21`).
pub const MIN_BALK: f64 = 1.0;

const EXTRA_PITCH: f64 = 40.0;
const MAX_CELLS_APART: i32 = 60;
const MAX_SHIFTED: i32 = 8;

#[derive(Clone, Copy)]
struct Lattice {
    a: i32,
    b: i32,
    s: i32,
}

struct Placer {
    grid: Grid,
    c: f64,
    s: f64,
    width: f64,
    arm: f64,
    bend: i32,
    east: bool,
    north: bool,
}

impl Placer {
    fn new(grid: Grid, width: f64, arm: f64, bend: i32) -> Self {
        let rad = grid.rotation_deg * std::f64::consts::PI / 180.0;
        Self {
            grid,
            c: rad.cos(),
            s: rad.sin(),
            width,
            arm,
            bend,
            east: bend == 1 || bend == 2,
            north: bend == 1 || bend == 3,
        }
    }

    /// `CanvasGridMath::toGrid` (`CanvasGridMath.h:53-60`).
    fn to_grid(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = (x - self.grid.origin_x, y - self.grid.origin_y);
        (dx * self.c - dy * self.s, dx * self.s + dy * self.c)
    }

    /// `CanvasGridMath::toMap` (`CanvasGridMath.h:62-67`).
    fn to_map(&self, u: f64, v: f64) -> (f64, f64) {
        (
            self.grid.origin_x + u * self.c + v * self.s,
            self.grid.origin_y - u * self.s + v * self.c,
        )
    }

    fn at(&self, cu: i64, cv: i64) -> Option<Cell> {
        let u = (cu as f64) * self.grid.step - if self.east { self.arm } else { 0.0 };
        let v = (cv as f64) * self.grid.step - if self.north { self.arm } else { 0.0 };
        let (ox, oy) = self.to_map(u, v);
        let spec = Spec {
            origin_x: ox,
            origin_y: oy,
            trench_width: self.width,
            arm_length: self.arm,
            arm_bend: self.bend,
            azimuth_deg: self.grid.rotation_deg,
            ..Spec::default()
        };
        build_lshape(&spec).into_iter().next()
    }
}

fn clearance(placer: &Placer, lattice: Lattice) -> f64 {
    let Some(base_cell) = placer.at(0, 0) else { return 0.0 };
    let base = polygon_of(&base_cell);
    let reach = placer.arm + MIN_BALK;
    let m_max = (reach / (f64::from(lattice.b) * placer.grid.step)).ceil() as i64;
    let a_step = f64::from(lattice.a) * placer.grid.step;
    let mut closest = f64::INFINITY;
    for m in -m_max..=m_max {
        let dv = m * i64::from(lattice.b);
        let shift = (m * i64::from(lattice.s)) as f64 * placer.grid.step;
        let n_lo = ((-reach - shift) / a_step).floor() as i64;
        let n_hi = ((reach - shift) / a_step).ceil() as i64;
        for n in n_lo..=n_hi {
            let du = n * i64::from(lattice.a) + m * i64::from(lattice.s);
            if (du == 0 && dv == 0)
                || (du.abs() as f64) * placer.grid.step >= reach
                || (dv.abs() as f64) * placer.grid.step >= reach
            {
                continue;
            }
            let Some(other_cell) = placer.at(du, dv) else { return 0.0 };
            closest = closest.min(Euclidean.distance(&base, &polygon_of(&other_cell)));
            if closest < MIN_BALK - 1e-9 {
                return closest;
            }
        }
    }
    closest
}

struct Nodes {
    area_mp: MultiPolygon<f64>,
    cu_min: i64,
    cu_max: i64,
    cv_min: i64,
    cv_max: i64,
}

fn nodes_for(area_mp: MultiPolygon<f64>, placer: &Placer) -> Option<Nodes> {
    let env = area_mp.bounding_rect()?;
    let (mut u_min, mut u_max, mut v_min, mut v_max) =
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for x in [env.min().x, env.max().x] {
        for y in [env.min().y, env.max().y] {
            let (u, v) = placer.to_grid(x, y);
            u_min = u_min.min(u);
            u_max = u_max.max(u);
            v_min = v_min.min(v);
            v_max = v_max.max(v);
        }
    }
    let step = placer.grid.step;
    let du = if placer.east { placer.arm } else { 0.0 };
    let dv = if placer.north { placer.arm } else { 0.0 };
    Some(Nodes {
        area_mp,
        cu_min: ((u_min + du) / step).ceil() as i64,
        cu_max: ((u_max - placer.arm + du) / step).floor() as i64,
        cv_min: ((v_min + dv) / step).ceil() as i64,
        cv_max: ((v_max - placer.arm + dv) / step).floor() as i64,
    })
}

fn fill(placer: &Placer, nodes: &Nodes, lattice: Lattice) -> Result<Vec<Cell>, ()> {
    if nodes.cv_max < nodes.cv_min || nodes.cu_max < nodes.cu_min {
        return Ok(Vec::new());
    }
    let rows = (nodes.cv_max - nodes.cv_min) as f64 / f64::from(lattice.b) + 1.0;
    let per_row = (nodes.cu_max - nodes.cu_min) as f64 / f64::from(lattice.a) + 1.0;
    if rows * per_row > MAX_CELLS as f64 {
        return Err(());
    }
    let mut out = Vec::new();
    let mut m = 0_i64;
    while nodes.cv_min + m * i64::from(lattice.b) <= nodes.cv_max {
        let shift = (m * i64::from(lattice.s)) % i64::from(lattice.a);
        let mut cu = nodes.cu_min + shift;
        let cv = nodes.cv_min + m * i64::from(lattice.b);
        while cu <= nodes.cu_max {
            if let Some(cell) = placer.at(cu, cv) {
                let poly = polygon_of(&cell);
                if nodes.area_mp.contains(&poly) {
                    out.push(cell);
                }
            }
            cu += i64::from(lattice.a);
        }
        m += 1;
    }
    Ok(out)
}

/// Plans whole L-shaped trenches snapped to `grid` (`TrenchGridSnap.cpp:146-237`).
#[must_use]
pub fn build_for_target_ratio(
    area: Option<&Geometry<f64>>,
    target_pct: f64,
    width: f64,
    arm_length: f64,
    arm_bend: i32,
    grid: Grid,
) -> RatioFill {
    let mut best = RatioFill::default();
    if !grid.step.is_finite() || grid.step <= 0.0 || !grid.origin_x.is_finite()
        || !grid.origin_y.is_finite() || !grid.rotation_deg.is_finite()
    {
        best.error = "좌표격자를 읽지 못했습니다. 미터 좌표격자를 켠 뒤 다시 적용하세요.".to_owned();
        return best;
    }
    let placer = Placer::new(grid, width, arm_length, arm_bend);
    if placer.at(0, 0).is_none() || !target_pct.is_finite() || target_pct <= 0.0 || target_pct > 100.0 {
        best.error = "폭은 0 초과 2 m 이하, 팔 길이는 폭보다 길고 20 m 이하, 목표 비율은 0 초과 100% 이하의 유효한 값이어야 합니다.".to_owned();
        return best;
    }
    if let Some(problem) = area_problem(area) {
        best.error = problem;
        return best;
    }
    let Some(geom) = area else {
        best.error = AREA_NOT_POLYGON.to_owned();
        return best;
    };
    let Some(area_mp) = as_multipolygon(geom) else {
        best.error = AREA_NOT_POLYGON.to_owned();
        return best;
    };
    let area_m2 = geom.unsigned_area();
    let target_area = area_m2 * (target_pct / 100.0);
    if !area_m2.is_finite() || area_m2 <= 1e-6 {
        best.error = "조사구역 면적과 목표 면적을 계산하지 못했습니다.".to_owned();
        return best;
    }
    let Some(nodes) = nodes_for(area_mp, &placer) else {
        best.error = "조사구역 면적과 목표 면적을 계산하지 못했습니다.".to_owned();
        return best;
    };
    best.area_m2 = area_m2;
    let one_l = width * (2.0 * arm_length - width);
    let max_apart = (((arm_length + EXTRA_PITCH) / grid.step).ceil() as i32).clamp(1, MAX_CELLS_APART);

    let (mut best_area, mut best_spread, mut most_below) = (f64::INFINITY, 0.0_f64, 0.0_f64);
    for a in 1..=max_apart {
        let s_limit = if a <= MAX_SHIFTED { a } else { 1 };
        for s in 0..s_limit {
            for b in 1..=max_apart {
                let lattice = Lattice { a, b, s };
                let gap = clearance(&placer, lattice);
                if gap < MIN_BALK - 1e-9 {
                    continue;
                }
                let Ok(cells) = fill(&placer, &nodes, lattice) else { continue };
                let candidate_area = (cells.len() as f64) * one_l;
                if candidate_area < target_area {
                    most_below = most_below.max(candidate_area);
                    break;
                }
                let fewer = candidate_area < best_area - one_l * 0.5;
                if fewer || (candidate_area < best_area + one_l * 0.5 && f64::from(a) * f64::from(b) > best_spread) {
                    best_area = candidate_area;
                    best_spread = f64::from(a) * f64::from(b);
                    best.cells = cells;
                    best.balk = gap;
                }
            }
        }
    }
    if best.cells.is_empty() {
        best.error = format!(
            "좌표격자 {} m 칸에 맞추면 트렌치끼리 {} m 이상 띄워 놓을 수 있는 것이 최대 {:.1}%라 목표 {}%를 채울 수 없습니다. 좌표격자 간격을 줄이거나(예: 5 m) 「좌표격자에 맞추기」를 끄세요. 기존 격자는 유지됩니다.",
            fmt_qstring_arg(grid.step),
            fmt_qstring_arg(MIN_BALK),
            most_below / area_m2 * 100.0,
            fmt_qstring_arg(target_pct)
        );
        return best;
    }
    let prefix = if target_pct <= 3.5 { "Sp-" } else { "Tr-" };
    number_from_high_side(&mut best.cells, grid.rotation_deg, prefix);
    let surplus = ((best_area - target_area) / one_l + 1e-9).floor().max(0.0) as usize;
    if surplus > 0 && surplus < best.cells.len() {
        let count = best.cells.len();
        let mut kept = Vec::with_capacity(count - surplus);
        let mut next = 0usize;
        for (i, cell) in best.cells.into_iter().enumerate() {
            if next < surplus && i == (2 * next + 1) * count / (2 * surplus) {
                next += 1;
                continue;
            }
            kept.push(cell);
        }
        best.cells = kept;
        number_from_high_side(&mut best.cells, grid.rotation_deg, prefix);
    }
    best.arm = arm_length;
    best.length = best.cells[0].length;
    best.azimuth_deg = grid.rotation_deg;
    best.ratio_pct = total_area(&best.cells) / area_m2 * 100.0;
    best
}

#[cfg(test)]
#[path = "trench_grid_snap_tests.rs"]
mod tests;
