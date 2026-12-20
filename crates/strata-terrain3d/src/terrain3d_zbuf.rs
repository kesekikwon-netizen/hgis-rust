//! Perspective-correct (`1/z`) triangle Z-buffer rasterizer and bilinear RGBA drape sampler.
//!
//! Perspective-correct attribute interpolation follows Heckbert & Moreton (1991) / OpenGL §14.6.1:
//! interpolate `1/cz`, `u/cz`, `v/cz`, and `shade/cz` linearly in screen barycentrics, then
//! divide by `1/cz` per covered pixel. Bilinear texel sampling matches
//! `target/cpp-ref/src/core/Terrain3dService.cpp:60-80`. Cost: O(covered triangle bbox pixels).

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
/// (`Terrain3dService.cpp:60-80`, where `v = 0` is north/top and `v = 1` is south/bottom).
#[inline]
pub(crate) fn sample_drape_bilinear(tex: &TerrainDrapeTexture, u: f32, v: f32) -> [f32; 4] {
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
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;

    let a = texel_rgba(tex, x0, y0);
    let b = texel_rgba(tex, x1, y0);
    let c = texel_rgba(tex, x0, y1);
    let d = texel_rgba(tex, x1, y1);
    let omt_x = 1.0 - tx;
    let omt_y = 1.0 - ty;

    let mut out = [0.0_f32; 4];
    for ch in 0..4 {
        let top = a[ch] * omt_x + b[ch] * tx;
        let bot = c[ch] * omt_x + d[ch] * tx;
        out[ch] = top * omt_y + bot * ty;
    }
    out
}

/// Rasterize one projected triangle with perspective-correct `1/z` depth, UV, and shading.
pub(crate) fn rasterize_triangle_perspective(
    target: &mut RasterTarget<'_>,
    tri: [ScreenVertex; 3],
    drape: Option<&TerrainDrapeTexture>,
) {
    let [p0, p1, p2] = tri;
    if !(p0.cz > 0.0 && p1.cz > 0.0 && p2.cz > 0.0)
        || !p0.sx.is_finite()
        || !p1.sx.is_finite()
        || !p2.sx.is_finite()
        || !p0.sy.is_finite()
        || !p1.sy.is_finite()
        || !p2.sy.is_finite()
    {
        return;
    }
    let area = (p1.sx - p0.sx) * (p2.sy - p0.sy) - (p2.sx - p0.sx) * (p1.sy - p0.sy);
    if area.abs() < 1e-4 {
        return;
    }
    let min_xf = p0.sx.min(p1.sx).min(p2.sx);
    let max_xf = p0.sx.max(p1.sx).max(p2.sx);
    let min_yf = p0.sy.min(p1.sy).min(p2.sy);
    let max_yf = p0.sy.max(p1.sy).max(p2.sy);
    if max_xf < 0.0 || min_xf >= target.w as f32 || max_yf < 0.0 || min_yf >= target.h as f32 {
        return;
    }
    let max_x_lim = target.w.saturating_sub(1) as f32;
    let max_y_lim = target.h.saturating_sub(1) as f32;
    let min_x = min_xf.floor().clamp(0.0, max_x_lim) as usize;
    let max_x = max_xf.ceil().clamp(0.0, max_x_lim) as usize;
    let min_y = min_yf.floor().clamp(0.0, max_y_lim) as usize;
    let max_y = max_yf.ceil().clamp(0.0, max_y_lim) as usize;

    let inv_area = area.recip();
    let iz = [p0.cz.recip(), p1.cz.recip(), p2.cz.recip()];
    let u_iz = [p0.u * iz[0], p1.u * iz[1], p2.u * iz[2]];
    let v_iz = [p0.v * iz[0], p1.v * iz[1], p2.v * iz[2]];
    let s_iz = [p0.shade * iz[0], p1.shade * iz[1], p2.shade * iz[2]];
    let r_iz = [p0.base_rgb[0] * iz[0], p1.base_rgb[0] * iz[1], p2.base_rgb[0] * iz[2]];
    let g_iz = [p0.base_rgb[1] * iz[0], p1.base_rgb[1] * iz[1], p2.base_rgb[1] * iz[2]];
    let b_iz = [p0.base_rgb[2] * iz[0], p1.base_rgb[2] * iz[1], p2.base_rgb[2] * iz[2]];

    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        let row_idx = y * target.w;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let w1 = ((px - p0.sx) * (p2.sy - p0.sy) - (p2.sx - p0.sx) * (py - p0.sy)) * inv_area;
            let w2 = ((p1.sx - p0.sx) * (py - p0.sy) - (px - p0.sx) * (p1.sy - p0.sy)) * inv_area;
            let w0 = 1.0 - w1 - w2;
            if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                continue;
            }
            let inv_z = w0 * iz[0] + w1 * iz[1] + w2 * iz[2];
            if inv_z <= 1e-12 {
                continue;
            }
            let z = inv_z.recip();
            let z_slot = &mut target.zbuf[row_idx + x];
            if z >= *z_slot {
                continue;
            }
            *z_slot = z;

            let shade = (w0 * s_iz[0] + w1 * s_iz[1] + w2 * s_iz[2]) * z;
            let rgb = if let Some(tex) = drape {
                let u = (w0 * u_iz[0] + w1 * u_iz[1] + w2 * u_iz[2]) * z;
                let v = (w0 * v_iz[0] + w1 * v_iz[1] + w2 * v_iz[2]) * z;
                let [tr, tg, tb, ta] = sample_drape_bilinear(tex, u, v);
                if ta >= 254.5 {
                    [tr * shade, tg * shade, tb * shade]
                } else {
                    let af = (ta / 255.0).clamp(0.0, 1.0);
                    let br = (w0 * r_iz[0] + w1 * r_iz[1] + w2 * r_iz[2]) * z;
                    let bg = (w0 * g_iz[0] + w1 * g_iz[1] + w2 * g_iz[2]) * z;
                    let bb = (w0 * b_iz[0] + w1 * b_iz[1] + w2 * b_iz[2]) * z;
                    [
                        (tr * af + br * (1.0 - af)) * shade,
                        (tg * af + bg * (1.0 - af)) * shade,
                        (tb * af + bb * (1.0 - af)) * shade,
                    ]
                }
            } else {
                let br = (w0 * r_iz[0] + w1 * r_iz[1] + w2 * r_iz[2]) * z;
                let bg = (w0 * g_iz[0] + w1 * g_iz[1] + w2 * g_iz[2]) * z;
                let bb = (w0 * b_iz[0] + w1 * b_iz[1] + w2 * b_iz[2]) * z;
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
