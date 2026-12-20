//! Terrain mesh triangle emission with strict NoData masking
//! (`target/cpp-ref/src/core/Terrain3dService.cpp:197-207`).

use crate::terrain3d_dem::{TerrainDrapeTexture, TerrainMesh3D};
use crate::terrain3d_zbuf::{rasterize_triangle_perspective, RasterTarget, ScreenVertex};

/// Rasterize all valid triangles of `mesh` into `target`, skipping any triangle
/// that touches a NoData vertex or a vertex behind the camera near plane.
pub(crate) fn rasterize_terrain_mesh(
    target: &mut RasterTarget<'_>,
    mesh: &TerrainMesh3D,
    verts: &[Option<ScreenVertex>],
    drape: Option<&TerrainDrapeTexture>,
) {
    let cols = mesh.cols;
    let rows = mesh.rows;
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
                if let (Some(va), Some(vb), Some(vd)) = (verts[a], verts[b], verts[d]) {
                    rasterize_triangle_perspective(target, [va, vb, vd], drape);
                }
            }
        }
    }
}
