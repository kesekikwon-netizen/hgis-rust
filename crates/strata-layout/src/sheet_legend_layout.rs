//! Shared pure-mm multi-column & line-wrapping layout planner for sheet legends.
//!
//! Used identically by screen preview (`gui_tab_drawing_legend_paint.rs`), auto-sizing
//! (`gui_tab_drawing_legend.rs`, `sheet_pdf_source_legend.rs`), and Vector PDF export
//! (`sheet_pdf_legend.rs`) so wide multi-column and narrow legend cards never clip text.

use crate::sheet_legend_flow::{LEGEND_COL_GAP_MM, LEGEND_PAD_MM, MM_PER_PT};

#[path = "sheet_legend_layout_wrap.rs"]
mod wrap;
#[cfg(test)]
#[path = "sheet_legend_layout_tests.rs"]
mod tests;

pub use wrap::{
    estimate_text_width_mm, item_natural_width_mm, legend_line_height_mm, wrap_legend_text_mm,
    wrapped_line_count,
};
use wrap::{row_wrapped_height, water_fill_widths, MIN_TEXT_W_MM, ROW_EXTRA_PAD_MM};

/// Gap between swatch/badge and label text in paper millimetres (shared across screen and PDF).
pub const LEGEND_ICON_GAP_MM: f64 = 1.6;

/// One row handed to the pure-mm legend layout planner.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendLayoutItem {
    pub icon_w_mm: f64,
    pub base_h_mm: f64,
    pub font_pt: f64,
    pub text: String,
}

/// Final paper-mm placement of one legend row relative to the rows area origin `(0, 0)`.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendPlacedRow {
    pub item_index: usize,
    pub col: usize,
    pub x_mm: f64,
    pub y_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub line_h_mm: f64,
    pub lines: Vec<String>,
}

/// Complete layout plan for all legend rows inside `(avail_w_mm, avail_h_mm)`.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendLayoutPlan {
    pub placements: Vec<LegendPlacedRow>,
    pub used_width_mm: f64,
    pub used_height_mm: f64,
    pub col_count: usize,
}

impl LegendLayoutPlan {
    fn empty() -> Self {
        Self { placements: Vec::new(), used_width_mm: 0.0, used_height_mm: 0.0, col_count: 1 }
    }
}

struct CandidatePlan {
    fits: bool,
    visible: usize,
    overflow: f64,
    col_count: usize,
    col_w: Vec<f64>,
    col_of: Vec<usize>,
}

/// Packs items greedily top-to-bottom across `col_widths`, spilling into the next column at `avail_h_mm`.
fn pack_into_columns(items: &[LegendLayoutItem], col_widths: &[f64], avail_h_mm: f64) -> (Vec<usize>, usize, f64) {
    let k = col_widths.len().max(1);
    let mut col_of = Vec::with_capacity(items.len());
    let mut col_h = vec![0.0; k];
    let mut col = 0usize;
    let mut visible = 0usize;
    for item in items {
        let mut rh = row_wrapped_height(item, col_widths[col]).0;
        while col + 1 < k && col_h[col] > 0.0 && col_h[col] + rh > avail_h_mm + 1e-6 {
            col += 1;
            rh = row_wrapped_height(item, col_widths[col]).0;
        }
        if col_h[col] + rh <= avail_h_mm + 1e-6 {
            visible += 1;
        }
        col_of.push(col);
        col_h[col] += rh;
    }
    let max_h = col_h.into_iter().fold(0.0, f64::max);
    (col_of, visible, max_h)
}

fn try_unwrapped_pass1(items: &[LegendLayoutItem], avail_w_mm: f64, avail_h_mm: f64, col_gap_mm: f64) -> Option<LegendLayoutPlan> {
    let mut col_items: Vec<Vec<usize>> = vec![Vec::new()];
    let mut col_h: Vec<f64> = vec![0.0];
    for (idx, item) in items.iter().enumerate() {
        let cur = col_items.len() - 1;
        if !col_items[cur].is_empty() && col_h[cur] + item.base_h_mm > avail_h_mm + 1e-6 {
            col_items.push(Vec::new());
            col_h.push(0.0);
        }
        let c = col_items.len() - 1;
        col_items[c].push(idx);
        col_h[c] += item.base_h_mm;
    }
    let k = col_items.len();
    let nat_w: Vec<f64> = col_items
        .iter()
        .map(|col| col.iter().map(|&i| item_natural_width_mm(&items[i])).fold(4.0, f64::max))
        .collect();
    let gaps = col_gap_mm * (k.saturating_sub(1)) as f64;
    let sum_nat: f64 = nat_w.iter().sum::<f64>() + gaps;
    if sum_nat > avail_w_mm + 1e-6 {
        return None;
    }
    let extra_each = (avail_w_mm - sum_nat).max(0.0) / k as f64;
    let col_w: Vec<f64> = nat_w.into_iter().map(|w| w + extra_each).collect();
    let mut col_x = vec![0.0; k];
    for c in 1..k {
        col_x[c] = col_x[c - 1] + col_w[c - 1] + col_gap_mm;
    }
    let mut placements = vec![None; items.len()];
    let mut used_h = 0.0_f64;
    for (c, indices) in col_items.iter().enumerate() {
        let mut y = 0.0;
        for &i in indices {
            let item = &items[i];
            placements[i] = Some(LegendPlacedRow {
                item_index: i,
                col: c,
                x_mm: col_x[c],
                y_mm: y,
                width_mm: col_w[c],
                height_mm: item.base_h_mm,
                line_h_mm: legend_line_height_mm(item.font_pt),
                lines: vec![item.text.clone()],
            });
            y += item.base_h_mm;
        }
        used_h = used_h.max(y);
    }
    Some(LegendLayoutPlan {
        placements: placements.into_iter().flatten().collect(),
        used_width_mm: col_w.iter().sum::<f64>() + gaps,
        used_height_mm: used_h,
        col_count: k,
    })
}

