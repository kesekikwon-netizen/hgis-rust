//! Cadastral parcel copy/paste (`Ctrl+C` / `Ctrl+V`) into 「지적도 · 복사한 필지」
//! (`target/cpp-ref/src/core/ParcelClipboard.cpp:14-137`, `src/app/KaParcelCopyKeys.cpp:36-63`).

#[path = "parcel_clipboard_copy.rs"]
mod copy;

use std::collections::BTreeMap;

use strata_engine::Transformer;
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::app_state_layer_remove::UndoStep;
use crate::left_layer_panel::LayerTreeEntry;
use crate::ref_vector::cadastral::layer::CADASTRAL_KEY;
use crate::survey_style::DomainStyle;

/// Table key and legend title (`ParcelClipboard.cpp:15`).
pub(crate) const CADASTRAL_COPY_KEY: &str = "cadastral_copied";
pub(crate) const CADASTRAL_COPY_TITLE: &str = "지적도 · 복사한 필지";

/// One copied cadastral parcel (`ParcelClipboard.h:25-32`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CopiedParcel {
    /// Each element is one polygon (`outer` + optional hole rings) in `crs_epsg`.
    pub(crate) polygons: Vec<Vec<Vec<[f64; 2]>>>,
    pub(crate) crs_epsg: u32,
    pub(crate) columns: Vec<(String, String)>,
    pub(crate) attributes: BTreeMap<String, String>,
    pub(crate) color: [u8; 3],
    pub(crate) labels: bool,
}

pub(super) fn is_reserved_column(name: &str) -> bool {
    name.eq_ignore_ascii_case("fid") || name.eq_ignore_ascii_case("geom") || name.eq_ignore_ascii_case("geometry")
}

pub(super) fn sanitize_columns(cols: &[(String, String)]) -> Vec<(String, String)> {
    cols.iter().filter(|(n, _)| !is_reserved_column(n)).cloned().collect()
}

pub(crate) fn polygon_wkt(rings: &[Vec<[f64; 2]>]) -> String {
    let body: Vec<String> = rings
        .iter()
        .map(|r| format!("({})", r.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(", ")))
        .collect();
    format!("POLYGON ({})", body.join(", "))
}

impl StrataAppState {
    pub(crate) fn is_cadastral_layer_key(&self, key: &str) -> bool {
        if key == "vworld_cadastral_wms" {
            return false;
        }
        if key == CADASTRAL_KEY || key == CADASTRAL_COPY_KEY {
            return true;
        }
        self.left_layers.entries.iter().any(|e| e.layer_key == key && e.group == LegendGroup::Cadastral)
    }

    pub(crate) fn is_editable_survey_layer_key(&self, key: &str) -> bool {
        self.left_layers
            .entries
            .iter()
            .any(|e| e.layer_key == key && e.group == LegendGroup::SurveyData && !e.read_only)
    }

