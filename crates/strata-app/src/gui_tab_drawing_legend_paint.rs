//! Screen & print painter for the sheet legend card: swatches, geology/soil categories,
//! proportional heritage badges with shape-colored labels, and the DEM elevation ramp block.

use eframe::egui::{self, text::LayoutJob, Color32, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};
use strata_layout::sheet_heritage::ink_for_badge_rgb;
use strata_layout::sheet_legend_flow::{
    heritage_badge_diam_mm, heritage_badge_digit_pt, heritage_kind_square_mm, legend_body_pt,
    legend_heading_mm, legend_row_height_mm, LEGEND_BADGE_EDGE_MM, LEGEND_FONT_MAX_PT,
    LEGEND_FONT_MIN_PT, LEGEND_PAD_MM, MM_PER_PT,
};
use strata_layout::sheet_legend_layout::{plan_legend_with_dem, LegendLayoutItem, LEGEND_ICON_GAP_MM};

use crate::gui_layer_panel::gui_layer_panel_paint::SwatchKind;
use crate::gui_tab_map::LABEL_FONT_FAMILY;
use crate::ref_vector::data::HeightRamp;
use crate::ref_vector::elevation::height_colour;
use crate::sheet_numbers::Badge;
use crate::topo_download::dem::legend::{height_at, tick_text, ticks};

use super::super::gui_tab_drawing_frame::quantize_screen_font_px;
use super::{IndexedLegendRow, LegendRow};

/// Paper-mm size of the DEM elevation ramp block inside the sheet legend.
pub(super) const SHEET_DEM_W_MM: f64 = 24.0;
pub(super) const SHEET_DEM_BAR_W_MM: f64 = 4.6;
pub(super) const SHEET_DEM_BAR_H_MM: f64 = 22.0;
pub(super) const SHEET_DEM_TOTAL_H_MM: f64 = SHEET_DEM_BAR_H_MM + 9.0;
pub(super) const SHEET_DEM_HEADER: &str = "해발높이 (m)";
pub(super) const SHEET_DEM_NOTE: &str = "비선형 눈금";

