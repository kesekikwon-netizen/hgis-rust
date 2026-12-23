//! `SavedDrawingSheet` serde DTO and validated conversion (`sheet_sidecar_serde.rs` helper).

use serde::{Deserialize, Serialize};
use strata_layout::sheet_composer::{
    DrawingSheet, NorthArrowStyle, ScaleBarStyle, SheetOrientation, SheetPaperSize, SheetRectMm,
};
use strata_layout::sheet_legend_flow::{LEGEND_FONT_MAX_PT, LEGEND_FONT_MIN_PT};

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SavedDrawingSheet {
    pub(super) paper_size: String,
    pub(super) orientation: String,
    pub(super) width_mm: f64,
    pub(super) height_mm: f64,
    pub(super) map_frame: [f64; 4],
    pub(super) scale_bar_rect: [f64; 4],
    pub(super) scale_text_rect: [f64; 4],
    pub(super) crs_label_rect: [f64; 4],
    pub(super) north_arrow_rect: [f64; 4],
    pub(super) legend_rect: [f64; 4],
    pub(super) title_block_rect: [f64; 4],
    pub(super) legend_kept_on_page: bool,
    pub(super) scale_denominator: u32,
    pub(super) grid_enabled: bool,
    pub(super) grid_interval_m: f64,
    pub(super) grid_follow_map: bool,
    pub(super) grid_offset_xy_m: [f64; 2],
    #[serde(default = "default_true")]
    pub(super) show_site_names_under_5000: bool,
    pub(super) north_arrow_style: String,
    pub(super) north_arrow_size_mm: f64,
    pub(super) scale_bar_style: String,
    pub(super) legend_title: String,
    pub(super) legend_visible: bool,
    pub(super) title_block_visible: bool,
    pub(super) legend_font_pt: u32,
    #[serde(default)]
    pub(super) legend_heritage_font_pt: Option<u32>,
    pub(super) legend_bold: bool,
    pub(super) legend_italic: bool,
}

fn rect_to_arr(r: SheetRectMm) -> [f64; 4] {
    [r.x_mm, r.y_mm, r.width_mm, r.height_mm]
}

fn arr_to_rect(a: [f64; 4]) -> Option<SheetRectMm> {
    a.iter().all(|v| v.is_finite()).then_some(SheetRectMm { x_mm: a[0], y_mm: a[1], width_mm: a[2], height_mm: a[3] })
}

pub(super) fn save_sheet(s: &DrawingSheet) -> SavedDrawingSheet {
    SavedDrawingSheet {
        paper_size: s.paper_size.label_ko().to_owned(),
        orientation: if matches!(s.orientation, SheetOrientation::Portrait) { "Portrait" } else { "Landscape" }.to_owned(),
        width_mm: s.width_mm,
        height_mm: s.height_mm,
        map_frame: rect_to_arr(s.map_frame),
        scale_bar_rect: rect_to_arr(s.scale_bar_rect),
        scale_text_rect: rect_to_arr(s.scale_text_rect),
        crs_label_rect: rect_to_arr(s.crs_label_rect),
        north_arrow_rect: rect_to_arr(s.north_arrow_rect),
        legend_rect: rect_to_arr(s.legend_rect),
        title_block_rect: rect_to_arr(s.title_block_rect),
        legend_kept_on_page: s.legend_kept_on_page,
        scale_denominator: s.scale_denominator,
        grid_enabled: s.grid_enabled,
        grid_interval_m: s.grid_interval_m,
        grid_follow_map: s.grid_follow_map,
        grid_offset_xy_m: s.grid_offset_xy_m,
        show_site_names_under_5000: s.show_site_names_under_5000,
        north_arrow_style: match s.north_arrow_style {
            NorthArrowStyle::LetterOnly => "LetterOnly",
            NorthArrowStyle::SingleArrow => "SingleArrow",
            NorthArrowStyle::CompassRose => "CompassRose",
            NorthArrowStyle::WindRose => "WindRose",
        }.to_owned(),
        north_arrow_size_mm: s.north_arrow_size_mm,
        scale_bar_style: match s.scale_bar_style {
            ScaleBarStyle::DoubleBox => "DoubleBox",
            ScaleBarStyle::SingleBox => "SingleBox",
            ScaleBarStyle::SteppedTicks => "SteppedTicks",
        }.to_owned(),
        legend_title: s.legend_title.clone(),
        legend_visible: s.legend_visible,
        title_block_visible: s.title_block_visible,
        legend_font_pt: s.legend_font_pt,
        legend_heritage_font_pt: Some(s.legend_heritage_font_pt),
        legend_bold: s.legend_bold,
        legend_italic: s.legend_italic,
    }
}

