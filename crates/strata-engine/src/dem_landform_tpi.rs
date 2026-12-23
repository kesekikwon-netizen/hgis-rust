//! Pure terrain-metric kernels for DEM landform classification (`dem_landform.rs`):
//! - Clamped-3x3 Horn (1981) edge slope fallback (`gdaldem slope -compute_edges` convention).
//! - Weiss (2001) Topographic Position Index (`TPI = z - mean_neighbors(R)`) using mean-centered
//!   `O(w * h)` 2D integral images and symmetric border cropping so planar slopes give `TPI = 0`.
//! - 6-class landform classification + 1-pass 3x3 majority mode speckle filter.

/// Meso-scale TPI neighborhood radius in metres (Weiss 2001 valley/ridge landform scale).
pub(super) const TPI_RADIUS_M: f64 = 300.0;
/// Below this global TPI std-dev (metres), terrain is treated as flat (avoids noise on plains).
const FLAT_SD_EPS_M: f64 = 0.5;
/// Standardized TPI threshold (`+/- 0.75 * sd`) separating valleys and ridges from slopes/plains.
const TPI_NORM_CUTOFF: f64 = 0.75;

/// Computes clamped-3x3 Horn (1981) slope in degrees for valid DEM cells where strict 3x3
/// `slope_degrees` returned `NaN` (raster edges or cells adjacent to NoData).
pub(super) fn fill_edge_slopes(heights: &[f32], slopes: &mut [f32], w: usize, h: usize, cell: f64) {
    let denom = 8.0 * cell;
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let center = heights[row + x];
            if !center.is_finite() || slopes[row + x].is_finite() {
                continue;
            }
            let sample = |dx: isize, dy: isize| -> f64 {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    return f64::from(center);
                }
                let v = heights[ny as usize * w + nx as usize];
                if v.is_finite() { f64::from(v) } else { f64::from(center) }
            };
            let (a, b, c) = (sample(-1, -1), sample(0, -1), sample(1, -1));
            let (d, f) = (sample(-1, 0), sample(1, 0));
            let (g, hh, i) = (sample(-1, 1), sample(0, 1), sample(1, 1));
            let dzdx = ((c + 2.0 * f + i) - (a + 2.0 * d + g)) / denom;
            let dzdy = ((g + 2.0 * hh + i) - (a + 2.0 * b + c)) / denom;
            #[allow(clippy::cast_possible_truncation)]
            {
                slopes[row + x] = dzdx.hypot(dzdy).atan().to_degrees() as f32;
            }
        }
    }
}

