//! Source-pixel composite mesh renderer for `picture_layers_paint.rs`.
//!
//! When panning 1 pixel beyond the high-resolution padded crop (`shown`), discarding `shown` for
//! the low-res `overview` flashes the whole viewport blurry. Partitioning `overview.window \ shown.window`
//! in **source-pixel space** into up to 4 disjoint strips (`Top`, `Bottom`, `Left`, `Right`) and
//! projecting each through the exact same `place(&layer.transform) -> PROJ -> w2s` mesh generator
//! gives bit-identical seams, 0 double-blending at any opacity, and 0 corner holes even on rotated
//! scans or cross-CRS warped GeoTIFFs.

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Shape, TextureHandle};
use strata_canvas2d::viewport::ViewportTransform;
use strata_engine::Transformer;

use super::{place, PictureLayer, Wanted};
use crate::gui_tab_map::w2s;

/// Returns whether two `[col, row, cols, rows]` windows share a non-empty intersection.
pub(super) fn windows_intersect(a: [usize; 4], b: [usize; 4]) -> bool {
    let ax1 = a[0].saturating_add(a[2]);
    let ay1 = a[1].saturating_add(a[3]);
    let bx1 = b[0].saturating_add(b[2]);
    let by1 = b[1].saturating_add(b[3]);
    a[0] < bx1 && ax1 > b[0] && a[1] < by1 && ay1 > b[1]
}

/// Partitions `outer \ inner` in source-pixel space into up to 4 exact disjoint sub-windows
/// `(sub_window, uv_rect_inside_outer)`.
pub(crate) fn outer_minus_inner_strips(outer: [usize; 4], inner: [usize; 4]) -> Vec<([usize; 4], Rect)> {
    if outer[2] == 0 || outer[3] == 0 {
        return Vec::new();
    }
    let (ox0, oy0) = (outer[0], outer[1]);
    let (ox1, oy1) = (ox0.saturating_add(outer[2]), oy0.saturating_add(outer[3]));
    let ix0 = inner[0].clamp(ox0, ox1);
    let iy0 = inner[1].clamp(oy0, oy1);
    let ix1 = inner[0].saturating_add(inner[2]).clamp(ox0, ox1);
    let iy1 = inner[1].saturating_add(inner[3]).clamp(oy0, oy1);
    if ix0 >= ix1 || iy0 >= iy1 {
        return vec![(outer, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)))];
    }
    let (ow, oh) = (outer[2] as f32, outer[3] as f32);
    let to_strip = |x0: usize, y0: usize, x1: usize, y1: usize| -> Option<([usize; 4], Rect)> {
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let u0 = (x0 - ox0) as f32 / ow;
        let v0 = (y0 - oy0) as f32 / oh;
        let u1 = (x1 - ox0) as f32 / ow;
        let v1 = (y1 - oy0) as f32 / oh;
        Some(([x0, y0, x1 - x0, y1 - y0], Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u1, v1))))
    };
    let mut out = Vec::with_capacity(4);
    if let Some(s) = to_strip(ox0, oy0, ox1, iy0) { out.push(s); }
    if let Some(s) = to_strip(ox0, iy1, ox1, oy1) { out.push(s); }
    if let Some(s) = to_strip(ox0, iy0, ix0, iy1) { out.push(s); }
    if let Some(s) = to_strip(ix1, iy0, ox1, iy1) { out.push(s); }
    out
}

/// Builds and emits a textured mesh for `sub_window` using `uv_rect` on `texture`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_picture_mesh_uv(
    layer: &PictureLayer,
    sub_window: [usize; 4],
    uv_rect: Rect,
    texture: &TextureHandle,
    p: &egui::Painter,
    rect: Rect,
    viewport: &ViewportTransform,
    work_epsg_opacity: (u32, f32),
) -> bool {
    if sub_window[2] == 0 || sub_window[3] == 0 {
        return false;
    }
    let (work_epsg, opacity) = work_epsg_opacity;
    let carry = match layer.source_epsg.filter(|&epsg| epsg != work_epsg) {
        Some(epsg) => match Transformer::new(epsg, work_epsg) {
            Ok(tr) => Some(tr),
            Err(_) => return false,
        },
        None => None,
    };
    let steps = if carry.is_some() { 8 } else { 1 };
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    let tint = Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha);
    let mut mesh = Mesh::with_texture(texture.id());
    for j in 0..=steps {
        for i in 0..=steps {
            let (fu, fv) = (i as f32 / steps as f32, j as f32 / steps as f32);
            let col = sub_window[0] as f64 + f64::from(fu) * sub_window[2] as f64;
            let row = sub_window[1] as f64 + f64::from(fv) * sub_window[3] as f64;
            let mut xy = place(&layer.transform, col, row);
            if let Some(carry) = &carry {
                let Ok(mapped) = carry.transform(xy) else { return false };
                xy = mapped;
            }
            if !(xy[0].is_finite() && xy[1].is_finite()) { return false; }
            let pos: Pos2 = w2s(rect, viewport, xy);
            if !(pos.x.is_finite() && pos.y.is_finite()) { return false; }
            let u = uv_rect.min.x + uv_rect.width() * fu;
            let v = uv_rect.min.y + uv_rect.height() * fv;
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: Pos2::new(u, v), color: tint });
        }
    }
    let per_row = steps + 1;
    for j in 0..steps {
        for i in 0..steps {
            let a = j * per_row + i;
            mesh.add_triangle(a, a + 1, a + per_row + 1);
            mesh.add_triangle(a, a + per_row + 1, a + per_row);
        }
    }
    p.add(Shape::mesh(mesh));
    true
}

/// Paints `shown` over `overview` using disjoint source-pixel strips around `shown.window`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_picture_composite(
    layer: &PictureLayer,
    shown: (Wanted, &TextureHandle),
    overview: (Wanted, &TextureHandle),
    vis: [usize; 4],
    p: &egui::Painter,
    rect: Rect,
    viewport: &ViewportTransform,
    work_epsg_opacity: (u32, f32),
) {
    for (strip_win, uv) in outer_minus_inner_strips(overview.0.window, shown.0.window) {
        if windows_intersect(strip_win, vis) {
            paint_picture_mesh_uv(layer, strip_win, uv, overview.1, p, rect, viewport, work_epsg_opacity);
        }
    }
    let full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    paint_picture_mesh_uv(layer, shown.0.window, full, shown.1, p, rect, viewport, work_epsg_opacity);
}
