//! Single-plane Sutherland-Hodgman near-plane clipping (`cz >= near_z`) and NoData-masked
//! terrain mesh triangle emission (`target/cpp-ref/src/core/Terrain3dService.cpp:197-207`).
//!
//! Algorithm: Sutherland & Hodgman (1974) single-plane clip into stack `[CamVertex; 4]` (zero
//! heap allocations, emitting 1-2 triangles per straddling input triangle).

use crate::terrain3d_camera::CameraBasis;
use crate::terrain3d_dem::{TerrainDrapeTexture, TerrainMesh3D};
use crate::terrain3d_zbuf::{rasterize_triangle_perspective, RasterTarget, ScreenVertex};

#[derive(Debug, Clone, Copy)]
pub(crate) struct CamVertex {
    pub cx: f64,
    pub cy: f64,
    pub cz: f64,
    pub u: f32,
    pub v: f32,
    pub shade: f32,
    pub base_rgb: [f32; 3],
}

fn lerp_near_vertex(a: CamVertex, b: CamVertex, near_z: f64) -> CamVertex {
    let denom = b.cz - a.cz;
    let t = if denom.abs() > 1e-12 {
        ((near_z - a.cz) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let tf = t as f32;
    CamVertex {
        cx: a.cx + (b.cx - a.cx) * t,
        cy: a.cy + (b.cy - a.cy) * t,
        cz: near_z,
        u: a.u + (b.u - a.u) * tf,
        v: a.v + (b.v - a.v) * tf,
        shade: a.shade + (b.shade - a.shade) * tf,
        base_rgb: [
            a.base_rgb[0] + (b.base_rgb[0] - a.base_rgb[0]) * tf,
            a.base_rgb[1] + (b.base_rgb[1] - a.base_rgb[1]) * tf,
            a.base_rgb[2] + (b.base_rgb[2] - a.base_rgb[2]) * tf,
        ],
    }
}

/// Clip a camera-space triangle against `cz >= near_z` into a stack `[CamVertex; 4]` polygon.
fn clip_triangle_near_plane(tri: [CamVertex; 3], near_z: f64) -> ([CamVertex; 4], usize) {
    let mut out = [tri[0]; 4];
    let mut len = 0usize;
    let mut prev = tri[2];
    let mut prev_in = prev.cz >= near_z;
    for curr in tri {
        let curr_in = curr.cz >= near_z;
        if curr_in {
            if !prev_in && len < 4 {
                out[len] = lerp_near_vertex(prev, curr, near_z);
                len += 1;
            }
            if len < 4 {
                out[len] = curr;
                len += 1;
            }
        } else if prev_in && len < 4 {
            out[len] = lerp_near_vertex(prev, curr, near_z);
            len += 1;
        }
        prev = curr;
        prev_in = curr_in;
    }
    (out, len)
}

fn project_cam_vertex(basis: &CameraBasis, cv: CamVertex) -> Option<ScreenVertex> {
    let [sx, sy, cz] = basis.project_cam([cv.cx, cv.cy, cv.cz])?;
    Some(ScreenVertex {
        sx: sx as f32,
        sy: sy as f32,
        cz: cz as f32,
        u: cv.u,
        v: cv.v,
        shade: cv.shade,
        base_rgb: cv.base_rgb,
    })
}

/// Emit all valid triangles of `mesh` with strict NoData masking and near-plane clipping.
pub(crate) fn rasterize_terrain_mesh(
    target: &mut RasterTarget<'_>,
    mesh: &TerrainMesh3D,
    cam_verts: &[Option<CamVertex>],
    basis: &CameraBasis,
    drape: Option<&TerrainDrapeTexture>,
) {
    let (cols, rows) = (mesh.cols, mesh.rows);
    for r in 0..rows.saturating_sub(1) {
        for c in 0..cols.saturating_sub(1) {
            let i0 = r * cols + c;
            let i1 = i0 + 1;
            let i2 = i0 + cols;
            let i3 = i2 + 1;
            // Winding matches C++ Terrain3dService.cpp:204 (CCW viewed from +Z).
            for [a, b, d] in [[i0, i2, i1], [i1, i2, i3]] {
                if !mesh.valid[a] || !mesh.valid[b] || !mesh.valid[d] {
                    continue;
                }
                let (Some(ca), Some(cb), Some(cd)) = (cam_verts[a], cam_verts[b], cam_verts[d])
                else {
                    continue;
                };
                if ca.cz >= basis.near_z && cb.cz >= basis.near_z && cd.cz >= basis.near_z {
                    if let (Some(sa), Some(sb), Some(sd)) = (
                        project_cam_vertex(basis, ca),
                        project_cam_vertex(basis, cb),
                        project_cam_vertex(basis, cd),
                    ) {
                        rasterize_triangle_perspective(target, [sa, sb, sd], drape);
                    }
                } else if ca.cz >= basis.near_z || cb.cz >= basis.near_z || cd.cz >= basis.near_z {
                    let (clipped, count) = clip_triangle_near_plane([ca, cb, cd], basis.near_z);
                    for k in 1..count.saturating_sub(1) {
                        if let (Some(s0), Some(s1), Some(s2)) = (
                            project_cam_vertex(basis, clipped[0]),
                            project_cam_vertex(basis, clipped[k]),
                            project_cam_vertex(basis, clipped[k + 1]),
                        ) {
                            rasterize_triangle_perspective(target, [s0, s1, s2], drape);
                        }
                    }
                }
            }
        }
    }
}
