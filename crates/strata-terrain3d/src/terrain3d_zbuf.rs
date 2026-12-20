//! Perspective-correct (`1/z`) triangle Z-buffer rasterizer and premultiplied-alpha
//! bilinear RGBA drape sampler.
//!
//! Perspective-correct attribute interpolation follows Heckbert & Moreton (1991) / OpenGL §14.6.1.
//! Bilinear sampling matches `target/cpp-ref/src/core/Terrain3dService.cpp:60-80` with
//! Porter-Duff premultiplied alpha. Near-plane clipping and mesh emission live in the private
//! sibling submodule `terrain3d_zbuf_clip.rs`. Cost: O(covered triangle bbox pixels).

#[path = "terrain3d_zbuf_clip.rs"]
mod clip;

pub(crate) use clip::{rasterize_terrain_mesh, CamVertex};

use crate::terrain3d_dem::TerrainDrapeTexture;

#[derive(Debug, Clone, Copy)]
pub(crate) struct ScreenVertex {
    pub sx: f32,
    pub sy: f32,
    pub cz: f32,
    pub u: f32,
    pub v: f32,
    pub shade: f32,
    pub base_rgb: [f32; 3],
}

pub(crate) struct RasterTarget<'a> {
    pub buf: &'a mut [u8],
    pub zbuf: &'a mut [f32],
    pub w: usize,
    pub h: usize,
}

#[inline]
fn texel_rgba(tex: &TerrainDrapeTexture, x: usize, y: usize) -> [f32; 4] {
    let off = (y * tex.width + x) * 4;
    [
        f32::from(tex.rgba[off]),
        f32::from(tex.rgba[off + 1]),
        f32::from(tex.rgba[off + 2]),
        f32::from(tex.rgba[off + 3]),
    ]
}

