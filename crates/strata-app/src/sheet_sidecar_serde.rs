//! Serde DTOs and safe validation for `<survey>.strata-sheets.json` v1 (`sheet_sidecar.rs`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use strata_layout::sheet_composer::{
    DrawingSheet, NorthArrowStyle, ScaleBarStyle, SheetOrientation, SheetPaperSize, SheetRectMm,
};

use crate::tab_drawing::{CoordCallout, DrawingTabState, SheetItem, StoredSheet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct SheetSidecarFile {
    pub(super) version: u32,
    #[serde(default)]
    pub(super) active: Option<SavedActiveSheet>,
    #[serde(default)]
    pub(super) stored_sheets: Vec<SavedStoredSheet>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct SavedSheetExtras {
    pub(super) sheet: SavedDrawingSheet,
    #[serde(default)]
    pub(super) sheet_center: Option<[f64; 2]>,
    #[serde(default)]
    pub(super) item_offsets_mm: BTreeMap<String, [f32; 2]>,
    #[serde(default)]
    pub(super) legend_size_mm: Option<[f32; 2]>,
    #[serde(default)]
    pub(super) removed_items: Vec<String>,
    #[serde(default)]
    pub(super) coord_callouts: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct SavedActiveSheet {
    pub(super) title_ko: String,
    #[serde(default)]
    pub(super) user_composed: bool,
    #[serde(flatten)]
    pub(super) extras: SavedSheetExtras,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct SavedStoredSheet {
    pub(super) title: String,
    pub(super) drawing_title: String,
    #[serde(flatten)]
    pub(super) extras: SavedSheetExtras,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct SavedDrawingSheet {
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
    pub(super) show_site_names_under_5000: bool,
    pub(super) north_arrow_style: String,
    pub(super) north_arrow_size_mm: f64,
    pub(super) scale_bar_style: String,
    pub(super) legend_title: String,
    pub(super) legend_visible: bool,
    pub(super) title_block_visible: bool,
    pub(super) legend_font_pt: u32,
    pub(super) legend_bold: bool,
    pub(super) legend_italic: bool,
}

pub(super) fn save_active(d: &DrawingTabState) -> SavedActiveSheet {
    SavedActiveSheet {
        title_ko: d.title_ko.clone(),
        user_composed: d.user_composed,
        extras: save_extras(&d.sheet, d.sheet_center, &d.item_offsets_mm, d.legend_size_mm, &d.removed_items, &d.coord_callouts),
    }
}

pub(super) fn save_stored(s: &StoredSheet) -> SavedStoredSheet {
    SavedStoredSheet {
        title: s.title.clone(),
        drawing_title: s.drawing_title.clone(),
        extras: save_extras(&s.sheet, s.sheet_center, &s.item_offsets_mm, s.legend_size_mm, &s.removed_items, &s.coord_callouts),
    }
}

fn save_extras(
    sheet: &DrawingSheet,
    sheet_center: Option<[f64; 2]>,
    offsets: &BTreeMap<SheetItem, [f32; 2]>,
    legend_size_mm: Option<[f32; 2]>,
    removed: &BTreeSet<SheetItem>,
    callouts: &[CoordCallout],
) -> SavedSheetExtras {
    SavedSheetExtras {
        sheet: save_sheet(sheet),
        sheet_center,
        item_offsets_mm: offsets.iter().map(|(&k, &v)| (item_key(k).to_owned(), v)).collect(),
        legend_size_mm,
        removed_items: removed.iter().map(|&item| item_key(item).to_owned()).collect(),
        coord_callouts: callouts.iter().map(|c| c.ground).collect(),
    }
}

type UnpackedExtras = (
    DrawingSheet,
    Option<[f64; 2]>,
    BTreeMap<SheetItem, [f32; 2]>,
    Option<[f32; 2]>,
    BTreeSet<SheetItem>,
    Vec<CoordCallout>,
);

fn load_extras(ex: SavedSheetExtras) -> Option<UnpackedExtras> {
    let sheet = load_sheet(&ex.sheet)?;
    let center = ex.sheet_center.filter(|c| c[0].is_finite() && c[1].is_finite());
    let offsets = ex
        .item_offsets_mm
        .iter()
        .filter_map(|(k, &v)| (v[0].is_finite() && v[1].is_finite()).then(|| parse_item_key(k).map(|item| (item, v))).flatten())
        .collect();
    let legend_size = ex.legend_size_mm.filter(|s| s[0].is_finite() && s[1].is_finite() && s[0] > 0.0 && s[1] > 0.0);
    let removed = ex.removed_items.iter().filter_map(|s| parse_item_key(s)).collect();
    let callouts = ex
        .coord_callouts
        .into_iter()
        .filter(|g| g[0].is_finite() && g[1].is_finite())
        .map(|ground| CoordCallout { ground })
        .collect();
    Some((sheet, center, offsets, legend_size, removed, callouts))
}

pub(super) fn apply_active(d: &mut DrawingTabState, saved: SavedActiveSheet) -> bool {
    let Some((sheet, center, offsets, legend_size, removed, callouts)) = load_extras(saved.extras) else {
        return false;
    };
    d.sheet = sheet;
    d.title_ko = saved.title_ko;
    d.sheet_center = center;
    d.item_offsets_mm = offsets;
    d.legend_size_mm = legend_size;
    d.removed_items = removed;
    d.coord_callouts = callouts;
    d.user_composed = saved.user_composed;
    true
}

pub(super) fn load_stored(saved: SavedStoredSheet) -> Option<StoredSheet> {
    let title = saved.title.trim().to_owned();
    if title.is_empty() {
        return None;
    }
    let (sheet, sheet_center, item_offsets_mm, legend_size_mm, removed_items, coord_callouts) =
        load_extras(saved.extras)?;
    Some(StoredSheet { title, sheet, drawing_title: saved.drawing_title, sheet_center, item_offsets_mm, legend_size_mm, removed_items, coord_callouts })
}

fn rect_to_arr(r: SheetRectMm) -> [f64; 4] {
    [r.x_mm, r.y_mm, r.width_mm, r.height_mm]
}

fn arr_to_rect(a: [f64; 4]) -> Option<SheetRectMm> {
    a.iter().all(|v| v.is_finite()).then_some(SheetRectMm { x_mm: a[0], y_mm: a[1], width_mm: a[2], height_mm: a[3] })
}

fn save_sheet(s: &DrawingSheet) -> SavedDrawingSheet {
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
        legend_bold: s.legend_bold,
        legend_italic: s.legend_italic,
    }
}

fn load_sheet(s: &SavedDrawingSheet) -> Option<DrawingSheet> {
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
        title_block_visible: s.title_block_visible, legend_font_pt: s.legend_font_pt.clamp(6, 72),
        legend_bold: s.legend_bold, legend_italic: s.legend_italic,
    })
}

fn item_key(item: SheetItem) -> &'static str {
    match item {
        SheetItem::Legend => "legend", SheetItem::TitleBlock => "title_block",
        SheetItem::NorthArrow => "north_arrow", SheetItem::ScaleBar => "scale_bar",
        SheetItem::ScaleText => "scale_text", SheetItem::CrsLabel => "crs_label",
    }
}

fn parse_item_key(key: &str) -> Option<SheetItem> {
    match key {
        "legend" => Some(SheetItem::Legend), "title_block" => Some(SheetItem::TitleBlock),
        "north_arrow" => Some(SheetItem::NorthArrow), "scale_bar" => Some(SheetItem::ScaleBar),
        "scale_text" => Some(SheetItem::ScaleText), "crs_label" => Some(SheetItem::CrsLabel),
        _ => None,
    }
}