pub(super) fn load_sheet(s: &SavedDrawingSheet) -> Option<DrawingSheet> {
    if !s.width_mm.is_finite() || !s.height_mm.is_finite() || s.width_mm <= 0.0 || s.height_mm <= 0.0 || s.scale_denominator == 0 {
        return None;
    }
    let paper_size = match s.paper_size.as_str() {
        "A4" => SheetPaperSize::A4, "A3" => SheetPaperSize::A3, "A2" => SheetPaperSize::A2, "A1" => SheetPaperSize::A1, "A0" => SheetPaperSize::A0,
        _ => return None,
    };
    let orientation = match s.orientation.as_str() {
        "Portrait" => SheetOrientation::Portrait, "Landscape" => SheetOrientation::Landscape,
        _ => return None,
    };
    let north_arrow_style = match s.north_arrow_style.as_str() {
        "LetterOnly" => NorthArrowStyle::LetterOnly, "CompassRose" => NorthArrowStyle::CompassRose, "WindRose" => NorthArrowStyle::WindRose,
        _ => NorthArrowStyle::SingleArrow,
    };
    let scale_bar_style = match s.scale_bar_style.as_str() {
        "SingleBox" => ScaleBarStyle::SingleBox, "SteppedTicks" => ScaleBarStyle::SteppedTicks,
        _ => ScaleBarStyle::DoubleBox,
    };
    Some(DrawingSheet {
        paper_size, orientation, width_mm: s.width_mm, height_mm: s.height_mm,
        map_frame: arr_to_rect(s.map_frame)?, scale_bar_rect: arr_to_rect(s.scale_bar_rect)?,
        scale_text_rect: arr_to_rect(s.scale_text_rect)?, crs_label_rect: arr_to_rect(s.crs_label_rect)?,
        north_arrow_rect: arr_to_rect(s.north_arrow_rect)?, legend_rect: arr_to_rect(s.legend_rect)?,
        title_block_rect: arr_to_rect(s.title_block_rect)?, legend_kept_on_page: s.legend_kept_on_page,
        scale_denominator: s.scale_denominator, grid_enabled: s.grid_enabled,
        grid_interval_m: if s.grid_interval_m.is_finite() && s.grid_interval_m > 0.0 { s.grid_interval_m } else { 100.0 },
        grid_follow_map: s.grid_follow_map,
        grid_offset_xy_m: if s.grid_offset_xy_m.iter().all(|v| v.is_finite()) { s.grid_offset_xy_m } else { [0.0, 0.0] },
        show_site_names_under_5000: s.show_site_names_under_5000, north_arrow_style,
        north_arrow_size_mm: if s.north_arrow_size_mm.is_finite() && s.north_arrow_size_mm > 0.0 { s.north_arrow_size_mm } else { 28.0 },
        scale_bar_style, legend_title: s.legend_title.clone(), legend_visible: s.legend_visible,
        title_block_visible: s.title_block_visible,
        legend_font_pt: s.legend_font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT),
        legend_heritage_font_pt: s.legend_heritage_font_pt.unwrap_or(s.legend_font_pt).clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT),
        legend_bold: s.legend_bold, legend_italic: s.legend_italic,
    })
}
