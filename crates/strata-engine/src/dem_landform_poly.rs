//! Exact orthogonal directed-edge polygonizer for classified DEM landform grids.
//!
//! Converts a 2D class raster (`width * height`, north-up square cells in EPSG:5186) into
//! OGC-valid polygons (exterior shells + nested interior holes) with zero overlap and zero gaps.
//!
//! Algorithm: OGC Simple Features exact pixel-boundary graph tracing.
//! - Each class-`c` pixel emits directed grid edges with the interior on the **world-left**.
//! - Closed loops resolve checkerboard saddle vertices via sharpest world-left turn.
//! - Collinear vertices are collapsed, reducing vertex count while preserving exact geometry.
//! - Hole-to-shell containment tests the doubled integer grid center `(2*px + 1, 2*py + 1)` of
//!   the adjacent non-`c` pixel on the right side of the hole's first edge against doubled even
//!   ring vertices `(2*vx, 2*vy)` — eliminating floating-point and saddle-vertex PIP ambiguity.
//! - Every output polygon passes through prepared `ScopeTest::cut_polygon` (or GEOS
//!   `make_valid_polygon_parts`), splitting diagonally-touching holes into valid simple polygons.
//!
//! Complexity: `O(w * h + H * S)` where `H` is hole count and `S` is shell vertex count per class.

use std::collections::HashMap;

use crate::{make_valid_polygon_parts, EngineError, PolygonRings, ScopeTest};

/// Directed grid edge direction: `0=W (-1,0)`, `1=S (0,+1)`, `2=E (+1,0)`, `3=N (0,-1)`.
const DX: [i32; 4] = [-1, 0, 1, 0];
const DY: [i32; 4] = [0, 1, 0, -1];

struct GridLoop {
    /// Closed ring in integer grid vertex coords (`verts.first() == verts.last()`).
    verts: Vec<[i32; 2]>,
    /// World signed area (`> 0` CCW exterior shell, `< 0` CW interior hole) in grid cell^2 units.
    signed_area_cells: f64,
    /// Bounding box in integer grid vertex coords `[min_x, min_y, max_x, max_y]`.
    bbox: [i32; 4],
    /// Doubled integer grid coordinates `(2*px+1, 2*py+1)` of a pixel guaranteed inside a hole.
    hole_probe_2x: [i32; 2],
}

/// Returns the doubled integer grid center of the non-`c` pixel lying on the world-right side of
/// directed edge `start -> start + (DX[dir], DY[dir])`.
fn right_side_pixel_2x(start: [i32; 2], dir: u8) -> [i32; 2] {
    let [vx, vy] = start;
    match dir {
        0 => [2 * vx - 1, 2 * vy - 1], // W: (x+1,y)->(x,y), non-c pixel is (x, y-1)
        1 => [2 * vx - 1, 2 * vy + 1], // S: (x,y)->(x,y+1), non-c pixel is (x-1, y)
        2 => [2 * vx + 1, 2 * vy + 1], // E: (x,y+1)->(x+1,y+1), non-c pixel is (x, y+1)
        _ => [2 * vx + 1, 2 * vy - 1], // N: (x+1,y+1)->(x+1,y), non-c pixel is (x+1, y)
    }
}

/// Exact integer horizontal ray-cast test for odd-odd `probe_2x` inside an even-even grid ring.
fn odd_point_in_even_ring(probe_2x: [i32; 2], ring: &[[i32; 2]]) -> bool {
    let [px, py] = probe_2x;
    let mut inside = false;
    for pair in ring.windows(2) {
        let (x1, y1) = (pair[0][0] * 2, pair[0][1] * 2);
        let (x2, y2) = (pair[1][0] * 2, pair[1][1] * 2);
        // Orthogonal grid ring: only vertical segments can cross odd `py`.
        if x1 == x2 && x1 > px && ((y1 > py) != (y2 > py)) {
            inside = !inside;
        }
    }
    inside
}

fn emit_class_edges(classes: &[u8], w: usize, h: usize, target: u8) -> HashMap<[i32; 2], u8> {
    let mut out_mask: HashMap<[i32; 2], u8> = HashMap::new();
    let is_target = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 {
            return false;
        }
        let (xu, yu) = (x as usize, y as usize);
        xu < w && yu < h && classes[yu * w + xu] == target
    };
    let mut add = |vx: usize, vy: usize, dir: u8| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let key = [vx as i32, vy as i32];
        *out_mask.entry(key).or_insert(0) |= 1u8 << dir;
    };
    for y in 0..h {
        let yi = y as isize;
        let row = y * w;
        for x in 0..w {
            if classes[row + x] != target {
                continue;
            }
            let xi = x as isize;
            if !is_target(xi, yi - 1) {
                add(x + 1, y, 0); // W
            }
            if !is_target(xi - 1, yi) {
                add(x, y, 1); // S
            }
            if !is_target(xi, yi + 1) {
                add(x, y + 1, 2); // E
            }
            if !is_target(xi + 1, yi) {
                add(x + 1, y + 1, 3); // N
            }
        }
    }
    out_mask
}

