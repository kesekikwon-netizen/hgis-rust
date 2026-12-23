//! Shared layout-legend flow and paper-mm typography helpers for preview and Vector PDF.
//!
//! `legend_columns`, `legend_column_rows`, and `legend_cell` follow
//! `target/cpp-ref/src/core/LayoutService.cpp:1458-1534` (`flowSheetLegend`).
//! Paper-mm sizing keeps screen preview and Vector PDF typography identical across
//! 4..=200 pt (default 6 pt).

/// Millimetres in one typographic point (1 pt = 25.4 / 72 mm).
pub const MM_PER_PT: f64 = 25.4 / 72.0;
/// Minimum and maximum supported legend typography point sizes (shared across UI, flow, sidecar, PDF).
pub const LEGEND_FONT_MIN_PT: u32 = 4;
pub const LEGEND_FONT_MAX_PT: u32 = 200;
/// Black border around a heritage badge or kind square in millimetres (`HeritageLayoutNumbers.cpp:1295-1301`).
pub const LEGEND_BADGE_EDGE_MM: f64 = 0.15;
/// Default heritage kind swatch side in millimetres (`HeritageLayoutNumbers.cpp:1283-1291`).
pub const LEGEND_KIND_SQUARE_MM: f64 = 3.0;
/// Inner padding of the legend card and gap between columns in millimetres.
pub const LEGEND_PAD_MM: f64 = 2.0;
pub const LEGEND_COL_GAP_MM: f64 = 2.0;

const BOX_SPACE_MM: f32 = 1.0;
const COLUMN_SPACE_MM: f32 = 1.5;

/// Number of columns that fit inside `width_mm` at `font_pt` (`LayoutService.cpp:1506-1514`).
#[must_use]
pub fn legend_columns(width_mm: f32, font_pt: f32, rows: usize) -> usize {
    let column_mm = 32.0 * font_pt.max(LEGEND_FONT_MIN_PT as f32) / 9.0;
    let available = (width_mm - 2.0 * BOX_SPACE_MM).max(1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fit = ((available + COLUMN_SPACE_MM) / (column_mm + COLUMN_SPACE_MM)).floor().max(1.0) as usize;
    fit.clamp(1, rows.max(1))
}

/// Rows held by the tallest column.
#[must_use]
pub fn legend_column_rows(rows: usize, columns: usize) -> usize {
    rows.div_ceil(columns.max(1))
}

/// Column index and within-column row index: fills each column top-to-bottom before the next.
#[must_use]
pub fn legend_cell(row: usize, rows: usize, columns: usize) -> (usize, usize) {
    let per_column = legend_column_rows(rows, columns).max(1);
    (row / per_column, row % per_column)
}

/// General row font size in pt (slightly below the title font, clamped >= `LEGEND_FONT_MIN_PT`).
#[must_use]
pub fn legend_body_pt(font_pt: u32) -> f64 {
    (f64::from(font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)) * 0.92)
        .max(f64::from(LEGEND_FONT_MIN_PT))
}

/// Legend title band height in paper mm.
#[must_use]
pub fn legend_heading_mm(font_pt: u32) -> f64 {
    (f64::from(font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)) * MM_PER_PT * 1.75).max(3.6)
}

/// Heritage numbered-badge circle diameter in paper mm, proportional to `heritage_font_pt`
/// so 1-, 2-, and 3-digit numbers remain crisp and legible beside the heritage name.
#[must_use]
pub fn heritage_badge_diam_mm(number: u32, heritage_font_pt: u32) -> f64 {
    let h_mm = f64::from(heritage_font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)) * MM_PER_PT;
    #[allow(clippy::cast_precision_loss)]
    let digits = number.to_string().len().max(1) as f64;
    (h_mm * 1.38).max(h_mm * (0.85 + 0.42 * digits))
}

/// Heritage numbered-badge digit font size in pt.
#[must_use]
pub fn heritage_badge_digit_pt(heritage_font_pt: u32) -> f64 {
    (f64::from(heritage_font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)) * 0.80).max(3.2)
}

/// Heritage kind swatch side in paper mm, scaled cleanly with `heritage_font_pt`.
#[must_use]
pub fn heritage_kind_square_mm(heritage_font_pt: u32) -> f64 {
    let h_mm = f64::from(heritage_font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)) * MM_PER_PT;
    (h_mm * 1.05).max(1.8)
}

/// Paper-mm vertical height needed by a single legend row.
#[must_use]
pub fn legend_row_height_mm(general_pt: u32, heritage_pt: u32, is_heritage: bool, badge_number: Option<u32>) -> f64 {
    if !is_heritage {
        let g_mm = legend_body_pt(general_pt) * MM_PER_PT;
        return (g_mm * 1.52).max(2.6);
    }
    let h_mm = f64::from(heritage_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)) * MM_PER_PT;
    match badge_number {
        Some(n) => (heritage_badge_diam_mm(n, heritage_pt) + 2.0 * LEGEND_BADGE_EDGE_MM + 0.6).max(h_mm * 1.52),
        None => (heritage_kind_square_mm(heritage_pt) + 0.8).max(h_mm * 1.52),
    }
}

/// Composites a translucent RGBA swatch over opaque white `#FFFFFF` (avoids extra PDF `/ExtGState`).
#[must_use]
pub fn composite_over_white([r, g, b, a]: [u8; 4]) -> [u8; 3] {
    let alpha = u16::from(a);
    let inv = 255 - alpha;
    let mix = |c: u8| ((u16::from(c) * alpha + 255 * inv + 127) / 255) as u8;
    [mix(r), mix(g), mix(b)]
}
