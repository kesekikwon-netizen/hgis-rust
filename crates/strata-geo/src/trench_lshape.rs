//! L-shaped trial-trench geometry, validation, and manual builder (`target/cpp-ref/src/core/TrenchLShape.cpp:1-200`).

#[path = "trench_lshape_ratio.rs"]
mod ratio;
pub use ratio::{build_for_target_ratio, build_in_area};

use geo::{Coord, LineString, Polygon};

use crate::trench_plan::{Cell, Spec, MAX_CELLS};

pub(super) const MAX_WIDTH: f64 = 2.0;
pub(super) const MAX_ARM: f64 = 20.0;
const TOLERANCE: f64 = 1e-7;

pub(super) fn valid_shape(width: f64, arm: f64) -> bool {
    width.is_finite()
        && width > 0.0
        && width <= MAX_WIDTH
        && arm.is_finite()
        && arm > width
        && arm <= MAX_ARM
}

pub(super) fn valid_spec(spec: &Spec) -> bool {
    valid_shape(spec.trench_width, spec.arm_length)
        && (0..=3).contains(&spec.arm_bend)
        && spec.balk_width.is_finite()
        && spec.balk_width >= 0.0
        && spec.azimuth_deg.is_finite()
        && spec.origin_x.is_finite()
        && spec.origin_y.is_finite()
}

/// Grid turned clockwise by azimuth: local u = east, v = north at 0° (`TrenchLShape.cpp:51-62`).
#[derive(Debug, Clone, Copy)]
pub(super) struct Frame {
    c: f64,
    s: f64,
    ox: f64,
    oy: f64,
}

impl Frame {
    pub(super) fn new(azimuth_deg: f64, origin_x: f64, origin_y: f64) -> Self {
        let rad = azimuth_deg * std::f64::consts::PI / 180.0;
        Self { c: rad.cos(), s: rad.sin(), ox: origin_x, oy: origin_y }
    }

    pub(super) fn world(&self, u: f64, v: f64) -> [f64; 2] {
        [u * self.c + v * self.s + self.ox, -u * self.s + v * self.c + self.oy]
    }

    pub(super) fn local(&self, x: f64, y: f64) -> [f64; 2] {
        let (dx, dy) = (x - self.ox, y - self.oy);
        [dx * self.c - dy * self.s, dx * self.s + dy * self.c]
    }

    fn ex(&self) -> [f64; 2] {
        [self.c, -self.s]
    }

    fn ey(&self) -> [f64; 2] {
        [self.s, self.c]
    }
}

fn l_cell(name: String, corner: [f64; 2], ex: [f64; 2], ey: [f64; 2], arm: f64, width: f64) -> Cell {
    let at = |u: f64, v: f64| -> [f64; 2] {
        [corner[0] + u * ex[0] + v * ey[0], corner[1] + u * ex[1] + v * ey[1]]
    };
    Cell {
        name,
        width,
        arm,
        length: 2.0 * arm - width,
        ring: vec![
            at(0.0, 0.0),
            at(arm, 0.0),
            at(arm, width),
            at(width, width),
            at(width, arm),
            at(0.0, arm),
            at(0.0, 0.0),
        ],
    }
}

/// Builds one L inside the `arm × arm` square from `(u0, v0)` (`TrenchLShape.cpp:80-86`).
pub(super) fn square_l(
    name: String,
    frame: Frame,
    u0: f64,
    v0: f64,
    arm: f64,
    width: f64,
    bend: i32,
) -> Cell {
    let east = bend == 1 || bend == 2;
    let north = bend == 1 || bend == 3;
    let ex = frame.ex();
    let ey = frame.ey();
    let corner = frame.world(if east { u0 + arm } else { u0 }, if north { v0 + arm } else { v0 });
    let vx = if east { [-ex[0], -ex[1]] } else { ex };
    let vy = if north { [-ey[0], -ey[1]] } else { ey };
    l_cell(name, corner, vx, vy, arm, width)
}

pub(crate) fn polygon_of(cell: &Cell) -> Polygon<f64> {
    Polygon::new(
        LineString::from(
            cell.ring
                .iter()
                .map(|p| Coord { x: p[0], y: p[1] })
                .collect::<Vec<_>>(),
        ),
        Vec::new(),
    )
}