fn trace_loops(mut out_mask: HashMap<[i32; 2], u8>) -> Vec<GridLoop> {
    let mut starts: Vec<[i32; 2]> = out_mask.keys().copied().collect();
    starts.sort_unstable();
    let mut loops = Vec::new();
    for start in starts {
        while let Some(&mask) = out_mask.get(&start) {
            if mask == 0 {
                break;
            }
            let first_dir = mask.trailing_zeros() as u8;
            let hole_probe_2x = right_side_pixel_2x(start, first_dir);
            let mut cur = start;
            let mut dir = first_dir;
            let mut raw: Vec<[i32; 2]> = Vec::new();
            loop {
                if let Some(m) = out_mask.get_mut(&cur) {
                    *m &= !(1u8 << dir);
                }
                raw.push(cur);
                cur = [cur[0] + DX[usize::from(dir)], cur[1] + DY[usize::from(dir)]];
                if cur == start {
                    break;
                }
                let next_mask = out_mask.get(&cur).copied().unwrap_or(0);
                // Sharpest world-left turn keeps the class interior strictly to the left.
                let prefs = [(dir + 1) & 3, dir, (dir + 3) & 3, (dir + 2) & 3];
                let Some(next_dir) = prefs.into_iter().find(|&d| (next_mask & (1u8 << d)) != 0) else {
                    break;
                };
                dir = next_dir;
            }
            if raw.len() < 4 || cur != start {
                continue;
            }
            if let Some(gl) = simplify_closed_loop(&raw, hole_probe_2x) {
                loops.push(gl);
            }
        }
    }
    loops
}

fn simplify_closed_loop(raw: &[[i32; 2]], hole_probe_2x: [i32; 2]) -> Option<GridLoop> {
    let n = raw.len();
    let mut verts = Vec::with_capacity(n + 1);
    for i in 0..n {
        let prev = raw[(i + n - 1) % n];
        let curr = raw[i];
        let next = raw[(i + 1) % n];
        let dx1 = curr[0] - prev[0];
        let dy1 = curr[1] - prev[1];
        let dx2 = next[0] - curr[0];
        let dy2 = next[1] - curr[1];
        if dx1 * dy2 != dy1 * dx2 {
            verts.push(curr);
        }
    }
    if verts.len() < 3 {
        return None;
    }
    verts.push(verts[0]);
    // World coordinates have inverted Y (`world_y = top - vy * cell`), so world shoelace area is
    // the negation of grid shoelace area: `> 0` is CCW exterior shell, `< 0` is CW interior hole.
    let mut area2: i64 = 0;
    let mut bbox = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for pair in verts.windows(2) {
        let (x1, y1) = (i64::from(pair[0][0]), i64::from(pair[0][1]));
        let (x2, y2) = (i64::from(pair[1][0]), i64::from(pair[1][1]));
        area2 += x2 * y1 - x1 * y2;
        bbox[0] = bbox[0].min(pair[0][0]);
        bbox[1] = bbox[1].min(pair[0][1]);
        bbox[2] = bbox[2].max(pair[0][0]);
        bbox[3] = bbox[3].max(pair[0][1]);
    }
    if area2 == 0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    Some(GridLoop { verts, signed_area_cells: area2 as f64 * 0.5, bbox, hole_probe_2x })
}

fn to_world_ring(verts: &[[i32; 2]], left: f64, top: f64, cell: f64) -> Vec<[f64; 2]> {
    verts
        .iter()
        .map(|&[vx, vy]| [left + f64::from(vx) * cell, top - f64::from(vy) * cell])
        .collect()
}

/// Grid geometry for `extract_class_polygons`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GridGeom {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) left: f64,
    pub(crate) top: f64,
    pub(crate) cell: f64,
}

/// Extracts OGC-valid world-coordinate polygons (EPSG:5186) for one landform class `target`.
pub(crate) fn extract_class_polygons(
    classes: &[u8],
    geom: GridGeom,
    target: u8,
    scope_test: Option<&ScopeTest>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<PolygonRings>, EngineError> {
    let edges = emit_class_edges(classes, geom.width, geom.height, target);
    if edges.is_empty() {
        return Ok(Vec::new());
    }
    let loops = trace_loops(edges);
    let mut shells: Vec<GridLoop> = Vec::new();
    let mut holes: Vec<GridLoop> = Vec::new();
    for gl in loops {
        if gl.signed_area_cells > 0.0 {
            shells.push(gl);
        } else {
            holes.push(gl);
        }
    }
    // Sort shells ascending by area so the first enclosing shell is guaranteed the tightest parent.
    shells.sort_by(|a, b| a.signed_area_cells.total_cmp(&b.signed_area_cells));
    let mut shell_holes: Vec<Vec<Vec<[i32; 2]>>> = vec![Vec::new(); shells.len()];
    for hole in holes {
        let hole_area = hole.signed_area_cells.abs();
        let [px, py] = hole.hole_probe_2x;
        let parent = shells.iter().enumerate().find(|(_, s)| {
            s.signed_area_cells > hole_area
                && px > s.bbox[0] * 2
                && px < s.bbox[2] * 2
                && py > s.bbox[1] * 2
                && py < s.bbox[3] * 2
                && odd_point_in_even_ring(hole.hole_probe_2x, &s.verts)
        });
        if let Some((idx, _)) = parent {
            shell_holes[idx].push(hole.verts);
        }
    }
    let mut out = Vec::new();
    for (shell, assigned_holes) in shells.into_iter().zip(shell_holes) {
        if cancelled() {
            return Err(EngineError("DEM 지형분류 작업이 취소되었습니다.".to_owned()));
        }
        let mut rings: PolygonRings = Vec::with_capacity(1 + assigned_holes.len());
        rings.push(to_world_ring(&shell.verts, geom.left, geom.top, geom.cell));
        for h in &assigned_holes {
            rings.push(to_world_ring(h, geom.left, geom.top, geom.cell));
        }
        if let Some(test) = scope_test {
            out.extend(test.cut_polygon(&rings)?);
        } else {
            out.extend(make_valid_polygon_parts(&rings)?);
        }
    }
    Ok(out)
}
