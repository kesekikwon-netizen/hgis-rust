//! DEM bilinear sampling, real DEM mesh construction, and 3D vector helpers
//! (`target/cpp-ref/src/core/Terrain3dService.cpp:163-216`).

use crate::terrain3d_camera::TERRAIN3D_MAX_EDGE_CAP;

pub const HGIS_DEM_NODATA_VAL: f32 = -9999.0;

const MIN_EXTENT_M: f64 = 1e-3;
const MAX_EXTENT_M: f64 = 1e8;

/// RGBA texture draped across a DEM surface (row-major, top-left = NW corner).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerrainDrapeTexture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Real DEM surface input for `render_real_terrain3d`.
///
/// `extent_w_m` (east-west) and `extent_h_m` (north-south) must be projected ground metres
/// computed by the caller (e.g. via `strata_engine::Transformer` / work CRS); this crate
/// never applies degree-to-metre approximations. `dem` is row-major top-down (row 0 = north,
/// col 0 = west) with at least `grid_w * grid_h` elements.
#[derive(Debug, Clone, Copy)]
pub struct TerrainSurfaceInput<'a> {
    pub dem: &'a [f32],
    pub grid_w: usize,
    pub grid_h: usize,
    pub extent_w_m: f64,
    pub extent_h_m: f64,
    pub no_data: Option<f32>,
    pub drape: Option<&'a TerrainDrapeTexture>,
}

/// Built 3D terrain mesh in local projected metres centered at the DEM midpoint
/// (`target/cpp-ref/src/core/Terrain3dService.h:26-34`).
#[derive(Debug, Clone)]
pub(crate) struct TerrainMesh3D {
    pub cols: usize,
    pub rows: usize,
    /// `[mx, my, mz]` in local projected metres (+X east, +Y north, +Z exaggerated relative elevation).
    pub positions: Vec<[f64; 3]>,
    /// Texture coordinates `[u, v]` in `[0, 1]^2` (`u`: W->E, `v`: N->S image top-down).
    pub uvs: Vec<[f32; 2]>,
    /// `true` when the vertex has valid finite elevation (not NoData).
    pub valid: Vec<bool>,
    pub mesh_z_max_m: f64,
    pub extent_w_m: f64,
    pub extent_h_m: f64,
}

/// Returns `true` when `v` is non-finite or matches the caller's explicit `no_data` sentinel
/// (`Terrain3dService.cpp:103-104`).
#[must_use]
pub(crate) fn is_nodata_elevation(v: f32, no_data: Option<f32>) -> bool {
    if !v.is_finite() {
        return true;
    }
    if let Some(nd) = no_data {
        if nd.is_finite() {
            let tol = 1e-4_f32.max(nd.abs() * 1e-6_f32);
            return (v - nd).abs() <= tol;
        }
    }
    false
}

/// Compute aspect-preserving subsampled mesh dimensions capped at `max_edge.clamp(2, TERRAIN3D_MAX_EDGE_CAP)`.
pub(crate) fn subsample_dims(grid_w: usize, grid_h: usize, max_edge: usize) -> (usize, usize) {
    let max_e = max_edge.clamp(2, TERRAIN3D_MAX_EDGE_CAP);
    let longest = grid_w.max(grid_h);
    if longest <= max_e {
        (grid_w, grid_h)
    } else {
        let scale = max_e as f64 / longest as f64;
        let c = (grid_w as f64 * scale).round().clamp(2.0, max_e as f64) as usize;
        let r = (grid_h as f64 * scale).round().clamp(2.0, max_e as f64) as usize;
        (c, r)
    }
}