/// Validates a closed 7-point L-shaped cell (`TrenchLShape.cpp:153-181`).
#[must_use]
pub fn valid_cell(cell: &Cell) -> bool {
    let (w, a) = (cell.width, cell.arm);
    if cell.ring.len() != 7 || !valid_shape(w, a) || (cell.length - (2.0 * a - w)).abs() > TOLERANCE {
        return false;
    }
    if cell.ring.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) {
        return false;
    }
    let p = &cell.ring;
    if (p[6][0] - p[0][0]).hypot(p[6][1] - p[0][1]) > TOLERANCE {
        return false;
    }
    let expected = [a, w, a - w, a - w, w, a];
    let mut unit = [[0.0_f64; 2]; 6];
    for i in 0..6 {
        let (dx, dy) = (p[i + 1][0] - p[i][0], p[i + 1][1] - p[i][1]);
        let len = dx.hypot(dy);
        if (len - expected[i]).abs() > TOLERANCE {
            return false;
        }
        unit[i] = [dx / len, dy / len];
    }
    let corner = |i: usize, dot: bool| -> f64 {
        let d = unit[i];
        let e = unit[(i + 1) % 6];
        if dot { d[0] * e[0] + d[1] * e[1] } else { d[0] * e[1] - d[1] * e[0] }
    };
    let turn = if corner(0, false) > 0.0 { 1.0 } else { -1.0 };
    for i in 0..6 {
        let expected_turn = if i == 2 { -turn } else { turn };
        if corner(i, true).abs() > TOLERANCE || (corner(i, false) - expected_turn).abs() > TOLERANCE {
            return false;
        }
    }
    true
}

/// Builds a manual `rows × cols` L-shaped trench grid (`TrenchLShape.cpp:183-200`).
#[must_use]
pub fn build(spec: &Spec) -> Vec<Cell> {
    if !valid_spec(spec) || spec.rows <= 0 || spec.cols <= 0 {
        return Vec::new();
    }
    let (rows, cols) = (spec.rows as usize, spec.cols as usize);
    if rows > MAX_CELLS / cols {
        return Vec::new();
    }
    let frame = Frame::new(spec.azimuth_deg, spec.origin_x, spec.origin_y);
    let step = spec.arm_length + spec.balk_width;
    let mut out = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for col in 0..cols {
            let cell = square_l(
                format!("{}{}", spec.name_prefix, out.len() + 1),
                frame,
                (col as f64) * step,
                (r as f64) * step,
                spec.arm_length,
                spec.trench_width,
                spec.arm_bend,
            );
            if !valid_cell(&cell) {
                return Vec::new();
            }
            out.push(cell);
        }
    }
    out
}

/// `TrenchLShape.cpp::squareL` — 15 m × 15 m 칸 안에서 바깥 모서리 방향(0..=3)에 따른 6각 ㄱ·ㄴ자 폴리곤 생성
#[must_use]
pub fn build_lshape_ring(
    u0: f64,
    v0: f64,
    arm: f64,
    width: f64,
    bend: u8,
    grid_step: Option<f64>,
) -> Vec<[f64; 2]> {
    if width <= 0.0 || arm <= 0.0 || width >= arm {
        return Vec::new();
    }
    let (u_base, v_base) = if let Some(step) = grid_step.filter(|&s| s > 0.0) {
        ((u0 / step).round() * step, (v0 / step).round() * step)
    } else {
        (u0, v0)
    };
    let east = bend == 1 || bend == 2;
    let north = bend == 1 || bend == 3;
    let cx = if east { u_base + arm } else { u_base };
    let cy = if north { v_base + arm } else { v_base };
    let sx = if east { -1.0 } else { 1.0 };
    let sy = if north { -1.0 } else { 1.0 };
    let at = |du: f64, dv: f64| -> [f64; 2] { [cx + du * sx, cy + dv * sy] };
    vec![at(0.0, 0.0), at(arm, 0.0), at(arm, width), at(width, width), at(width, arm), at(0.0, arm), at(0.0, 0.0)]
}

/// C++ `KaTrenchDialog::alignToGridIntersections(QList<QgsFeature> &trenches, double gridInterval = 10.0) -> int`
pub fn align_trenches_to_grid_intersections(trenches: &mut [Vec<[f64; 2]>], grid_interval_m: f64) -> usize {
    let step = grid_interval_m.max(1.0);
    let mut moved_count = 0usize;
    for ring in trenches.iter_mut() {
        let Some(&origin) = ring.first() else { continue };
        let dx = (origin[0] / step).round() * step - origin[0];
        let dy = (origin[1] / step).round() * step - origin[1];
        if dx.hypot(dy) > 1e-6 {
            for pt in ring.iter_mut() {
                pt[0] += dx;
                pt[1] += dy;
            }
            moved_count += 1;
        }
    }
    moved_count
}

#[cfg(test)]
#[path = "trench_lshape_tests.rs"]
mod tests;
