//! 지도 위 투영 격자를 그린다 — C++ `KaShellGridControls` / `LayoutService::applySurveyFrameGrid`.

use eframe::egui::{self, FontId, Pos2, Rect, Stroke};

use strata_canvas2d::viewport::ViewportTransform;

use super::gui_tab_map_consts::{ShellGridConfig, SHELL_GRID_SWATCHES};
use super::gui_tab_map_format::{
    grid_band_border, grid_band_fill, grid_band_ink, grid_band_rects, GRID_BAND_PX,
};
use super::gui_tab_map_geom::{
    grid_dash_segments, grid_label_text, grid_line_stride,
    grid_stroke_for, nice_grid_step_meters, s2w, w2s,
};
/// Picks a `1-2-5` decade integer stride so grid labels maintain `min_px` spacing while staying
/// anchored to world multiples (`idx.rem_euclid(stride) == 0`, pan-invariant — zero edge-pop flicker).
pub(crate) fn nice_label_stride(step_px: f32, min_px: f32) -> i64 {
    if !step_px.is_finite() || step_px <= 0.0 || step_px >= min_px {
        return 1;
    }
    let need = (min_px / step_px).ceil();
    let mut mag = 1_i64;
    while (mag as f32) * 10.0 < need && mag < 1_000_000 {
        mag *= 10;
    }
    for mult in [1_i64, 2, 5, 10] {
        let s = mag.saturating_mul(mult);
        if (s as f32) >= need {
            return s;
        }
    }
    mag.saturating_mul(10)
}

pub fn paint_projected_grid(
    p: &egui::Painter,
    rect: Rect,
    vp: &ViewportTransform,
    cfg: &ShellGridConfig,
    origin: [f64; 2],
    is_geo: bool,
    labels: bool,
) {
    let ink = SHELL_GRID_SWATCHES[cfg.color_idx.min(2)].0;
    let stroke = grid_stroke_for(cfg, ink);
    let world_tl = s2w(rect, vp, rect.left_top());
    let world_br = s2w(rect, vp, rect.right_bottom());
    let min_wx = world_tl[0].min(world_br[0]);
    let max_wx = world_tl[0].max(world_br[0]);
    let min_wy = world_tl[1].min(world_br[1]);
    let max_wy = world_tl[1].max(world_br[1]);
    let turned = cfg.rotation_deg.abs() > 1e-3;
    let step = if cfg.step_m > 0.0 {
        cfg.step_m
    } else {
        nice_grid_step_meters(120.0 * vp.meters_per_pixel.max(1e-9))
    };
    if !step.is_finite() || step <= 0.0 {
        return;
    }
    let span = (max_wx - min_wx).max(max_wy - min_wy);
    let stride = grid_line_stride(span, step, 80);
    let draw_step = step * stride as f64;
    if !draw_step.is_finite() || draw_step <= 0.0 {
        return;
    }
    let (ix0, ix1) = ((min_wx / draw_step).floor() as i64, (max_wx / draw_step).ceil() as i64);
    let (iy0, iy1) = ((min_wy / draw_step).floor() as i64, (max_wy / draw_step).ceil() as i64);
    if ix1.saturating_sub(ix0) > 256 || iy1.saturating_sub(iy0) > 256 {
        return;
    }
    let [origin_x, origin_y] = origin;

    for ix in ix0..=ix1 {
        let gx = ix as f64 * draw_step;
        let sx = w2s(rect, vp, [gx, min_wy]).x;
        if sx >= rect.left() && sx <= rect.right() {
            for seg in grid_dash_segments(
                Pos2::new(sx, rect.top() + GRID_BAND_PX),
                Pos2::new(sx, rect.bottom()),
                cfg.dash_idx,
                stroke.width,
            ) {
                p.line_segment(seg, stroke);
            }
        }
    }
    for iy in iy0..=iy1 {
        let gy = iy as f64 * draw_step;
        let sy = w2s(rect, vp, [min_wx, gy]).y;
        if sy >= rect.top() && sy <= rect.bottom() {
            for seg in grid_dash_segments(
                Pos2::new(rect.left() + GRID_BAND_PX, sy),
                Pos2::new(rect.right(), sy),
                cfg.dash_idx,
                stroke.width,
            ) {
                p.line_segment(seg, stroke);
            }
        }
    }
    if !labels || is_geo {
        return;
    }

    let (top_band, left_band) = grid_band_rects(rect);
    p.rect_filled(top_band, 0.0, grid_band_fill());
    p.rect_filled(left_band, 0.0, grid_band_fill());
    p.line_segment(
        [
            Pos2::new(rect.left() + GRID_BAND_PX, rect.top() + GRID_BAND_PX),
            Pos2::new(rect.right(), rect.top() + GRID_BAND_PX),
        ],
        Stroke::new(1.0, grid_band_border()),
    );
    p.line_segment(
        [
            Pos2::new(rect.left() + GRID_BAND_PX, rect.top() + GRID_BAND_PX),
            Pos2::new(rect.left() + GRID_BAND_PX, rect.bottom()),
        ],
        Stroke::new(1.0, grid_band_border()),
    );

    let band_font = FontId::monospace(10.0);
    let step_px = (draw_step / vp.meters_per_pixel.max(1e-9)) as f32;
    let x_chars = grid_label_text(ix0 as f64 * draw_step - origin_x, origin_x, draw_step, turned)
        .chars()
        .count()
        .max(grid_label_text(ix1 as f64 * draw_step - origin_x, origin_x, draw_step, turned).chars().count());
    let x_stride = nice_label_stride(step_px, (x_chars as f32 * 6.0 + 10.0).max(36.0));
    let y_stride = nice_label_stride(step_px, 22.0);

    for ix in ix0..=ix1 {
        if ix.rem_euclid(x_stride) != 0 {
            continue;
        }
        let gx = ix as f64 * draw_step;
        let sx = w2s(rect, vp, [gx, max_wy]).x;
        if sx >= rect.left() + GRID_BAND_PX && sx <= rect.right() {
            let lbl = grid_label_text(gx - origin_x, origin_x, draw_step, turned);
            p.text(
                Pos2::new(sx + 2.0, rect.top() + 9.0),
                egui::Align2::LEFT_CENTER,
                lbl,
                band_font.clone(),
                grid_band_ink(),
            );
        }
    }
    for iy in iy0..=iy1 {
        if iy.rem_euclid(y_stride) != 0 {
            continue;
        }
        let gy = iy as f64 * draw_step;
        let sy = w2s(rect, vp, [min_wx, gy]).y;
        if sy >= rect.top() + GRID_BAND_PX && sy <= rect.bottom() {
            let lbl = grid_label_text(gy - origin_y, origin_y, draw_step, turned);
            p.text(
                Pos2::new(rect.left() + GRID_BAND_PX / 2.0, sy),
                egui::Align2::CENTER_CENTER,
                lbl,
                band_font.clone(),
                grid_band_ink(),
            );
        }
    }
}