/// Plans unclipped multi-column + wrapped legend layout inside `(avail_w_mm, avail_h_mm)`.
#[must_use]
pub fn plan_legend_layout(items: &[LegendLayoutItem], avail_w_mm: f64, avail_h_mm: f64, col_gap_mm: f64) -> LegendLayoutPlan {
    if items.is_empty() || !avail_w_mm.is_finite() || !avail_h_mm.is_finite() || avail_w_mm <= 0.0 {
        return LegendLayoutPlan::empty();
    }
    let eff_h = avail_h_mm.max(4.0);
    if let Some(plan) = try_unwrapped_pass1(items, avail_w_mm, eff_h, col_gap_mm) {
        return plan;
    }
    let max_font = items.iter().map(|it| it.font_pt).fold(4.0, f64::max);
    let min_col_w = (max_font * MM_PER_PT * 6.5 + 7.5).min(avail_w_mm).max(4.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let raw_max_cols = ((avail_w_mm + col_gap_mm) / (min_col_w + col_gap_mm)).floor().max(1.0) as usize;
    let max_cols = raw_max_cols.clamp(1, items.len().max(1));

    let mut best: Option<CandidatePlan> = None;
    for k in 1..=max_cols {
        let usable_w = (avail_w_mm - col_gap_mm * (k.saturating_sub(1)) as f64).max(4.0);
        let uniform = vec![usable_w / k as f64; k];
        let (col_of_1, _, _) = pack_into_columns(items, &uniform, eff_h);
        let mut nat_w = vec![min_col_w.min(usable_w / k as f64); k];
        for (i, &c) in col_of_1.iter().enumerate() {
            nat_w[c] = nat_w[c].max(item_natural_width_mm(&items[i]));
        }
        let filled_w = water_fill_widths(&nat_w, usable_w, min_col_w.min(usable_w / k as f64));
        let (col_of, visible, max_h) = pack_into_columns(items, &filled_w, eff_h);
        let fits = max_h <= eff_h + 1e-6;
        let overflow = (max_h - eff_h).max(0.0);
        let better = match &best {
            None => true,
            Some(b) => match (fits, b.fits) {
                (true, false) => true,
                (false, true) => false,
                (true, true) => k < b.col_count,
                (false, false) => visible > b.visible || (visible == b.visible && overflow + 0.25 < b.overflow),
            },
        };
        if better {
            best = Some(CandidatePlan { fits, visible, overflow, col_count: k, col_w: filled_w, col_of });
            if fits { break; }
        }
    }
    let chosen = best.unwrap_or_else(|| CandidatePlan {
        fits: false,
        visible: 0,
        overflow: 0.0,
        col_count: 1,
        col_w: vec![avail_w_mm],
        col_of: vec![0; items.len()],
    });
    let k = chosen.col_count;
    let mut col_x = vec![0.0; k];
    for c in 1..k {
        col_x[c] = col_x[c - 1] + chosen.col_w[c - 1] + col_gap_mm;
    }
    let mut col_y = vec![0.0; k];
    let mut placements = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let c = chosen.col_of[i];
        let cw = chosen.col_w[c];
        let text_w = (cw - item.icon_w_mm - LEGEND_ICON_GAP_MM - 0.6).max(MIN_TEXT_W_MM);
        let lines = wrap_legend_text_mm(&item.text, text_w, item.font_pt);
        let lh = legend_line_height_mm(item.font_pt);
        let rh = if lines.len() <= 1 { item.base_h_mm } else { item.base_h_mm.max(lines.len() as f64 * lh + ROW_EXTRA_PAD_MM) };
        let y = col_y[c];
        col_y[c] += rh;
        placements.push(LegendPlacedRow { item_index: i, col: c, x_mm: col_x[c], y_mm: y, width_mm: cw, height_mm: rh, line_h_mm: lh, lines });
    }
    let used_h = col_y.into_iter().fold(0.0, f64::max);
    let used_w = chosen.col_w.iter().sum::<f64>() + col_gap_mm * (k.saturating_sub(1)) as f64;
    LegendLayoutPlan { placements, used_width_mm: used_w, used_height_mm: used_h, col_count: k }
}