/// Bilinearly sample a top-down RGBA drape texture at `(u, v) in [0, 1]^2`
/// (`Terrain3dService.cpp:60-80`) using premultiplied alpha so transparent borders stay clean.
#[inline]
pub(crate) fn sample_drape_bilinear(tex: &TerrainDrapeTexture, u: f32, v: f32) -> [f32; 4] {
    if !u.is_finite() || !v.is_finite() {
        return [140.0, 150.0, 140.0, 255.0];
    }
    let Some(min_bytes) = tex
        .width
        .checked_mul(tex.height)
        .and_then(|n| n.checked_mul(4))
    else {
        return [140.0, 150.0, 140.0, 255.0];
    };
    if tex.width == 0 || tex.height == 0 || tex.rgba.len() < min_bytes {
        return [140.0, 150.0, 140.0, 255.0];
    }
    if tex.width == 1 && tex.height == 1 {
        return texel_rgba(tex, 0, 0);
    }
    let fx = u.clamp(0.0, 1.0) * (tex.width.saturating_sub(1) as f32);
    let fy = v.clamp(0.0, 1.0) * (tex.height.saturating_sub(1) as f32);
    let x0 = (fx.floor() as usize).min(tex.width - 1);
    let y0 = (fy.floor() as usize).min(tex.height - 1);
    let x1 = (x0 + 1).min(tex.width - 1);
    let y1 = (y0 + 1).min(tex.height - 1);
    let tx = (fx - x0 as f32).clamp(0.0, 1.0);
    let ty = (fy - y0 as f32).clamp(0.0, 1.0);

    let a = texel_rgba(tex, x0, y0);
    let b = texel_rgba(tex, x1, y0);
    let c = texel_rgba(tex, x0, y1);
    let d = texel_rgba(tex, x1, y1);
    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;

    let aa = a[3] / 255.0;
    let ba = b[3] / 255.0;
    let ca = c[3] / 255.0;
    let da = d[3] / 255.0;
    let alpha = w00 * aa + w10 * ba + w01 * ca + w11 * da;
    if !(alpha.is_finite() && alpha > 1e-6) {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let inv_a = alpha.recip();
    let pr = w00 * a[0] * aa + w10 * b[0] * ba + w01 * c[0] * ca + w11 * d[0] * da;
    let pg = w00 * a[1] * aa + w10 * b[1] * ba + w01 * c[1] * ca + w11 * d[1] * da;
    let pb = w00 * a[2] * aa + w10 * b[2] * ba + w01 * c[2] * ca + w11 * d[2] * da;
    [
        (pr * inv_a).clamp(0.0, 255.0),
        (pg * inv_a).clamp(0.0, 255.0),
        (pb * inv_a).clamp(0.0, 255.0),
        (alpha * 255.0).clamp(0.0, 255.0),
    ]
}

fn vertex_finite_positive_z(p: ScreenVertex) -> bool {
    p.sx.is_finite()
        && p.sy.is_finite()
        && p.cz.is_finite()
        && p.cz > 0.0
        && p.u.is_finite()
        && p.v.is_finite()
        && p.shade.is_finite()
        && p.base_rgb.iter().all(|c| c.is_finite())
}

/// Rasterize one projected triangle with fail-closed `f64` barycentrics, bounds checks,
/// and perspective-correct `1/z` depth, UV, and shading.
pub(crate) fn rasterize_triangle_perspective(
    target: &mut RasterTarget<'_>,
    tri: [ScreenVertex; 3],
    drape: Option<&TerrainDrapeTexture>,
) {
    if target.w == 0 || target.h == 0 {
        return;
    }
    let Some(pixels) = target.w.checked_mul(target.h) else {
        return;
    };
    let Some(bytes) = pixels.checked_mul(4) else {
        return;
    };
    if target.zbuf.len() < pixels || target.buf.len() < bytes {
        return;
    }
    let [p0, p1, p2] = tri;
    if !(vertex_finite_positive_z(p0)
        && vertex_finite_positive_z(p1)
        && vertex_finite_positive_z(p2))
    {
        return;
    }

    let (x0, y0) = (f64::from(p0.sx), f64::from(p0.sy));
    let (x1, y1) = (f64::from(p1.sx), f64::from(p1.sy));
    let (x2, y2) = (f64::from(p2.sx), f64::from(p2.sy));
    let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
    if !(area.is_finite() && area.abs() >= 1e-4) {
        return;
    }
    let inv_area = area.recip();
    if !inv_area.is_finite() {
        return;
    }

    let min_xf = x0.min(x1).min(x2);
    let max_xf = x0.max(x1).max(x2);
    let min_yf = y0.min(y1).min(y2);
    let max_yf = y0.max(y1).max(y2);
    if !(max_xf >= 0.0 && min_xf < target.w as f64 && max_yf >= 0.0 && min_yf < target.h as f64) {
        return;
    }
    let max_x_u = target.w - 1;
    let max_y_u = target.h - 1;
    let min_x = (min_xf.floor().clamp(0.0, max_x_u as f64) as usize).min(max_x_u);
    let max_x = (max_xf.ceil().clamp(0.0, max_x_u as f64) as usize).min(max_x_u);
    let min_y = (min_yf.floor().clamp(0.0, max_y_u as f64) as usize).min(max_y_u);
    let max_y = (max_yf.ceil().clamp(0.0, max_y_u as f64) as usize).min(max_y_u);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let iz = [
        f64::from(p0.cz).recip(),
        f64::from(p1.cz).recip(),
        f64::from(p2.cz).recip(),
    ];
    if !iz.iter().all(|&v| v.is_finite() && v > 0.0) {
        return;
    }
    let u_iz = [f64::from(p0.u) * iz[0], f64::from(p1.u) * iz[1], f64::from(p2.u) * iz[2]];
    let v_iz = [f64::from(p0.v) * iz[0], f64::from(p1.v) * iz[1], f64::from(p2.v) * iz[2]];
    let s_iz = [f64::from(p0.shade) * iz[0], f64::from(p1.shade) * iz[1], f64::from(p2.shade) * iz[2]];
    let r_iz = [f64::from(p0.base_rgb[0]) * iz[0], f64::from(p1.base_rgb[0]) * iz[1], f64::from(p2.base_rgb[0]) * iz[2]];
    let g_iz = [f64::from(p0.base_rgb[1]) * iz[0], f64::from(p1.base_rgb[1]) * iz[1], f64::from(p2.base_rgb[1]) * iz[2]];
    let b_iz = [f64::from(p0.base_rgb[2]) * iz[0], f64::from(p1.base_rgb[2]) * iz[1], f64::from(p2.base_rgb[2]) * iz[2]];

    for y in min_y..=max_y {
        let py = y as f64 + 0.5;
        let row_idx = y * target.w;
        for x in min_x..=max_x {
            let px = x as f64 + 0.5;
            let w1 = ((px - x0) * (y2 - y0) - (x2 - x0) * (py - y0)) * inv_area;
            let w2 = ((x1 - x0) * (py - y0) - (px - x0) * (y1 - y0)) * inv_area;
            let w0 = 1.0 - w1 - w2;
            if !(w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4) {
                continue;
            }
            let inv_z = w0 * iz[0] + w1 * iz[1] + w2 * iz[2];
            if !(inv_z.is_finite() && inv_z > 1e-12) {
                continue;
            }
            let z = inv_z.recip();
            let z_f32 = z as f32;
            let z_slot = &mut target.zbuf[row_idx + x];
            if !(z.is_finite() && z_f32.is_finite() && z_f32 < *z_slot) {
                continue;
            }
            let shade = ((w0 * s_iz[0] + w1 * s_iz[1] + w2 * s_iz[2]) * z) as f32;
            if !shade.is_finite() {
                continue;
            }
            *z_slot = z_f32;

            let rgb = if let Some(tex) = drape {
                let u = ((w0 * u_iz[0] + w1 * u_iz[1] + w2 * u_iz[2]) * z) as f32;
                let v = ((w0 * v_iz[0] + w1 * v_iz[1] + w2 * v_iz[2]) * z) as f32;
                let [tr, tg, tb, ta] = sample_drape_bilinear(tex, u, v);
                if ta >= 254.5 {
                    [tr * shade, tg * shade, tb * shade]
                } else {
                    let af = (ta / 255.0).clamp(0.0, 1.0);
                    let br = ((w0 * r_iz[0] + w1 * r_iz[1] + w2 * r_iz[2]) * z) as f32;
                    let bg = ((w0 * g_iz[0] + w1 * g_iz[1] + w2 * g_iz[2]) * z) as f32;
                    let bb = ((w0 * b_iz[0] + w1 * b_iz[1] + w2 * b_iz[2]) * z) as f32;
                    [
                        (tr * af + br * (1.0 - af)) * shade,
                        (tg * af + bg * (1.0 - af)) * shade,
                        (tb * af + bb * (1.0 - af)) * shade,
                    ]
                }
            } else {
                let br = ((w0 * r_iz[0] + w1 * r_iz[1] + w2 * r_iz[2]) * z) as f32;
                let bg = ((w0 * g_iz[0] + w1 * g_iz[1] + w2 * g_iz[2]) * z) as f32;
                let bb = ((w0 * b_iz[0] + w1 * b_iz[1] + w2 * b_iz[2]) * z) as f32;
                [br * shade, bg * shade, bb * shade]
            };

            let off = (row_idx + x) * 4;
            target.buf[off..off + 4].copy_from_slice(&[
                rgb[0].round().clamp(0.0, 255.0) as u8,
                rgb[1].round().clamp(0.0, 255.0) as u8,
                rgb[2].round().clamp(0.0, 255.0) as u8,
                255,
            ]);
        }
    }
}