    /// Paste `parcel_clipboard` into 「지적도 · 복사한 필지」 as one atomic Undo step
    /// (`ParcelClipboard.cpp:95-135`, `KaParcelCopyKeys.cpp:52-63`).
    pub(crate) fn paste_copied_parcels(&mut self) -> usize {
        if self.home_map.parcel_clipboard.is_empty() {
            self.show_status_message("복사한 지적 필지가 없습니다. 도형선택으로 필지를 고른 뒤 Ctrl+C 하세요.");
            return 0;
        }
        let parcels = self.home_map.parcel_clipboard.clone();
        let first = &parcels[0];
        let existing_idx = self.survey_tables.iter().position(|t| t.table == CADASTRAL_COPY_KEY);
        let target_srs = match existing_idx {
            Some(i) => match u32::try_from(self.survey_tables[i].srs_id).ok().filter(|&s| s > 0) {
                Some(s) => s,
                None => {
                    self.show_status_message("「지적도 · 복사한 필지」 줄에 붙이지 못했습니다.");
                    return 0;
                }
            },
            // Always create in the current work CRS (EPSG:5186 or EPSG:5187) so GPKG save always succeeds.
            None => strata_types::crs::CrsCode::from(self.work_crs).epsg_number(),
        };
        let target_columns = match existing_idx {
            Some(i) => sanitize_columns(&self.survey_tables[i].columns),
            None => {
                let cols = sanitize_columns(&first.columns);
                if cols.is_empty() {
                    vec![("PNU".to_owned(), "TEXT".to_owned()), ("JIBUN".to_owned(), "TEXT".to_owned())]
                } else {
                    cols
                }
            }
        };
        let mut additions: Vec<(String, BTreeMap<String, String>)> = Vec::new();
        for parcel in &parcels {
            // Validate source CRS even when equal to target_srs (unknown CRS is an error, never a pass-through).
            let Ok(checked) = Transformer::new(parcel.crs_epsg, target_srs) else { continue };
            let tr = (parcel.crs_epsg != target_srs).then_some(checked);
            let mut attrs = BTreeMap::new();
            for (col, _) in &target_columns {
                if let Some((_, val)) = parcel.attributes.iter().find(|(k, _)| k.eq_ignore_ascii_case(col)) {
                    attrs.insert(col.clone(), val.clone());
                }
            }
            for poly in &parcel.polygons {
                let moved = match &tr {
                    Some(t) => match poly.iter().map(|r| t.transform_all(r)).collect::<Result<Vec<_>, _>>() {
                        Ok(m) => m,
                        Err(_) => continue,
                    },
                    None => poly.clone(),
                };
                if moved.is_empty() || moved.iter().any(|r| r.len() < 4) {
                    continue;
                }
                additions.push((polygon_wkt(&moved), attrs.clone()));
            }
        }
        if additions.is_empty() {
            self.show_status_message("붙일 수 있는 필지가 없었습니다.");
            return 0;
        }
        let added = additions.len();
        match existing_idx {
            Some(i) => {
                if self.survey_tables[i].layer.change_add_delete(&[], additions, &[]).is_none() {
                    self.show_status_message("「지적도 · 복사한 필지」 줄에 붙이지 못했습니다.");
                    return 0;
                }
            }
            None => {
                let Ok(srs_i32) = i32::try_from(target_srs) else {
                    self.show_status_message("「지적도 · 복사한 필지」 줄에 붙이지 못했습니다.");
                    return 0;
                };
                let mut layer = LayerEditBuffer::default();
                if layer.change_add_delete(&[], additions, &[]).is_none() {
                    self.show_status_message("「지적도 · 복사한 필지」 줄에 붙이지 못했습니다.");
                    return 0;
                }
                self.survey_tables.push(SurveyFileTable {
                    table: CADASTRAL_COPY_KEY.to_owned(),
                    srs_id: srs_i32,
                    geometry_type: "POLYGON".to_owned(),
                    columns: target_columns,
                    layer,
                    baseline: Vec::new(),
                });
                let [r, g, b] = first.color;
                self.home_map.real_survey.layer_styles.insert(
                    CADASTRAL_COPY_KEY.to_owned(),
                    DomainStyle {
                        fill: [0, 0, 0, 0],
                        stroke: [r, g, b, 255],
                        stroke_width_mm: 0.2,
                        marker_size_mm: 3.5,
                        casing: None,
                        mode: Default::default(),
                        dashed: false,
                    },
                );
                self.home_map.real_survey.label_visible.insert(CADASTRAL_COPY_TITLE.to_owned(), first.labels);
            }
        }
        if !self.left_layers.entries.iter().any(|e| e.layer_key == CADASTRAL_COPY_KEY) {
            self.left_layers.entries.insert(
                0,
                LayerTreeEntry {
                    layer_key: CADASTRAL_COPY_KEY.to_owned(),
                    label_ko: CADASTRAL_COPY_TITLE.to_owned(),
                    group: LegendGroup::Cadastral,
                    visible: true,
                    opacity: 1.0,
                    brightness: 0.0,
                    read_only: true,
                    snap_enabled: true,
                    feature_count: 0,
                },
            );
        }
        self.home_map.real_survey.layer_visible.insert(CADASTRAL_COPY_TITLE.to_owned(), true);
        self.redo_tables.clear();
        self.undo_tables.push(UndoStep::Table(CADASTRAL_COPY_KEY.to_owned()));
        self.is_dirty = true;
        self.after_layer_edit(CADASTRAL_COPY_KEY);
        self.show_status_message(format!(
            "필지 {added}개를 같은 자리에 붙였습니다. 「지적도 · 복사한 필지」 줄에 있습니다."
        ));
        added
    }
}

#[cfg(test)]
#[path = "parcel_copy_resolve_tests.rs"]
mod resolve_tests;