/// Computes Weiss (2001) TPI with symmetric border cropping + 2-pass `sd` over `stat_box`.
pub(super) fn compute_tpi(heights: &[f32], w: usize, h: usize, cell: f64, stat_box: [usize; 4]) -> (Vec<f32>, f64) {
    let (mut sum_all, mut cnt_all) = (0.0_f64, 0_usize);
    for &z in heights {
        if z.is_finite() {
            sum_all += f64::from(z);
            cnt_all += 1;
        }
    }
    if cnt_all < 5 {
        return (vec![f32::NAN; w * h], 0.0);
    }
    #[allow(clippy::cast_precision_loss)]
    let mean_z = sum_all / cnt_all as f64;
    let pw = w + 1;
    let mut pref_sum = vec![0.0_f64; pw * (h + 1)];
    let mut pref_cnt = vec![0_u32; pw * (h + 1)];
    for y in 0..h {
        let (mut rs, mut rc) = (0.0_f64, 0_u32);
        for x in 0..w {
            let z = heights[y * w + x];
            if z.is_finite() {
                rs += f64::from(z) - mean_z;
                rc += 1;
            }
            let dst = (y + 1) * pw + (x + 1);
            let above = y * pw + (x + 1);
            pref_sum[dst] = pref_sum[above] + rs;
            pref_cnt[dst] = pref_cnt[above] + rc;
        }
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let r = (TPI_RADIUS_M / cell).round().clamp(2.0, 24.0) as usize;
    let mut tpi = vec![f32::NAN; w * h];
    for y in 0..h {
        let ry = r.min(y).min(h - 1 - y);
        let (y0, y1) = (y - ry, y + ry + 1);
        for x in 0..w {
            let z = heights[y * w + x];
            if !z.is_finite() {
                continue;
            }
            let rx = r.min(x).min(w - 1 - x);
            if rx == 0 && ry == 0 {
                tpi[y * w + x] = 0.0;
                continue;
            }
            let (x0, x1) = (x - rx, x + rx + 1);
            let box_sum = pref_sum[y1 * pw + x1] - pref_sum[y0 * pw + x1] - pref_sum[y1 * pw + x0] + pref_sum[y0 * pw + x0];
            let box_cnt = (pref_cnt[y1 * pw + x1] + pref_cnt[y0 * pw + x0])
                - (pref_cnt[y0 * pw + x1] + pref_cnt[y1 * pw + x0]);
            if box_cnt >= 5 {
                let dz = f64::from(z) - mean_z;
                let nbr_mean = (box_sum - dz) / f64::from(box_cnt - 1);
                #[allow(clippy::cast_possible_truncation)]
                {
                    tpi[y * w + x] = (dz - nbr_mean) as f32;
                }
            } else {
                tpi[y * w + x] = 0.0;
            }
        }
    }
    let sd = tpi_std_dev(&tpi, w, stat_box).unwrap_or_else(|| tpi_std_dev(&tpi, w, [0, 0, w, h]).unwrap_or(0.0));
    (tpi, sd)
}

fn tpi_std_dev(tpi: &[f32], w: usize, [x0, y0, x1, y1]: [usize; 4]) -> Option<f64> {
    let (mut sum, mut n) = (0.0_f64, 0_usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let v = tpi[y * w + x];
            if v.is_finite() {
                sum += f64::from(v);
                n += 1;
            }
        }
    }
    if n < 5 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let mean = sum / n as f64;
    let mut sq = 0.0_f64;
    for y in y0..y1 {
        for x in x0..x1 {
            let v = tpi[y * w + x];
            if v.is_finite() {
                let d = f64::from(v) - mean;
                sq += d * d;
            }
        }
    }
    #[allow(clippy::cast_precision_loss)]
    Some((sq / n as f64).sqrt())
}

/// Classifies valid DEM cells into landform codes `1..=6` and applies a 1-pass 3x3 mode filter.
pub(super) fn classify_and_smooth(heights: &[f32], slopes: &[f32], tpi: &[f32], sd: f64, w: usize, h: usize) -> Vec<u8> {
    let mut raw = vec![0_u8; w * h];
    for idx in 0..(w * h) {
        if !heights[idx].is_finite() {
            continue;
        }
        let tpi_norm = if sd >= FLAT_SD_EPS_M && tpi[idx].is_finite() {
            f64::from(tpi[idx]) / sd
        } else {
            0.0
        };
        raw[idx] = if tpi_norm <= -TPI_NORM_CUTOFF {
            1
        } else if tpi_norm >= TPI_NORM_CUTOFF {
            6
        } else {
            let s = if slopes[idx].is_finite() { f64::from(slopes[idx]) } else { 0.0 };
            if s < 5.0 { 2 } else if s < 12.0 { 3 } else if s < 22.0 { 4 } else { 5 }
        };
    }
    let mut smooth = raw.clone();
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let cur = raw[y * w + x];
            if cur == 0 {
                continue;
            }
            let mut counts = [0_u8; 7];
            for dy in [-1_isize, 0, 1] {
                for dx in [-1_isize, 0, 1] {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let c = raw[(y as isize + dy) as usize * w + (x as isize + dx) as usize];
                    if (1..=6).contains(&c) {
                        counts[usize::from(c)] += 1;
                    }
                }
            }
            if let Some((best, &cnt)) = counts.iter().enumerate().skip(1).max_by_key(|&(_, &v)| v)
                && cnt >= 5
                && best as u8 != cur
            {
                smooth[y * w + x] = best as u8;
            }
        }
    }
    smooth
}
