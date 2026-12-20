//! Real-DEM CPU 3D terrain renderer with perspective-correct UV draping
//! (`target/cpp-ref/src/core/Terrain3dService.cpp:163-420`).

use crate::terrain3d_camera::{
    CameraBasis, OrbitCamera3D, TERRAIN3D_MAX_EDGE, TERRAIN3D_PAPER_BG_RGBA,
};
use crate::terrain3d_dem::{
    build_terrain_mesh, cross3_f64, dot3_f64, normalize3_f64, sub3_f64, TerrainDrapeTexture,
    TerrainMesh3D, TerrainSurfaceInput, HGIS_DEM_NODATA_VAL,
};
use crate::terrain3d_mesh_raster::rasterize_terrain_mesh;
use crate::terrain3d_zbuf::{RasterTarget, ScreenVertex};

fn valid_drape_texture(drape: Option<&TerrainDrapeTexture>) -> Option<&TerrainDrapeTexture> {
    let tex = drape?;
    let min_bytes = tex
        .width
        .checked_mul(tex.height)
        .and_then(|n| n.checked_mul(4))?;
    if tex.width > 0 && tex.height > 0 && tex.rgba.len() >= min_bytes {
        Some(tex)
    } else {
        None
    }
}

fn fill_paper_background(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) {
        px.copy_from_slice(&TERRAIN3D_PAPER_BG_RGBA);
    }
}

fn mesh_max_radius(mesh: &TerrainMesh3D) -> f64 {
    let mut max_r = 0.0_f64;
    for (idx, &p) in mesh.positions.iter().enumerate() {
        if mesh.valid[idx] {
            let r = dot3_f64(p, p).sqrt();
            if r.is_finite() {
                max_r = max_r.max(r);
            }
        }
    }
    max_r.max(1e-3)
}

/// Accumulate smooth vertex normals over valid triangles only (`Terrain3dService.cpp:283-307`).
fn compute_vertex_normals(mesh: &TerrainMesh3D) -> Vec<[f64; 3]> {
    let n = mesh.positions.len();
    let mut acc = vec![[0.0_f64; 3]; n];
    let cols = mesh.cols;
    let rows = mesh.rows;
    for r in 0..rows.saturating_sub(1) {
        for c in 0..cols.saturating_sub(1) {
            let i0 = r * cols + c;
            let i1 = i0 + 1;
            let i2 = i0 + cols;
            let i3 = i2 + 1;
            for [a, b, d] in [[i0, i2, i1], [i1, i2, i3]] {
                if !mesh.valid[a] || !mesh.valid[b] || !mesh.valid[d] {
                    continue;
                }
                let pa = mesh.positions[a];
                let pb = mesh.positions[b];
                let pd = mesh.positions[d];
                let nrm = cross3_f64(sub3_f64(pb, pa), sub3_f64(pd, pa));
                if dot3_f64(nrm, nrm) < 1e-18 {
                    continue;
                }
                for k in [a, b, d] {
                    acc[k][0] += nrm[0];
                    acc[k][1] += nrm[1];
                    acc[k][2] += nrm[2];
                }
            }
        }
    }
    for v in &mut acc {
        *v = normalize3_f64(*v);
    }
    acc
}

/// Subtle directional lighting for draped imagery (`Terrain3dService.cpp:54-57`).
#[inline]
fn paper_shade(ndotl: f64) -> f32 {
    (0.86 + 0.14 * ndotl.max(0.0)).clamp(0.82, 1.0) as f32
}

/// Stronger directional hillshade for untextured DEM relief while staying paper-bright.
#[inline]
fn relief_shade(ndotl: f64) -> f32 {
    (0.58 + 0.42 * ndotl.max(0.0)).clamp(0.45, 1.0) as f32
}

/// Hypsometric base colour for untextured DEM (`Terrain3dService.cpp:331-334`).
#[inline]
fn hypsometric_rgb(ht: f32) -> [f32; 3] {
    let t = ht.clamp(0.0, 1.0);
    [70.0 + 90.0 * t, 110.0 + 70.0 * t, 70.0 + 40.0 * (1.0 - t)]
}

/// Render a real DEM surface with optional perspective-correct draped RGBA texture
/// (`Terrain3dService.cpp:163-420`, `max_edge = 160`, `FOV = 50°`).
#[must_use]
pub fn render_real_terrain3d(
    input: &TerrainSurfaceInput<'_>,
    cam: &OrbitCamera3D,
    out_w: u32,
    out_h: u32,
) -> Vec<u8> {
    render_real_terrain3d_with_max_edge(input, cam, out_w, out_h, TERRAIN3D_MAX_EDGE)
}

