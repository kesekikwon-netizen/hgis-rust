//! Serde DTOs and safe validation for `<survey>.strata-sheets.json` v1 (`sheet_sidecar.rs`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use strata_layout::sheet_composer::DrawingSheet;

use crate::tab_drawing::{CoordCallout, DrawingTabState, SheetItem, StoredSheet};

#[path = "sheet_sidecar_sheet.rs"]
mod sheet_dto;

use sheet_dto::{load_sheet, save_sheet, SavedDrawingSheet};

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
    pub(super) hidden_legend_rows: Vec<String>,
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

pub(super) fn save_active(d: &DrawingTabState) -> SavedActiveSheet {
    SavedActiveSheet {
        title_ko: d.title_ko.clone(),
        user_composed: d.user_composed,
        extras: save_extras(
            &d.sheet,
            d.sheet_center,
            &d.item_offsets_mm,
            d.legend_size_mm,
            &d.removed_items,
            &d.hidden_legend_rows,
            &d.coord_callouts,
        ),
    }
}

pub(super) fn save_stored(s: &StoredSheet) -> SavedStoredSheet {
    SavedStoredSheet {
        title: s.title.clone(),
        drawing_title: s.drawing_title.clone(),
        extras: save_extras(
            &s.sheet,
            s.sheet_center,
            &s.item_offsets_mm,
            s.legend_size_mm,
            &s.removed_items,
            &s.hidden_legend_rows,
            &s.coord_callouts,
        ),
    }
}

fn save_extras(
    sheet: &DrawingSheet,
    sheet_center: Option<[f64; 2]>,
    offsets: &BTreeMap<SheetItem, [f32; 2]>,
    legend_size_mm: Option<[f32; 2]>,
    removed: &BTreeSet<SheetItem>,
    hidden_legend_rows: &BTreeSet<String>,
    callouts: &[CoordCallout],
) -> SavedSheetExtras {
    SavedSheetExtras {
        sheet: save_sheet(sheet),
        sheet_center,
        item_offsets_mm: offsets.iter().map(|(&k, &v)| (item_key(k).to_owned(), v)).collect(),
        legend_size_mm,
        removed_items: removed.iter().map(|&item| item_key(item).to_owned()).collect(),
        hidden_legend_rows: hidden_legend_rows.iter().cloned().collect(),
        coord_callouts: callouts.iter().map(|c| c.ground).collect(),
    }
}

struct UnpackedExtras {
    sheet: DrawingSheet,
    sheet_center: Option<[f64; 2]>,
    item_offsets_mm: BTreeMap<SheetItem, [f32; 2]>,
    legend_size_mm: Option<[f32; 2]>,
    removed_items: BTreeSet<SheetItem>,
    hidden_legend_rows: BTreeSet<String>,
    coord_callouts: Vec<CoordCallout>,
}

fn load_extras(ex: SavedSheetExtras) -> Option<UnpackedExtras> {
    let sheet = load_sheet(&ex.sheet)?;
    let sheet_center = ex.sheet_center.filter(|c| c[0].is_finite() && c[1].is_finite());
    let item_offsets_mm = ex
        .item_offsets_mm
        .iter()
        .filter_map(|(k, &v)| (v[0].is_finite() && v[1].is_finite()).then(|| parse_item_key(k).map(|item| (item, v))).flatten())
        .collect();
    let legend_size_mm = ex
        .legend_size_mm
        .filter(|s| s[0].is_finite() && s[1].is_finite() && s[0] > 0.0 && s[1] > 0.0)
        .map(|s| [s[0].max(16.0), s[1].max(12.0)]);
    let removed_items = ex.removed_items.iter().filter_map(|s| parse_item_key(s)).collect();
    let hidden_legend_rows = ex.hidden_legend_rows.into_iter().filter(|s| !s.trim().is_empty()).collect();
    let coord_callouts = ex
        .coord_callouts
        .into_iter()
        .filter(|g| g[0].is_finite() && g[1].is_finite())
        .map(|ground| CoordCallout { ground })
        .collect();
    Some(UnpackedExtras {
        sheet,
        sheet_center,
        item_offsets_mm,
        legend_size_mm,
        removed_items,
        hidden_legend_rows,
        coord_callouts,
    })
}

pub(super) fn apply_active(d: &mut DrawingTabState, saved: SavedActiveSheet) -> bool {
    let Some(ex) = load_extras(saved.extras) else {
        return false;
    };
    d.sheet = ex.sheet;
    d.title_ko = saved.title_ko;
    d.sheet_center = ex.sheet_center;
    d.item_offsets_mm = ex.item_offsets_mm;
    d.legend_size_mm = ex.legend_size_mm;
    d.removed_items = ex.removed_items;
    d.hidden_legend_rows = ex.hidden_legend_rows;
    d.coord_callouts = ex.coord_callouts;
    d.user_composed = saved.user_composed;
    true
}

pub(super) fn load_stored(saved: SavedStoredSheet) -> Option<StoredSheet> {
    let title = saved.title.trim().to_owned();
    if title.is_empty() {
        return None;
    }
    let ex = load_extras(saved.extras)?;
    Some(StoredSheet {
        title,
        sheet: ex.sheet,
        drawing_title: saved.drawing_title,
        sheet_center: ex.sheet_center,
        item_offsets_mm: ex.item_offsets_mm,
        legend_size_mm: ex.legend_size_mm,
        removed_items: ex.removed_items,
        hidden_legend_rows: ex.hidden_legend_rows,
        coord_callouts: ex.coord_callouts,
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
