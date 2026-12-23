//! Pure-mm text width metrics, word-preserving greedy wrapping, and water-filling helpers
//! for `sheet_legend_layout.rs`.

use crate::sheet_legend_flow::MM_PER_PT;

use super::{LegendLayoutItem, LEGEND_ICON_GAP_MM};

pub(super) const MIN_TEXT_W_MM: f64 = 3.0;
const LINE_HEIGHT_RATIO: f64 = 1.28;
pub(super) const ROW_EXTRA_PAD_MM: f64 = 0.6;
const NATURAL_RIGHT_SLACK_MM: f64 = 1.0;

/// Single-character width in `em` units calibrated for Malgun Gothic / IBM Plex Sans KR.
#[inline]
pub(super) fn char_em(c: char) -> f64 {
    match c {
        ' ' => 0.32,
        'i' | 'l' | 'I' | '1' | '.' | ',' | ':' | ';' | '|' | '!' | '\'' => 0.30,
        'W' | 'M' | '@' | '%' => 0.86,
        c if c.is_ascii_uppercase() => 0.68,
        c if c.is_ascii() => 0.54,
        _ => 1.00,
    }
}

/// Pure-mm text width estimate for deterministic screen + PDF layout (no `egui::Painter`).
#[must_use]
pub fn estimate_text_width_mm(text: &str, font_pt: f64) -> f64 {
    let em_mm = font_pt.max(1.0) * MM_PER_PT;
    text.chars().map(char_em).sum::<f64>() * em_mm
}

/// Line height in paper mm for wrapped legend text at `font_pt`.
#[must_use]
pub fn legend_line_height_mm(font_pt: f64) -> f64 {
    (font_pt.max(1.0) * MM_PER_PT * LINE_HEIGHT_RATIO).max(1.8)
}

/// Pure-mm natural single-line width needed by `item` (icon + gap + text + slack).
#[must_use]
pub fn item_natural_width_mm(item: &LegendLayoutItem) -> f64 {
    item.icon_w_mm + LEGEND_ICON_GAP_MM + estimate_text_width_mm(&item.text, item.font_pt) + NATURAL_RIGHT_SLACK_MM
}

/// Greedy line-break step: returns byte index where the current line ends (always advances >= 1 char).
fn next_wrap_split(rest: &str, max_w_mm: f64, em_mm: f64) -> usize {
    let mut width = 0.0;
    let mut last_space_end: Option<usize> = None;
    let mut last_fit_end: usize = 0;
    for (idx, ch) in rest.char_indices() {
        let ch_end = idx + ch.len_utf8();
        let ch_w = char_em(ch) * em_mm;
        if width + ch_w > max_w_mm && idx > 0 {
            // If overflow falls right on a whitespace separator, consume that trailing space on this line
            // rather than emitting a spurious blank-space line on the next step.
            if ch.is_whitespace() {
                return ch_end;
            }
            return last_space_end.unwrap_or(last_fit_end.max(idx));
        }
        width += ch_w;
        last_fit_end = ch_end;
        if ch.is_whitespace() {
            last_space_end = Some(ch_end);
        }
    }
    rest.len()
}

/// Zero-allocation count of wrapped lines for `text` inside `max_w_mm`.
#[must_use]
pub fn wrapped_line_count(text: &str, max_w_mm: f64, font_pt: f64) -> usize {
    if text.is_empty() {
        return 1;
    }
    let limit = max_w_mm.max(MIN_TEXT_W_MM);
    let em_mm = font_pt.max(1.0) * MM_PER_PT;
    let mut rest = text;
    let mut count = 0usize;
    while !rest.is_empty() {
        let split = next_wrap_split(rest, limit, em_mm);
        count += 1;
        rest = &rest[split..];
    }
    count.max(1)
}

/// Wraps `text` into lines fitting `max_w_mm`, preserving trailing spaces on word-wrapped lines
/// so PDF text extraction keeps word boundaries intact. Never truncates or loops infinitely.
#[must_use]
pub fn wrap_legend_text_mm(text: &str, max_w_mm: f64, font_pt: f64) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let limit = max_w_mm.max(MIN_TEXT_W_MM);
    let em_mm = font_pt.max(1.0) * MM_PER_PT;
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let split = next_wrap_split(rest, limit, em_mm);
        lines.push(rest[..split].to_owned());
        rest = &rest[split..];
    }
    lines
}

pub(super) fn row_wrapped_height(item: &LegendLayoutItem, col_w_mm: f64) -> (f64, usize) {
    let text_w = (col_w_mm - item.icon_w_mm - LEGEND_ICON_GAP_MM - 0.6).max(MIN_TEXT_W_MM);
    let lines = wrapped_line_count(&item.text, text_w, item.font_pt);
    let lh = legend_line_height_mm(item.font_pt);
    let h = if lines <= 1 { item.base_h_mm } else { item.base_h_mm.max(lines as f64 * lh + ROW_EXTRA_PAD_MM) };
    (h, lines)
}

/// Water-fills `total_w` across columns capped by `natural_w`, then splits leftover slack evenly.
pub(super) fn water_fill_widths(natural_w: &[f64], total_w: f64, min_w: f64) -> Vec<f64> {
    let k = natural_w.len();
    if k == 0 {
        return Vec::new();
    }
    if k == 1 {
        return vec![total_w.max(min_w)];
    }
    let mut widths = vec![min_w.min(total_w / k as f64); k];
    let mut rem = (total_w - widths.iter().sum::<f64>()).max(0.0);
    for _ in 0..k {
        if rem <= 1e-6 { break; }
        let needy: Vec<usize> = (0..k).filter(|&i| natural_w[i] > widths[i] + 1e-6).collect();
        if needy.is_empty() { break; }
        let share = rem / needy.len() as f64;
        let mut spent = 0.0;
        for i in needy {
            let add = share.min(natural_w[i] - widths[i]);
            widths[i] += add;
            spent += add;
        }
        rem = (rem - spent).max(0.0);
    }
    if rem > 1e-6 {
        let bonus = rem / k as f64;
        for w in &mut widths {
            *w += bonus;
        }
    }
    widths
}