/// Build a 3D mesh strictly from the caller's real DEM elevations (`Terrain3dService.cpp:163-216`).
///
/// Subsamples proportionally up to `max_edge.clamp(2, TERRAIN3D_MAX_EDGE_CAP)`, preserves
/// NoData flags without clamping them to fake elevations, and returns `None` if fewer than 3
/// valid vertices exist or inputs violate finite/bounds/overflow guards.
#[must_use]
pub(crate) fn build_terrain_mesh(
    input: &TerrainSurfaceInput<'_>,
    max_edge: usize,
    z_exaggeration: f32,
) -> Option<TerrainMesh3D> {
    let needed_cells = input.grid_w.checked_mul(input.grid_h)?;
    if input.grid_w < 2
        || input.grid_h < 2
        || input.dem.len() < needed_cells
        || !(input.extent_w_m.is_finite()
            && (MIN_EXTENT_M..=MAX_EXTENT_M).contains(&input.extent_w_m))
        || !(input.extent_h_m.is_finite()
            && (MIN_EXTENT_M..=MAX_EXTENT_M).contains(&input.extent_h_m))
    {
        return None;
    }

    let (cols, rows) = subsample_dims(input.grid_w, input.grid_h, max_edge);
    let n_verts = cols.checked_mul(rows)?;
    let mut elevations_m = vec![f32::NAN; n_verts];
    let mut valid = vec![false; n_verts];
    let mut z_min_m = f32::INFINITY;
    let mut z_max_m = f32::NEG_INFINITY;
    let mut valid_count = 0usize;

    for r in 0..rows {
        let v = r as f64 / (rows - 1) as f64;
        let iy = ((v * (input.grid_h - 1) as f64).round() as usize).min(input.grid_h - 1);
        for c in 0..cols {
            let u = c as f64 / (cols - 1) as f64;
            let ix = ((u * (input.grid_w - 1) as f64).round() as usize).min(input.grid_w - 1);
            let raw = input.dem[iy * input.grid_w + ix];
            if !is_nodata_elevation(raw, input.no_data) {
                let idx = r * cols + c;
                elevations_m[idx] = raw;
                valid[idx] = true;
                z_min_m = z_min_m.min(raw);
                z_max_m = z_max_m.max(raw);
                valid_count += 1;
            }
        }
    }

    if valid_count < 3 || !z_min_m.is_finite() || !z_max_m.is_finite() {
        return None;
    }

    let zf = if z_exaggeration.is_finite() && z_exaggeration > 0.05 {
        f64::from(z_exaggeration).clamp(0.05, 100.0)
    } else {
        1.0
    };
    let mesh_z_max_m = (f64::from(z_max_m) - f64::from(z_min_m)) * zf;
    if !mesh_z_max_m.is_finite() {
        return None;
    }

    let mut positions = vec![[0.0_f64; 3]; n_verts];
    let mut uvs = vec![[0.0_f32; 2]; n_verts];
    for r in 0..rows {
        let v = r as f64 / (rows - 1) as f64;
        let my = (0.5 - v) * input.extent_h_m;
        for c in 0..cols {
            let u = c as f64 / (cols - 1) as f64;
            let mx = (u - 0.5) * input.extent_w_m;
            let idx = r * cols + c;
            let mz = if valid[idx] {
                (f64::from(elevations_m[idx]) - f64::from(z_min_m)) * zf
            } else {
                0.0
            };
            positions[idx] = [mx, my, mz];
            uvs[idx] = [u as f32, v as f32];
        }
    }

    Some(TerrainMesh3D {
        cols,
        rows,
        positions,
        uvs,
        valid,
        mesh_z_max_m,
        extent_w_m: input.extent_w_m,
        extent_h_m: input.extent_h_m,
    })
}

/// C++ `SectionProfileExtractor::sampleDemBilinear` — 2x2 bilinear elevation sampling with overflow, finite, and NoData guards.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn sample_dem_bilinear(
    dem_grid: &[f32],
    width: usize,
    height: usize,
    grid_min_x: f64,
    grid_min_y: f64,
    cell_size: f64,
    target_x: f64,
    target_y: f64,
    strict_nodata: bool,
) -> f32 {
    let Some(needed) = width.checked_mul(height) else {
        return HGIS_DEM_NODATA_VAL;
    };
    if width < 2
        || height < 2
        || dem_grid.len() < needed
        || !grid_min_x.is_finite()
        || !grid_min_y.is_finite()
        || !(cell_size.is_finite() && cell_size > 0.0)
        || !target_x.is_finite()
        || !target_y.is_finite()
    {
        return HGIS_DEM_NODATA_VAL;
    }
    let gx = (target_x - grid_min_x) / cell_size;
    let gy = (target_y - grid_min_y) / cell_size;
    let max_x = (width - 1) as f64;
    let max_y = (height - 1) as f64;
    if !(gx.is_finite() && gy.is_finite() && gx >= 0.0 && gy >= 0.0 && gx <= max_x && gy <= max_y)
    {
        return HGIS_DEM_NODATA_VAL;
    }
    let c0 = (gx.floor() as usize).min(width - 2);
    let r0 = (gy.floor() as usize).min(height - 2);
    let c1 = c0 + 1;
    let r1 = r0 + 1;
    let tx = (gx - c0 as f64).clamp(0.0, 1.0) as f32;
    let ty = (gy - r0 as f64).clamp(0.0, 1.0) as f32;

    let z00 = dem_grid[r0 * width + c0];
    let z10 = dem_grid[r0 * width + c1];
    let z01 = dem_grid[r1 * width + c0];
    let z11 = dem_grid[r1 * width + c1];
    let corners = [z00, z10, z01, z11];
    let is_valid = |v: f32| v.is_finite() && v > HGIS_DEM_NODATA_VAL + 1.0;

    if strict_nodata {
        if corners.iter().any(|&v| !is_valid(v)) {
            return HGIS_DEM_NODATA_VAL;
        }
    } else {
        let valid_vals: Vec<f32> = corners.iter().copied().filter(|&v| is_valid(v)).collect();
        if valid_vals.len() < 2 {
            return HGIS_DEM_NODATA_VAL;
        }
        if valid_vals.len() < 4 {
            let fallback = valid_vals[0];
            let f00 = if is_valid(z00) { z00 } else { fallback };
            let f10 = if is_valid(z10) { z10 } else { fallback };
            let f01 = if is_valid(z01) { z01 } else { fallback };
            let f11 = if is_valid(z11) { z11 } else { fallback };
            return f00 * (1.0 - tx) * (1.0 - ty)
                + f10 * tx * (1.0 - ty)
                + f01 * (1.0 - tx) * ty
                + f11 * tx * ty;
        }
    }

    z00 * (1.0 - tx) * (1.0 - ty) + z10 * tx * (1.0 - ty) + z01 * (1.0 - tx) * ty + z11 * tx * ty
}

#[inline]
pub(crate) fn dot3_f64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub(crate) fn sub3_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub(crate) fn cross3_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
pub(crate) fn normalize3_f64(v: [f64; 3]) -> [f64; 3] {
    let len = v[0].hypot(v[1]).hypot(v[2]);
    if !len.is_finite() || len <= 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}
