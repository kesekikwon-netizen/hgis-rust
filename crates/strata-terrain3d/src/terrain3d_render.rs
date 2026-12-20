//! Real-DEM CPU 3D terrain renderer with perspective-correct UV draping
//! (`target/cpp-ref/src/core/Terrain3dService.cpp:54-57`, `:163-420`).

use crate::terrain3d_camera::{
    checked_output_dims, CameraBasis, OrbitCamera3D, TERRAIN3D_MAX_EDGE, TERRAIN3D_PAPER_BG_RGBA,
};
use crate::terrain3d_dem::{
    build_terrain_mesh, cross3_f64, dot3_f64, normalize3_f64, sub3_f64, subsample_dims,
    TerrainDrapeTexture, TerrainMesh3D, TerrainSurfaceInput, HGIS_DEM_NODATA_VAL,
};
use crate::terrain3d_zbuf::{rasterize_terrain_mesh, CamVertex, RasterTarget};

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

/// Accumulate smooth vertex normals over valid finite triangles (`Terrain3dService.cpp:283-307`).
pub(crate) fn compute_vertex_normals(mesh: &TerrainMesh3D) -> Vec<[f64; 3]> {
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
                let nlen = nrm[0].hypot(nrm[1]).hypot(nrm[2]);
                if !nlen.is_finite() || nlen <= 1e-12 {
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

/// Soft directional paper lighting (`Terrain3dService.cpp:54-57`, `:306`, `:331`).
#[inline]
fn paper_shade(ndotl: f64) -> f32 {
    (0.86 + 0.14 * ndotl.max(0.0)).clamp(0.82, 1.0) as f32
}

/// Hypsometric base colour for untextured DEM (`Terrain3dService.cpp:331-334`).
#[inline]
fn hypsometric_rgb(ht: f32) -> [f32; 3] {
    let t = ht.clamp(0.0, 1.0);
    [70.0 + 90.0 * t, 110.0 + 70.0 * t, 70.0 + 40.0 * (1.0 - t)]
}

/// Render a real DEM surface with optional perspective-correct draped RGBA texture
/// (`Terrain3dService.cpp:163-420`, `max_edge = 160`, `FOV = 50°`).
///
/// Returns `Vec::new()` when output dimensions are zero or exceed OOM/overflow caps.
#[must_use]
pub fn render_real_terrain3d(
    input: &TerrainSurfaceInput<'_>,
    cam: &OrbitCamera3D,
    out_w: u32,
    out_h: u32,
) -> Vec<u8> {
    let Some((w, h, pixels, bytes)) = checked_output_dims(out_w, out_h) else {
        return Vec::new();
    };
    let mut buf = vec![0_u8; bytes];
    fill_paper_background(&mut buf);

    let Some(mesh) = build_terrain_mesh(input, TERRAIN3D_MAX_EDGE, cam.z_exaggeration) else {
        return buf;
    };

    let basis = CameraBasis::from_mesh(&mesh, cam, w, h);
    let normals = compute_vertex_normals(&mesh);
    let light = normalize3_f64([-0.45, -0.35, 0.82]); // Terrain3dService.cpp:282
    let drape = valid_drape_texture(input.drape);
    let z_span = mesh.mesh_z_max_m.max(1.0); // Terrain3dService.cpp:311

    let mut cam_verts = vec![None; mesh.positions.len()];
    for idx in 0..mesh.positions.len() {
        if !mesh.valid[idx] {
            continue;
        }
        let Some([cx, cy, cz]) = basis.world_to_cam(mesh.positions[idx]) else {
            continue;
        };
        let shade = paper_shade(dot3_f64(normals[idx], light));
        let ht = (mesh.positions[idx][2] / z_span).clamp(0.0, 1.0) as f32;
        cam_verts[idx] = Some(CamVertex {
            cx,
            cy,
            cz,
            u: mesh.uvs[idx][0],
            v: mesh.uvs[idx][1],
            shade,
            base_rgb: hypsometric_rgb(ht),
        });
    }

    let mut zbuf = vec![f32::INFINITY; pixels];
    let mut target = RasterTarget {
        buf: &mut buf,
        zbuf: &mut zbuf,
        w,
        h,
    };
    rasterize_terrain_mesh(&mut target, &mesh, &cam_verts, &basis, drape);
    buf
}

/// Backwards-compatible wrapper forwarding `f64` DEM grids to `render_real_terrain3d`
/// with zero synthetic terrain fabrication and bounded conversion memory.
#[must_use]
pub fn render_terrain3d_rgba(
    dem: &[f64],
    grid_w: usize,
    grid_h: usize,
    cam: &OrbitCamera3D,
    out_w: u32,
    out_h: u32,
) -> Vec<u8> {
    let Some((_, _, _, bytes)) = checked_output_dims(out_w, out_h) else {
        return Vec::new();
    };
    let Some(needed) = grid_w.checked_mul(grid_h) else {
        let mut buf = vec![0_u8; bytes];
        fill_paper_background(&mut buf);
        return buf;
    };
    if grid_w < 2 || grid_h < 2 || dem.len() < needed {
        let mut buf = vec![0_u8; bytes];
        fill_paper_background(&mut buf);
        return buf;
    }

    // Subsample directly to <= TERRAIN3D_MAX_EDGE before converting f64 -> f32 to avoid OOM on large DEMs.
    let (cols, rows) = subsample_dims(grid_w, grid_h, TERRAIN3D_MAX_EDGE);
    let mut dem_f32 = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        let v = r as f64 / (rows - 1) as f64;
        let iy = ((v * (grid_h - 1) as f64).round() as usize).min(grid_h - 1);
        for c in 0..cols {
            let u = c as f64 / (cols - 1) as f64;
            let ix = ((u * (grid_w - 1) as f64).round() as usize).min(grid_w - 1);
            let raw = dem[iy * grid_w + ix];
            if !raw.is_finite() || raw <= f64::from(HGIS_DEM_NODATA_VAL) + 1.0 {
                dem_f32.push(f32::NAN);
            } else {
                dem_f32.push(raw as f32);
            }
        }
    }

    let extent_w_m = (grid_w.saturating_sub(1).max(1) as f64) * 10.0;
    let extent_h_m = (grid_h.saturating_sub(1).max(1) as f64) * 10.0;
    let input = TerrainSurfaceInput {
        dem: &dem_f32,
        grid_w: cols,
        grid_h: rows,
        extent_w_m,
        extent_h_m,
        no_data: Some(HGIS_DEM_NODATA_VAL),
        drape: None,
    };
    render_real_terrain3d(&input, cam, out_w, out_h)
}
