//! Off-thread legend category extraction for geology (`지질도`) and soil (`토양도`) vector layers.
//!
//! Reads per-unit names and sorting keys during `ref_vector_data::load` (off the UI thread) so the
//! print layout legend can display real formation names (`지층`/`기호`, C++ `GeologyMapService.cpp:358-424`)
//! and official soil terrain names (`soil_type_geo`, C++ `SoilMapService.cpp:54-78, 140-171`),
//! filtered to the visible map frame (`legendFilterByMapEnabled`).

use std::collections::HashMap;

use strata_engine::{Cell, ColumnKind};
use strata_refmap::geology_era::era_rank;
use strata_refmap::geology_prepare::{ERA_COLUMN, ERA_TEXT_COLUMN, FORMATION_COLUMN, SYMBOL_COLUMN, TABLE as GEOLOGY_TABLE};
use strata_refmap::soil_prepare::{LABEL_COLUMN as SOIL_LABEL_COLUMN, TABLE as SOIL_TABLE};
use strata_refmap::soil_request::TERRAIN_FIELD;
use strata_refmap::soil_terrain::{terrain_name, TERRAIN, UNCLASSED};
use strata_refmap::soil_vworld_palette::{LEGEND_COLUMN as STD_LEGEND_COLUMN, RANK_COLUMN as STD_RANK_COLUMN};

use super::{PaintOf, RefVectorData};
use crate::ref_vector::elevation::Drawn;
use crate::ref_vector::{RefVectorLayers, Shapes};

/// Sentinel `Item::category` meaning the shape carries no legend category.
pub(crate) const NO_CATEGORY: u16 = u16::MAX;

/// One distinct legend category extracted from a reference vector table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LegendCategory {
    pub(crate) label: String,
    pub(crate) fill: [u8; 4],
    pub(crate) stroke: [u8; 4],
    pub(crate) sort_rank: usize,
    pub(crate) sort_key: String,
}

/// Result of querying a layer's layout-legend categories within a work-CRS bounding box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LayerLegendCategories {
    /// Layer shapes are not loaded yet or are in a different work CRS.
    NotReady,
    /// Layer has no category metadata; `has_visible` says whether any item reaches the frame.
    Uncategorized { has_visible: bool },
    /// Distinct categories whose polygons intersect the frame, sorted in legend order.
    Categorized(Vec<LegendCategory>),
}

pub(super) enum CategoryColumns {
    None,
    Geology {
        formation: Option<usize>,
        symbol: Option<usize>,
        era: Option<usize>,
        era_class: Option<usize>,
    },
    Soil {
        terrain: Option<usize>,
        label: Option<usize>,
    },
    /// Any categorized polygon layer carrying `ka_legend` (+ optional `ka_rank`), e.g. VWorld soil
    /// topics and offline DEM landform classification.
    Standard {
        legend: usize,
        rank: Option<usize>,
    },
}

fn find_col<'a>(facts_cols: &'a [(String, ColumnKind)], target: &str) -> Option<&'a str> {
    facts_cols.iter().find(|(n, _)| n.eq_ignore_ascii_case(target)).map(|(n, _)| n.as_str())
}

fn push_col<'a>(cols: &mut Vec<&'a str>, found: Option<&'a str>) -> Option<usize> {
    let name = found?;
    let idx = cols.len();
    cols.push(name);
    Some(idx)
}

/// Appends optional geology/soil category columns strictly after `PolygonFill` color columns.
pub(super) fn append_category_columns<'a>(
    table: &str,
    facts_cols: &'a [(String, ColumnKind)],
    cols: &mut Vec<&'a str>,
) -> CategoryColumns {
    if table == GEOLOGY_TABLE {
        let formation = push_col(cols, find_col(facts_cols, FORMATION_COLUMN));
        let symbol = push_col(cols, find_col(facts_cols, SYMBOL_COLUMN));
        let era = push_col(cols, find_col(facts_cols, ERA_TEXT_COLUMN));
        let era_class = push_col(cols, find_col(facts_cols, ERA_COLUMN));
        if formation.is_some() || symbol.is_some() {
            return CategoryColumns::Geology { formation, symbol, era, era_class };
        }
    } else if table == SOIL_TABLE {
        let terrain = push_col(cols, find_col(facts_cols, TERRAIN_FIELD));
        let label = push_col(cols, find_col(facts_cols, SOIL_LABEL_COLUMN));
        if terrain.is_some() || label.is_some() {
            return CategoryColumns::Soil { terrain, label };
        }
    } else if let Some(legend) = push_col(cols, find_col(facts_cols, STD_LEGEND_COLUMN)) {
        let rank = push_col(cols, find_col(facts_cols, STD_RANK_COLUMN));
        return CategoryColumns::Standard { legend, rank };
    }
    CategoryColumns::None
}

pub(super) struct CategoryBuilder {
    mode: CategoryColumns,
    by_key: HashMap<String, u16>,
}

impl CategoryBuilder {
    pub(super) fn new(mode: CategoryColumns) -> Self {
        Self { mode, by_key: HashMap::new() }
    }