/// Shared row + DEM layout inside a legend card `(box_w_mm, box_h_mm)`.
#[must_use]
pub fn plan_legend_with_dem(
    items: &[LegendLayoutItem],
    box_w_mm: f64,
    box_h_mm: f64,
    heading_mm: f64,
    dem_block_wh: Option<[f64; 2]>,
) -> (LegendLayoutPlan, bool, Option<[f64; 2]>) {
    let body_top = heading_mm + 0.8;
    let avail_h = (box_h_mm - heading_mm - 1.6).max(0.0);
    let full_w = (box_w_mm - 2.0 * LEGEND_PAD_MM).max(8.0);
    let Some([dem_w, dem_h]) = dem_block_wh else {
        return (plan_legend_layout(items, full_w, avail_h, LEGEND_COL_GAP_MM), false, None);
    };
    if items.is_empty() {
        return (LegendLayoutPlan::empty(), false, Some([LEGEND_PAD_MM, body_top]));
    }
    let stacked_h = (avail_h - dem_h - 1.2).max(4.0);
    let stacked = plan_legend_layout(items, full_w, stacked_h, LEGEND_COL_GAP_MM);
    if stacked.used_height_mm + 1.2 + dem_h <= avail_h + 1e-6 || box_w_mm < dem_w + 24.0 {
        let dem_y = body_top + stacked.used_height_mm + 1.2;
        return (stacked, false, Some([LEGEND_PAD_MM, dem_y]));
    }
    let side_w = (box_w_mm - 2.0 * LEGEND_PAD_MM - dem_w - LEGEND_COL_GAP_MM).max(8.0);
    let side_plan = plan_legend_layout(items, side_w, avail_h, LEGEND_COL_GAP_MM);
    (side_plan, true, Some([box_w_mm - LEGEND_PAD_MM - dem_w, body_top]))
}

/// Pure-mm auto-sizing for a legend card (`legend_size_mm == None`), shared across preview & PDF.
#[must_use]
pub fn auto_size_legend_mm(
    items: &[LegendLayoutItem],
    title_w_mm: f64,
    heading_mm: f64,
    max_w_mm: f64,
    max_h_mm: f64,
    min_w_mm: f64,
    dem_block_wh: Option<[f64; 2]>,
) -> [f64; 2] {
    let body_max_h = (max_h_mm - heading_mm - 2.4).max(8.0);
    let dem_extra = dem_block_wh.map_or(0.0, |[_, dh]| dh + if items.is_empty() { 0.0 } else { 1.4 });
    let max_body_w = (max_w_mm - 2.0 * LEGEND_PAD_MM).max(16.0);
    let plan = plan_legend_layout(items, max_body_w, (body_max_h - dem_extra).max(8.0), LEGEND_COL_GAP_MM);
    let natural_rows_w = if plan.col_count <= 1 {
        items.iter().map(item_natural_width_mm).fold(0.0, f64::max)
    } else {
        let mut max_per_col = vec![0.0_f64; plan.col_count];
        for p in &plan.placements {
            max_per_col[p.col] = max_per_col[p.col].max(item_natural_width_mm(&items[p.item_index]));
        }
        (max_per_col.into_iter().sum::<f64>() + LEGEND_COL_GAP_MM * (plan.col_count - 1) as f64).min(max_body_w)
    };
    let mut w_mm = (natural_rows_w + 2.0 * LEGEND_PAD_MM + 1.0).max(title_w_mm).max(min_w_mm).min(max_w_mm);
    let mut h_mm = heading_mm + 2.4 + plan.used_height_mm + dem_extra;
    if let Some([dem_w, dem_h]) = dem_block_wh {
        if h_mm > max_h_mm && !items.is_empty() {
            w_mm = (w_mm + dem_w + LEGEND_COL_GAP_MM).min(max_w_mm);
            let side_plan = plan_legend_layout(items, (w_mm - 2.0 * LEGEND_PAD_MM - dem_w - LEGEND_COL_GAP_MM).max(8.0), body_max_h, LEGEND_COL_GAP_MM);
            h_mm = heading_mm + 2.4 + side_plan.used_height_mm.max(dem_h);
        }
    }
    [w_mm, h_mm.max(14.0).min(max_h_mm.max(14.0))]
}