pub(super) fn build_layout_items(
    rows: &[IndexedLegendRow],
    badges: &[Badge],
    general_pt: u32,
    heritage_pt: u32,
) -> Vec<LegendLayoutItem> {
    let body_pt = legend_body_pt(general_pt);
    let h_pt = f64::from(heritage_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT));
    rows.iter()
        .map(|indexed| match &indexed.row {
            LegendRow::Layer(_, name) | LegendRow::Category { name, .. } => LegendLayoutItem {
                icon_w_mm: 4.6,
                base_h_mm: legend_row_height_mm(general_pt, heritage_pt, false, None),
                font_pt: body_pt,
                text: name.clone(),
            },
            LegendRow::Kind(_, name) => LegendLayoutItem {
                icon_w_mm: heritage_kind_square_mm(heritage_pt),
                base_h_mm: legend_row_height_mm(general_pt, heritage_pt, true, None),
                font_pt: h_pt,
                text: (*name).to_owned(),
            },
            LegendRow::Site(i) => {
                let (num, name) = badges.get(*i).map_or((1, ""), |b| (b.number, b.name.as_str()));
                LegendLayoutItem {
                    icon_w_mm: heritage_badge_diam_mm(num, heritage_pt),
                    base_h_mm: legend_row_height_mm(general_pt, heritage_pt, true, Some(num)),
                    font_pt: h_pt,
                    text: name.to_owned(),
                }
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_legend_body(
    sheet_p: &egui::Painter,
    desk_clip: Rect,
    leg_r: Rect,
    px_per_mm: f32,
    ink: Color32,
    font_pt: u32,
    heritage_pt: u32,
    rows: &[IndexedLegendRow],
    badges: &[Badge],
    dem: Option<HeightRamp>,
    quantize: bool,
) -> Vec<(String, Rect)> {
    if !px_per_mm.is_finite() || px_per_mm <= 0.0 || !leg_r.is_finite() {
        return Vec::new();
    }
    let mm = px_per_mm;
    let pt_px = |pt: f64| {
        let raw = (pt * MM_PER_PT) as f32 * mm;
        if quantize { quantize_screen_font_px(raw) } else { raw }
    };
    let pad_px = LEGEND_PAD_MM as f32 * mm;
    let gap_px = LEGEND_ICON_GAP_MM as f32 * mm;
    let box_w_mm = f64::from(leg_r.width() / mm);
    let box_h_mm = f64::from(leg_r.height() / mm);
    let heading_mm = legend_heading_mm(font_pt);
    let body_top_mm = heading_mm + 0.8;
    let items = build_layout_items(rows, badges, font_pt, heritage_pt);
    let dem_wh = dem.map(|_| [SHEET_DEM_W_MM, SHEET_DEM_TOTAL_H_MM]);
    let (plan, _, dem_rel) = plan_legend_with_dem(&items, box_w_mm, box_h_mm, heading_mm, dem_wh);

    let body_font = crate::gui_theme_fonts::layout_font(sheet_p.ctx(), pt_px(legend_body_pt(font_pt)));
    let heritage_font = crate::gui_theme_fonts::layout_font(sheet_p.ctx(), pt_px(f64::from(heritage_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT))));
    let bold = FontFamily::Name(LABEL_FONT_FAMILY.into());
    let num_family = if sheet_p.ctx().fonts(|f| f.families().contains(&bold)) { bold } else { FontFamily::Proportional };
    let digit_font = FontId::new(pt_px(heritage_badge_digit_pt(heritage_pt)), num_family);

    let outer_clip = leg_r.intersect(desk_clip);
    let mut painted_rects = Vec::with_capacity(rows.len());
    let mut col_y_px = vec![leg_r.top() + body_top_mm as f32 * mm; plan.col_count.max(1)];
    for placed in &plan.placements {
        let indexed = &rows[placed.item_index];
        let left = leg_r.left() + pad_px + placed.x_mm as f32 * mm;
        let col_w_px = placed.width_mm as f32 * mm;
        let y0 = col_y_px[placed.col].max(leg_r.top() + (body_top_mm + placed.y_mm) as f32 * mm);
        let plan_h_px = placed.height_mm as f32 * mm;
        let single_line = placed.lines.len() <= 1;
        let line_h_px = placed.line_h_mm as f32 * mm;
        let (icon_w_px, font_ref, text_color, text_str) = match &indexed.row {
            LegendRow::Layer(_, name) | LegendRow::Category { name, .. } => (4.6 * mm, &body_font, ink, name.as_str()),
            LegendRow::Kind([r, g, b], name) => (heritage_kind_square_mm(heritage_pt) as f32 * mm, &heritage_font, Color32::from_rgb(*r, *g, *b), *name),
            LegendRow::Site(i) => match badges.get(*i) {
                Some(b) => (heritage_badge_diam_mm(b.number, heritage_pt) as f32 * mm, &heritage_font, Color32::from_rgb(b.colour[0], b.colour[1], b.colour[2]), b.name.as_str()),
                None => continue,
            },
        };
        let text_w_px = (col_w_px - icon_w_px - gap_px - 0.4 * mm).max(8.0);
        // Prefer unwrapped layout for Pass-1 single-line rows, but wrap automatically if quantized
        // screen font advance actually overflows `text_w_px` so text never clips at the column edge.
        let mut galley = sheet_p.layout_job(LayoutJob::simple(
            text_str.to_owned(),
            font_ref.clone(),
            text_color,
            if single_line { f32::INFINITY } else { text_w_px },
        ));
        let mut is_single = single_line;
        if single_line && galley.size().x > text_w_px + 1.0 {
            galley = sheet_p.layout_job(LayoutJob::simple(text_str.to_owned(), font_ref.clone(), text_color, text_w_px));
            is_single = galley.rows.len() <= 1;
        }
        let row_h_px = plan_h_px.max(galley.size().y + 0.6 * mm);
        col_y_px[placed.col] = y0 + row_h_px;
        let edge_pad = (LEGEND_BADGE_EDGE_MM as f32 * mm).max(0.5);
        let cell = Rect::from_min_size(Pos2::new(left - edge_pad, y0), Vec2::new(col_w_px + edge_pad, row_h_px));
        let clip = cell.intersect(outer_clip);
        if clip.width() <= 0.5 || clip.height() <= 0.5 {
            continue;
        }
        painted_rects.push((indexed.id.clone(), Rect::from_min_size(Pos2::new(left, y0), Vec2::new(col_w_px, row_h_px)).intersect(outer_clip)));
        let p = sheet_p.with_clip_rect(clip);
        let top_pad_px = if is_single { (row_h_px - galley.size().y) * 0.5 } else { 0.3 * mm };
        let line1_cy = if is_single { y0 + row_h_px * 0.5 } else { y0 + top_pad_px + line_h_px * 0.5 };
        match &indexed.row {
            LegendRow::Layer(symbol, _) => {
                let sw_h = ((legend_body_pt(font_pt) * MM_PER_PT * 0.92).clamp(1.6, 12.0)) as f32 * mm;
                let cy = if is_single { line1_cy } else { line1_cy.max(y0 + sw_h * 0.5 + 0.3 * mm) };
                let sw = Rect::from_min_size(Pos2::new(left, cy - sw_h * 0.5), Vec2::new(icon_w_px, sw_h));
                paint_layer_swatch(&p, sw, *symbol, mm);
            }
            LegendRow::Category { fill, stroke, .. } => {
                let sw_h = ((legend_body_pt(font_pt) * MM_PER_PT * 0.92).clamp(1.6, 12.0)) as f32 * mm;
                let cy = if is_single { line1_cy } else { line1_cy.max(y0 + sw_h * 0.5 + 0.3 * mm) };
                let sw = Rect::from_min_size(Pos2::new(left, cy - sw_h * 0.5), Vec2::new(icon_w_px, sw_h));
                let fill_c = Color32::from_rgba_unmultiplied(fill[0], fill[1], fill[2], fill[3]);
                let stroke_c = Color32::from_rgba_unmultiplied(stroke[0], stroke[1], stroke[2], stroke[3]);
                if fill[3] > 0 { p.rect_filled(sw, 0.5, fill_c); }
                p.rect_stroke(sw, 0.5, Stroke::new((0.25 * mm).max(0.7), stroke_c), egui::StrokeKind::Middle);
            }
            LegendRow::Kind(_, _) => {
                let cy = if is_single { line1_cy } else { line1_cy.max(y0 + icon_w_px * 0.5 + 0.3 * mm) };
                let sw = Rect::from_center_size(Pos2::new(left + icon_w_px * 0.5, cy), Vec2::splat(icon_w_px));
                p.rect_filled(sw, 0.0, text_color);
                p.rect_stroke(sw, 0.0, Stroke::new(LEGEND_BADGE_EDGE_MM as f32 * mm, Color32::BLACK), egui::StrokeKind::Middle);
            }
            LegendRow::Site(i) => {
                let Some(badge) = badges.get(*i) else { continue; };
                let cy = if is_single { line1_cy } else { line1_cy.max(y0 + icon_w_px * 0.5 + (LEGEND_BADGE_EDGE_MM as f32 + 0.3) * mm) };
                let [ir, ig, ib] = ink_for_badge_rgb(badge.colour);
                let centre = Pos2::new(left + icon_w_px * 0.5, cy);
                p.circle(centre, icon_w_px * 0.5, text_color, Stroke::new(LEGEND_BADGE_EDGE_MM as f32 * mm, Color32::BLACK));
                p.text(centre, egui::Align2::CENTER_CENTER, badge.number.to_string(), digit_font.clone(), Color32::from_rgb(ir, ig, ib));
            }
        }
        p.galley(Pos2::new(left + icon_w_px + gap_px, y0 + top_pad_px), galley, text_color);
    }

    if let (Some(ramp), Some([dx, dy])) = (dem, dem_rel) {
        let max_y = col_y_px.into_iter().fold(leg_r.top() + body_top_mm as f32 * mm, f32::max);
        let at_y = if dx > LEGEND_PAD_MM + 1.0 { leg_r.top() + dy as f32 * mm } else { (leg_r.top() + dy as f32 * mm).max(if rows.is_empty() { leg_r.top() + body_top_mm as f32 * mm } else { max_y + 1.2 * mm }) };
        let at = Pos2::new(leg_r.left() + dx as f32 * mm, at_y);
        if outer_clip.is_positive() {
            let p = sheet_p.with_clip_rect(outer_clip);
            paint_sheet_dem_block(&p, at, mm, font_pt, ramp, ink, quantize);
        }
    }
    painted_rects
}

fn paint_layer_swatch(p: &egui::Painter, sw: Rect, symbol: SwatchKind, mm: f32) {
    match symbol {
        SwatchKind::DomainLine { stroke, .. } => {
            p.line_segment([sw.left_center(), sw.right_center()], Stroke::new((0.45 * mm).max(1.2), stroke));
        }
        SwatchKind::DomainMarker { fill, stroke, .. } => {
            p.circle(sw.center(), sw.height() * 0.42, fill, Stroke::new((0.28 * mm).max(0.8), stroke));
        }
        other => {
            let (fill, stroke) = match other {
                SwatchKind::DomainFill { fill, stroke, .. } => (fill, stroke),
                SwatchKind::BufferBand => (Color32::TRANSPARENT, Color32::from_rgb(184, 58, 24)),
                _ => (Color32::TRANSPARENT, Color32::from_rgb(68, 66, 60)),
            };
            if fill != Color32::TRANSPARENT {
                p.rect_filled(sw, 0.8, fill);
            }
            p.rect_stroke(sw, 0.8, Stroke::new((0.28 * mm).max(0.8), stroke), egui::StrokeKind::Middle);
        }
    }
}

fn paint_sheet_dem_block(p: &egui::Painter, at: Pos2, mm: f32, font_pt: u32, ramp: HeightRamp, ink: Color32, quantize: bool) {
    let q = |px: f32| if quantize { quantize_screen_font_px(px) } else { px };
    let label_pt = (legend_body_pt(font_pt) * 0.90).clamp(f64::from(LEGEND_FONT_MIN_PT), 9.0);
    let label_px = q((label_pt * MM_PER_PT) as f32 * mm);
    let label_font = crate::gui_theme_fonts::layout_font(p.ctx(), label_px);
    let bold = FontFamily::Name(LABEL_FONT_FAMILY.into());
    let head_family = if p.ctx().fonts(|f| f.families().contains(&bold)) { bold } else { FontFamily::Proportional };
    p.text(Pos2::new(at.x, at.y + 1.6 * mm), egui::Align2::LEFT_CENTER, SHEET_DEM_HEADER, FontId::new(label_px, head_family), ink);

    let marks = ticks(ramp);
    let bar_top = at.y + 3.8 * mm;
    let bar_w = SHEET_DEM_BAR_W_MM as f32 * mm;
    let bar_h = SHEET_DEM_BAR_H_MM as f32 * mm;
    let steps = 32usize;
    let seg_h = bar_h / steps as f32;
    for row in 0..steps {
        let place = 1.0 - row as f64 / (steps - 1) as f64;
        #[allow(clippy::cast_possible_truncation)]
        let [r, g, b] = height_colour(height_at(&marks, place) as f32, ramp);
        let y = bar_top + row as f32 * seg_h;
        p.rect_filled(Rect::from_min_max(Pos2::new(at.x, y), Pos2::new(at.x + bar_w, y + seg_h + 0.4)), 0.0, Color32::from_rgb(r, g, b));
    }
    let rule = Stroke::new((0.18 * mm).max(0.5), Color32::from_rgb(90, 95, 100));
    p.rect_stroke(Rect::from_min_size(Pos2::new(at.x, bar_top), Vec2::new(bar_w, bar_h)), 0.0, rule, egui::StrokeKind::Middle);
    if marks.len() >= 2 {
        let denom = (marks.len() - 1) as f32;
        for (idx, mark) in marks.iter().enumerate() {
            let ty = bar_top + bar_h * (1.0 - idx as f32 / denom);
            p.line_segment([Pos2::new(at.x + bar_w, ty), Pos2::new(at.x + bar_w + 1.4 * mm, ty)], rule);
            p.text(Pos2::new(at.x + bar_w + 2.0 * mm, ty), egui::Align2::LEFT_CENTER, tick_text(*mark), label_font.clone(), ink);
        }
    }
    let note_px = q(((label_pt * 0.85).max(3.5) * MM_PER_PT) as f32 * mm);
    p.text(Pos2::new(at.x, bar_top + bar_h + 2.6 * mm), egui::Align2::LEFT_CENTER, SHEET_DEM_NOTE, FontId::proportional(note_px), Color32::from_rgb(85, 90, 95));
}