    pub(super) fn category_for(&mut self, cells: &[Cell], paint: PaintOf, out: &mut Vec<LegendCategory>) -> u16 {
        match self.mode {
            CategoryColumns::None => NO_CATEGORY,
            CategoryColumns::Geology { formation, symbol, era, era_class } => {
                let form = cell_text(cells, formation);
                let sym = cell_text(cells, symbol);
                let label = if !form.is_empty() { form.clone() } else { sym.clone() };
                if label.is_empty() {
                    return NO_CATEGORY;
                }
                let dedup = if !sym.is_empty() { sym.clone() } else { label.clone() };
                if let Some(&idx) = self.by_key.get(&dedup) {
                    // Upgrade symbol-only fallback if a later row carries the full formation name.
                    if !form.is_empty() && out[usize::from(idx)].label == sym {
                        out[usize::from(idx)].label = form;
                    }
                    return idx;
                }
                let era_txt = cell_text(cells, era);
                let rank_src = if !era_txt.is_empty() { era_txt } else { cell_text(cells, era_class) };
                self.insert(dedup.clone(), LegendCategory { label, fill: paint.fill, stroke: paint.stroke, sort_rank: era_rank(&rank_src), sort_key: dedup }, out)
            }
            CategoryColumns::Soil { terrain, label } => {
                if let Some(code) = cell_code(cells, terrain) {
                    let rank = TERRAIN.iter().position(|t| t.code == code).unwrap_or(TERRAIN.len());
                    let name = terrain_name(&code).to_owned();
                    let dedup = if name == UNCLASSED { UNCLASSED.to_owned() } else { code };
                    if let Some(&idx) = self.by_key.get(&dedup) {
                        return idx;
                    }
                    return self.insert(dedup.clone(), LegendCategory { label: name, fill: paint.fill, stroke: paint.stroke, sort_rank: rank, sort_key: dedup }, out);
                }
                let fallback = cell_text(cells, label);
                if fallback.is_empty() {
                    return NO_CATEGORY;
                }
                if let Some(&idx) = self.by_key.get(&fallback) {
                    return idx;
                }
                self.insert(fallback.clone(), LegendCategory { label: fallback.clone(), fill: paint.fill, stroke: paint.stroke, sort_rank: TERRAIN.len(), sort_key: fallback }, out)
            }
            CategoryColumns::Standard { legend, rank } => {
                let name = cell_text(cells, Some(legend));
                if name.is_empty() {
                    return NO_CATEGORY;
                }
                if let Some(&idx) = self.by_key.get(&name) {
                    return idx;
                }
                let sort_rank = cell_rank(cells, rank).unwrap_or(usize::MAX);
                self.insert(name.clone(), LegendCategory { label: name.clone(), fill: paint.fill, stroke: paint.stroke, sort_rank, sort_key: name }, out)
            }
        }
    }

    fn insert(&mut self, key: String, cat: LegendCategory, out: &mut Vec<LegendCategory>) -> u16 {
        let Ok(idx) = u16::try_from(out.len()) else { return NO_CATEGORY; };
        if idx == NO_CATEGORY {
            return NO_CATEGORY;
        }
        out.push(cat);
        self.by_key.insert(key, idx);
        idx
    }
}

fn cell_text(cells: &[Cell], idx: Option<usize>) -> String {
    match idx.and_then(|i| cells.get(i)) {
        Some(Cell::Text(s)) => s.trim().to_owned(),
        _ => String::new(),
    }
}

fn cell_rank(cells: &[Cell], idx: Option<usize>) -> Option<usize> {
    match idx.and_then(|i| cells.get(i)) {
        Some(Cell::Integer(n)) => usize::try_from(*n).ok(),
        Some(Cell::Text(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

fn cell_code(cells: &[Cell], idx: Option<usize>) -> Option<String> {
    let i = idx?;
    match cells.get(i) {
        Some(Cell::Text(s)) => Some(s.trim().to_owned()),
        Some(Cell::Integer(n)) if *n >= 0 => Some(format!("{n:02}")),
        Some(Cell::Null) | None => Some(String::new()),
        _ => Some(String::new()),
    }
}

pub(crate) fn categories_within_data(data: &RefVectorData, within: [f64; 4]) -> LayerLegendCategories {
    let min_x = within[0].min(within[2]);
    let max_x = within[0].max(within[2]);
    let min_y = within[1].min(within[3]);
    let max_y = within[1].max(within[3]);
    let [ox, oy] = data.origin;
    let reaches = |b: &[f32; 4]| {
        ox + f64::from(b[0]) <= max_x
            && ox + f64::from(b[2]) >= min_x
            && oy + f64::from(b[1]) <= max_y
            && oy + f64::from(b[3]) >= min_y
    };
    if data.categories.is_empty() {
        let has_visible = data.items.iter().any(|item| reaches(&item.bbox));
        return LayerLegendCategories::Uncategorized { has_visible };
    }
    let mut seen = vec![false; data.categories.len()];
    for item in &data.items {
        let idx = usize::from(item.category);
        if idx < seen.len() && !seen[idx] && reaches(&item.bbox) {
            seen[idx] = true;
        }
    }
    let mut found: Vec<LegendCategory> = data
        .categories
        .iter()
        .enumerate()
        .filter(|(i, _)| seen[*i])
        .map(|(_, cat)| cat.clone())
        .collect();
    found.sort_by(|a, b| a.sort_rank.cmp(&b.sort_rank).then_with(|| a.sort_key.cmp(&b.sort_key)));
    LayerLegendCategories::Categorized(found)
}

impl RefVectorLayers {
    /// Returns legend categories intersecting `within` (work CRS `work_epsg`), or `NotReady`
    /// while shapes are loading or belong to a stale CRS.
    pub(crate) fn legend_categories_within(&self, key: &str, work_epsg: u32, within: [f64; 4]) -> LayerLegendCategories {
        let Some(layer) = self.layers.iter().find(|l| l.key == key) else {
            return LayerLegendCategories::NotReady;
        };
        if layer.spec.work_epsg != work_epsg {
            return LayerLegendCategories::NotReady;
        }
        let Shapes::Ready(Drawn::Shapes(data)) = &layer.shapes else {
            return LayerLegendCategories::NotReady;
        };
        categories_within_data(data, within)
    }
}
