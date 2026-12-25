//! Cartographic color palettes, planar `EPSG:5179` graticule, compact north indicator,
//! and dynamic metric scale bar for the interactive Korea region boundary map.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use strata_types::theme_tokens::AppThemeKind;

use crate::gui_theme_fonts::ui_colors;

use super::super::geom::RegionMapViewport;

/// Theme-aware cartographic palette with clear sea/land contrast and muted multi-tone land fills.
#[derive(Clone, Copy)]
pub(super) struct RegionMapPalette {
    pub(super) sea_bg: Color32,
    pub(super) grid_stroke: Stroke,
    pub(super) context_fill: Color32,
    pub(super) context_stroke: Stroke,
    pub(super) land_tones: [Color32; 6],
    pub(super) land_stroke: Stroke,
    pub(super) label_ink: Color32,
    pub(super) pill_bg: Color32,
    pub(super) leader_stroke: Stroke,
}

impl RegionMapPalette {
    /// Returns the cartographic palette matching the active `AppThemeKind`.
    pub(super) fn for_active_theme() -> Self {
        match ui_colors::active_theme() {
            AppThemeKind::Dark => Self {
                sea_bg: Color32::from_rgb(0x0B, 0x14, 0x20),
                grid_stroke: Stroke::new(0.7, Color32::from_rgba_unmultiplied(120, 155, 195, 28)),
                context_fill: Color32::from_rgb(0x1C, 0x22, 0x2B),
                context_stroke: Stroke::new(0.75, Color32::from_rgba_unmultiplied(130, 148, 170, 56)),
                land_tones: [
                    Color32::from_rgb(0x27, 0x31, 0x3D),
                    Color32::from_rgb(0x2D, 0x35, 0x40),
                    Color32::from_rgb(0x24, 0x2E, 0x39),
                    Color32::from_rgb(0x31, 0x38, 0x42),
                    Color32::from_rgb(0x28, 0x33, 0x3D),
                    Color32::from_rgb(0x2E, 0x34, 0x3E),
                ],
                land_stroke: Stroke::new(1.0, Color32::from_rgba_unmultiplied(195, 205, 220, 92)),
                label_ink: Color32::from_rgb(0xF0, 0xF2, 0xF7),
                pill_bg: Color32::from_rgba_unmultiplied(19, 22, 29, 232),
                leader_stroke: Stroke::new(0.85, Color32::from_rgba_unmultiplied(200, 210, 224, 145)),
            },
            AppThemeKind::White => Self {
                sea_bg: Color32::from_rgb(0xDA, 0xE8, 0xF5),
                grid_stroke: Stroke::new(0.7, Color32::from_rgba_unmultiplied(59, 98, 138, 36)),
                context_fill: Color32::from_rgb(0xEC, 0xEE, 0xEB),
                context_stroke: Stroke::new(0.75, Color32::from_rgba_unmultiplied(107, 114, 128, 72)),
                land_tones: [
                    Color32::from_rgb(0xF6, 0xF4, 0xEE),
                    Color32::from_rgb(0xEF, 0xEC, 0xE2),
                    Color32::from_rgb(0xE8, 0xED, 0xE6),
                    Color32::from_rgb(0xF2, 0xEE, 0xE5),
                    Color32::from_rgb(0xE9, 0xED, 0xF0),
                    Color32::from_rgb(0xF0, 0xEC, 0xE7),
                ],
                land_stroke: Stroke::new(1.0, Color32::from_rgba_unmultiplied(71, 85, 105, 115)),
                label_ink: Color32::from_rgb(0x11, 0x18, 0x27),
                pill_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 238),
                leader_stroke: Stroke::new(0.85, Color32::from_rgba_unmultiplied(71, 85, 105, 155)),
            },
            AppThemeKind::Gray => Self {
                sea_bg: Color32::from_rgb(0x25, 0x30, 0x3B),
                grid_stroke: Stroke::new(0.7, Color32::from_rgba_unmultiplied(190, 210, 230, 34)),
                context_fill: Color32::from_rgb(0x3B, 0x41, 0x4A),
                context_stroke: Stroke::new(0.75, Color32::from_rgba_unmultiplied(205, 214, 225, 64)),
                land_tones: [
                    Color32::from_rgb(0x53, 0x5B, 0x66),
                    Color32::from_rgb(0x5C, 0x64, 0x70),
                    Color32::from_rgb(0x4E, 0x58, 0x63),
                    Color32::from_rgb(0x61, 0x67, 0x71),
                    Color32::from_rgb(0x54, 0x5F, 0x69),
                    Color32::from_rgb(0x5B, 0x62, 0x6D),
                ],
                land_stroke: Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 235, 242, 112)),
                label_ink: Color32::from_rgb(0xF6, 0xF7, 0xF9),
                pill_bg: Color32::from_rgba_unmultiplied(54, 59, 67, 235),
                leader_stroke: Stroke::new(0.85, Color32::from_rgba_unmultiplied(225, 232, 240, 158)),
            },
        }
    }
}

/// Deterministic tone index (`0..6`) keeping neighboring Korean provinces visually distinct.
pub(super) fn tone_index(name: &str) -> usize {
    match name {
        "서울" => 4,
        "인천" => 1,
        "경기" => 0,
        "강원" => 2,
        "충북" => 3,
        "충남" => 5,
        "세종" => 4,
        "대전" => 1,
        "전북" => 0,
        "전남" | "전남·광주" => 2,
        "광주" => 4,
        "경북" => 1,
        "대구" => 5,
        "울산" => 3,
        "경남" => 0,
        "부산" => 4,
        "제주" => 2,
        other => {
            let mut h: u32 = 2_166_136_261;
            for b in other.as_bytes() {
                h ^= u32::from(*b);
                h = h.wrapping_mul(16_777_619);
            }
            (h as usize) % 6
        }
    }
}