/// Render a real DEM surface with a caller-selected mesh edge cap (`max_edge`).
#[must_use]
pub fn render_real_terrain3d_with_max_edge(
    input: &TerrainSurfaceInput<'_>,
    cam: &OrbitCamera3D,
    out_w: u32,
    out_h: u32,
    max_edge: usize,
) -> Vec<u8> {
    let w = out_w as usize;
    let h = out_h as usize;
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut buf = vec![0_u8; w * h * 4];
    fill_paper_background(&mut buf);

    let Some(mesh) = build_terrain_mesh(input, max_edge, cam.z_exaggeration) else {
        return buf;
    };

    let max_r = mesh_max_radius(&mesh);
    let basis = CameraBasis::from_orbit(
        cam,
        mesh.extent_w_m,
        mesh.extent_h_m,
        mesh.mesh_z_max_m,
        max_r,
        w,
        h,
    );
    let normals = compute_vertex_normals(&mesh);
    let light = normalize3_f64([-0.45, -0.35, 0.82]); // Terrain3dService.cpp:282
    let drape = valid_drape_texture(input.drape);
    let z_span = f64::from(mesh.z_max_m) - f64::from(mesh.z_min_m);

    let mut verts = vec![None; mesh.positions.len()];
    for idx in 0..mesh.positions.len() {
        if !mesh.valid[idx] {
            continue;
        }
        let Some([sx, sy, cz]) = basis.project(mesh.positions[idx]) else {
            continue;
        };
        let ndotl = dot3_f64(normals[idx], light);
        let shade = if drape.is_some() {
            paper_shade(ndotl)
        } else {
            relief_shade(ndotl)
        };
        let ht = if z_span > 1e-5 {
            ((f64::from(mesh.elevations_m[idx]) - f64::from(mesh.z_min_m)) / z_span) as f32
        } else {
            0.0
        };
        verts[idx] = Some(ScreenVertex {
            sx: sx as f32,
            sy: sy as f32,
            cz: cz as f32,
            u: mesh.uvs[idx][0],
            v: mesh.uvs[idx][1],
            shade,
            base_rgb: hypsometric_rgb(ht),
        });
    }

    let mut zbuf = vec![f32::INFINITY; w * h];
    let mut target = RasterTarget {
        buf: &mut buf,
        zbuf: &mut zbuf,
        w,
        h,
    };
    rasterize_terrain_mesh(&mut target, &mesh, &verts, drape);
    buf
}

/// Project a local-metre world coordinate `[mx, my, mz]` using the exact camera basis of
/// `render_real_terrain3d`, returning `[sx, sy, cz]` in pixels and camera depth metres.
#[must_use]
pub fn project_surface_point(
    input: &TerrainSurfaceInput<'_>,
    cam: &OrbitCamera3D,
    out_w: u32,
    out_h: u32,
    world_xyz: [f64; 3],
) -> Option<[f64; 3]> {
    if out_w == 0 || out_h == 0 {
        return None;
    }
    let mesh = build_terrain_mesh(input, TERRAIN3D_MAX_EDGE, cam.z_exaggeration)?;
    let max_r = mesh_max_radius(&mesh);
    let basis = CameraBasis::from_orbit(
        cam,
        mesh.extent_w_m,
        mesh.extent_h_m,
        mesh.mesh_z_max_m,
        max_r,
        out_w as usize,
        out_h as usize,
    );
    basis.project(world_xyz)
}

/// Backwards-compatible wrapper forwarding `f64` DEM grids to `render_real_terrain3d`
/// with zero synthetic terrain fabrication.
#[must_use]
pub fn render_terrain3d_rgba(
    dem: &[f64],
    grid_w: usize,
    grid_h: usize,
    cam: &OrbitCamera3D,
    out_w: u32,
    out_h: u32,
) -> Vec<u8> {
    let dem_f32: Vec<f32> = dem
        .iter()
        .map(|&v| {
            if !v.is_finite() || v <= f64::from(HGIS_DEM_NODATA_VAL) + 1.0 {
                f32::NAN
            } else {
                v as f32
            }
        })
        .collect();
    let extent_w_m = (grid_w.saturating_sub(1).max(1) as f64) * 10.0;
    let extent_h_m = (grid_h.saturating_sub(1).max(1) as f64) * 10.0;
    let input = TerrainSurfaceInput {
        dem: &dem_f32,
        grid_w,
        grid_h,
        extent_w_m,
        extent_h_m,
        no_data: Some(HGIS_DEM_NODATA_VAL),
        drape: None,
    };
    render_real_terrain3d(&input, cam, out_w, out_h)
}
