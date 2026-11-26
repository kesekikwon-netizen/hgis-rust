//! Lattice clearance, node bounds, and cell placement for `trench_grid_snap`
//! (`target/cpp-ref/src/core/TrenchGridSnap.cpp:36-144`).

use geo::{BoundingRect, Contains, Distance, Euclidean, MultiPolygon};

use crate::trench_lshape::{build as build_lshape, polygon_of};
use crate::trench_plan::{Cell, Spec, MAX_CELLS};

use super::{Grid, MIN_BALK};

/// Hard cap on neighbor checks per `clearance` call to prevent pathological tiny-step loops.
const MAX_CLEARANCE_CHECKS: usize = 4096;

#[derive(Clone, Copy)]
pub(super) struct Lattice {
    pub(super) a: i32,
    pub(super) b: i32,
    pub(super) s: i32,
}

pub(super) struct Placer {
    pub(super) grid: Grid,
    c: f64,
    s: f64,
    pub(super) width: f64,
    pub(super) arm: f64,
    bend: i32,
    pub(super) east: bool,
    pub(super) north: bool,
}

impl Placer {
    pub(super) fn new(grid: Grid, width: f64, arm: f64, bend: i32) -> Self {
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
    pub(super) fn to_grid(&self, x: f64, y: f64) -> (f64, f64) {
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

    pub(super) fn at(&self, cu: i64, cv: i64) -> Option<Cell> {
        let u = (cu as f64) * self.grid.step - if self.east { self.arm } else { 0.0 };
        let v = (cv as f64) * self.grid.step - if self.north { self.arm } else { 0.0 };
        if !u.is_finite() || !v.is_finite() {
            return None;
        }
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

fn checked_coord(value: f64) -> Option<i64> {
    const LIMIT: f64 = (i64::MAX / 4) as f64;
    (value.is_finite() && (-LIMIT..=LIMIT).contains(&value)).then_some(value as i64)
}

/// Center-first lattice clearance search (`m = 0, 1, -1, 2, -2, ...`) with checked arithmetic
/// and a hard check cap so extreme tiny `grid.step` values fail closed without overflow or hang.
pub(super) fn clearance(placer: &Placer, lattice: Lattice) -> f64 {
    let step = placer.grid.step;
    if !step.is_finite() || step <= 0.0 || f64::from(lattice.a) * step < placer.width + MIN_BALK - 1e-9 {
        return 0.0;
    }
    let Some(base_cell) = placer.at(0, 0) else { return 0.0 };
    let base = polygon_of(&base_cell);
    let reach = placer.arm + MIN_BALK;
    let b_step = f64::from(lattice.b) * step;
    let a_step = f64::from(lattice.a) * step;
    let Some(m_max) = checked_coord((reach / b_step).ceil()) else { return 0.0 };
    let mut closest = f64::INFINITY;
    let mut checks = 0usize;

    for abs_m in 0..=m_max {
        let signs = if abs_m == 0 { [0_i64, 0] } else { [abs_m, -abs_m] };
        let count = if abs_m == 0 { 1 } else { 2 };
        for &m in &signs[..count] {
            let Some(dv) = m.checked_mul(i64::from(lattice.b)) else { return 0.0 };
            let Some(ms) = m.checked_mul(i64::from(lattice.s)) else { return 0.0 };
            let shift = (ms as f64) * step;
            let (Some(n_lo), Some(n_hi), Some(n_mid)) = (
                checked_coord(((-reach - shift) / a_step).floor()),
                checked_coord(((reach - shift) / a_step).ceil()),
                checked_coord((-shift / a_step).round()),
            ) else {
                return 0.0;
            };
            let max_dn = (n_hi.saturating_sub(n_mid)).max(n_mid.saturating_sub(n_lo));
            for dn in 0..=max_dn {
                let cands = if dn == 0 { [n_mid, n_mid] } else { [n_mid.saturating_add(dn), n_mid.saturating_sub(dn)] };
                let nc = if dn == 0 { 1 } else { 2 };
                for &n in &cands[..nc] {
                    if !(n_lo..=n_hi).contains(&n) {
                        continue;
                    }
                    let Some(na) = n.checked_mul(i64::from(lattice.a)) else { return 0.0 };
                    let Some(du) = na.checked_add(ms) else { return 0.0 };
                    let (Some(abs_du), Some(abs_dv)) = (du.checked_abs(), dv.checked_abs()) else { return 0.0 };
                    if (du == 0 && dv == 0)
                        || (abs_du as f64) * step >= reach
                        || (abs_dv as f64) * step >= reach
                    {
                        continue;
                    }
                    checks += 1;
                    if checks > MAX_CLEARANCE_CHECKS {
                        return 0.0;
                    }
                    let Some(other_cell) = placer.at(du, dv) else { return 0.0 };
                    closest = closest.min(Euclidean.distance(&base, &polygon_of(&other_cell)));
                    if closest < MIN_BALK - 1e-9 {
                        return closest;
                    }
                }
            }
        }
    }
    closest
}

pub(super) struct Nodes {
    area_mp: MultiPolygon<f64>,
    cu_min: i64,
    cu_max: i64,
    cv_min: i64,
    cv_max: i64,
}

pub(super) fn nodes_for(area_mp: MultiPolygon<f64>, placer: &Placer) -> Option<Nodes> {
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
        cu_min: checked_coord(((u_min + du) / step).ceil())?,
        cu_max: checked_coord(((u_max - placer.arm + du) / step).floor())?,
        cv_min: checked_coord(((v_min + dv) / step).ceil())?,
        cv_max: checked_coord(((v_max - placer.arm + dv) / step).floor())?,
    })
}

pub(super) fn fill(placer: &Placer, nodes: &Nodes, lattice: Lattice) -> Result<Vec<Cell>, ()> {
    if nodes.cv_max < nodes.cv_min || nodes.cu_max < nodes.cu_min {
        return Ok(Vec::new());
    }
    let dv_span = nodes.cv_max.checked_sub(nodes.cv_min).ok_or(())?;
    let du_span = nodes.cu_max.checked_sub(nodes.cu_min).ok_or(())?;
    let rows = (dv_span as f64) / f64::from(lattice.b) + 1.0;
    let per_row = (du_span as f64) / f64::from(lattice.a) + 1.0;
    if !rows.is_finite() || !per_row.is_finite() || rows * per_row > MAX_CELLS as f64 {
        return Err(());
    }
    let mut out = Vec::new();
    let mut m = 0_i64;
    loop {
        let step_v = m.checked_mul(i64::from(lattice.b)).ok_or(())?;
        let cv = nodes.cv_min.checked_add(step_v).ok_or(())?;
        if cv > nodes.cv_max {
            break;
        }
        let shift = m.checked_mul(i64::from(lattice.s)).ok_or(())? % i64::from(lattice.a);
        let mut cu = nodes.cu_min.checked_add(shift).ok_or(())?;
        while cu <= nodes.cu_max {
            if let Some(cell) = placer.at(cu, cv) {
                let poly = polygon_of(&cell);
                if nodes.area_mp.contains(&poly) {
                    out.push(cell);
                }
            }
            cu = cu.checked_add(i64::from(lattice.a)).ok_or(())?;
        }
        m = m.checked_add(1).ok_or(())?;
    }
    Ok(out)
}