/// Paints the subtle planar `EPSG:5179` background grid lines (zero extra PROJ calls).
pub(super) fn paint_sea_grid(
    p: &egui::Painter,
    rect: Rect,
    vp: &RegionMapViewport,
    pal: &RegionMapPalette,
) {
    let sw = vp.pos_to_world(rect, Pos2::new(rect.left(), rect.bottom()));
    let ne = vp.pos_to_world(rect, Pos2::new(rect.right(), rect.top()));
    let span_m = (ne[0] - sw[0]).abs().max((ne[1] - sw[1]).abs());
    let step_m = if span_m > 350_000.0 {
        100_000.0
    } else if span_m > 120_000.0 {
        50_000.0
    } else if span_m > 30_000.0 {
        10_000.0
    } else {
        2_000.0
    };
    let start_x = (sw[0] / step_m).floor() * step_m;
    let mut x = start_x;
    while x <= ne[0] {
        let sx = vp.world_to_pos(rect, [x, sw[1]]).x;
        if sx > rect.left() && sx < rect.right() {
            p.line_segment([Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())], pal.grid_stroke);
        }
        x += step_m;
    }
    let start_y = (sw[1] / step_m).floor() * step_m;
    let mut y = start_y;
    while y <= ne[1] {
        let sy = vp.world_to_pos(rect, [sw[0], y]).y;
        if sy > rect.top() && sy < rect.bottom() {
            p.line_segment([Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)], pal.grid_stroke);
        }
        y += step_m;
    }
}

/// Paints a compact `N` north badge (top-left) and dynamic metric scale bar (bottom-left).
pub(super) fn paint_map_hud(
    p: &egui::Painter,
    rect: Rect,
    vp: &RegionMapViewport,
    hover_active: bool,
) {
    let badge_bg = ui_colors::surface();
    let badge_alpha = Color32::from_rgba_unmultiplied(badge_bg.r(), badge_bg.g(), badge_bg.b(), 225);

    // Top-left compact north indicator.
    if rect.width() > 140.0 && rect.height() > 120.0 {
        let nr = Rect::from_min_size(Pos2::new(rect.left() + 8.0, rect.top() + 8.0), Vec2::new(24.0, 32.0));
        p.rect(nr, 4.0, badge_alpha, Stroke::new(1.0, ui_colors::border()), egui::StrokeKind::Inside);
        let top = Pos2::new(nr.center().x, nr.top() + 5.0);
        let left = Pos2::new(nr.center().x - 5.0, nr.top() + 16.0);
        let right = Pos2::new(nr.center().x + 5.0, nr.top() + 16.0);
        let mid = Pos2::new(nr.center().x, nr.top() + 13.5);
        p.add(egui::Shape::convex_polygon(vec![top, right, mid, left], ui_colors::gold_bright(), Stroke::NONE));
        p.text(Pos2::new(nr.center().x, nr.bottom() - 7.0), egui::Align2::CENTER_CENTER, "N", FontId::proportional(9.5), ui_colors::ink_muted());
    }

    // Bottom-left metric scale bar (slides slightly upward when hover pill occupies bottom edge).
    let mpp = vp.vp.meters_per_pixel.max(1e-3);
    let steps_m = [500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0, 20_000.0, 50_000.0, 100_000.0, 200_000.0];
    let chosen_m = steps_m
        .iter()
        .copied()
        .find(|&m| {
            let px = m / mpp;
            (40.0..=112.0).contains(&px)
        })
        .unwrap_or(100_000.0);
    let bar_w = ((chosen_m / mpp) as f32).clamp(32.0, 120.0);
    let label = if chosen_m < 1_000.0 {
        format!("{:.0} m", chosen_m)
    } else {
        format!("{:.0} km", chosen_m / 1_000.0)
    };
    let galley = p.layout_no_wrap(label, FontId::proportional(9.5), ui_colors::ink_muted());
    let total_w = bar_w + galley.size().x + 16.0;
    let bot_offset = if hover_active { 46.0 } else { 24.0 };
    if rect.width() > total_w + 64.0 && rect.height() > 90.0 {
        let sr = Rect::from_min_size(Pos2::new(rect.left() + 8.0, rect.bottom() - bot_offset), Vec2::new(total_w, 17.0));
        p.rect(sr, 3.0, badge_alpha, Stroke::new(1.0, ui_colors::border()), egui::StrokeKind::Inside);
        let y_line = sr.bottom() - 5.0;
        let x0 = sr.left() + 6.0;
        let x1 = x0 + bar_w;
        let tick = Stroke::new(1.1, ui_colors::ink());
        p.line_segment([Pos2::new(x0, y_line), Pos2::new(x1, y_line)], tick);
        p.line_segment([Pos2::new(x0, y_line - 4.0), Pos2::new(x0, y_line)], tick);
        p.line_segment([Pos2::new(x1, y_line - 4.0), Pos2::new(x1, y_line)], tick);
        p.galley(Pos2::new(x1 + 5.0, sr.center().y - galley.size().y * 0.5), galley, ui_colors::ink_muted());
    }
}
