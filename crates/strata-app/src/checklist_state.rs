//! Checklist project state builder (`target/cpp-ref/src/core/ProjectStateBuilder.cpp:17-141`,
//! `ChecklistStateGeometry.cpp:61-90`, `ChecklistStateSheets.cpp:52-108`, `HeritagePledge.cpp:89-109`).
//!
//! Domain layers are the survey tables listed in the legend (`layer_key`), read from the live edit
//! buffers (including unsaved edits). Layout checks evaluate the active user-composed working sheet.

use std::collections::HashMap;

use serde_json::{json, Map, Value};
use strata_storage::survey_gpkg_read::SurveyFileTable;

use crate::app_state::StrataAppState;
use crate::tab_drawing::SheetItem;

/// `LayerOps::domainLayerKeys` 차례.
pub(crate) const DOMAIN_KEYS: [&str; 7] =
    ["survey_area", "feature_poly", "feature_line", "section_line", "control_points", "artifact_point", "trial_trench"];
/// `kMaxOffendersPerKey`.
const MAX_OFFENDERS: usize = 200;
/// `ProjectStateBuilder.cpp:13` — largest scale denominator that qualifies as 개별유구실측도.
const FEATURE_DETAIL_MAX_SCALE: f64 = 200.0;

/// 범례에 있는 조사 표 하나(C++ 프로젝트 레이어).
pub(crate) struct DomainLayer<'a> {
    pub(crate) table: &'a SurveyFileTable,
    pub(crate) name: String,
}

/// `domainLayersForKey(project, key)`.
pub(crate) fn layers_for<'a>(layers: &'a [DomainLayer<'a>], key: &str) -> impl Iterator<Item = &'a DomainLayer<'a>> {
    let key = key.to_owned();
    layers.iter().filter(move |l| l.table.table == key)
}

/// C++ `Offenders` — 키마다 걸린 도형(최대 200개)과 설명.
#[derive(Default)]
pub(crate) struct Offenders {
    items: HashMap<String, Vec<Value>>,
    counts: HashMap<String, usize>,
    notes: HashMap<String, String>,
}

impl Offenders {
    pub(crate) fn add(&mut self, key: &str, layer: &DomainLayer<'_>, fid: i64, label: &str) {
        let n = self.counts.entry(key.to_owned()).or_insert(0);
        *n += 1;
        if *n > MAX_OFFENDERS {
            return;
        }
        let item = json!({"layer_id": layer.table.table, "layer_name": layer.name, "fid": fid, "label": label});
        self.items.entry(key.to_owned()).or_default().push(item);
    }

    pub(crate) fn note(&mut self, key: &str, text: String) {
        self.notes.insert(key.to_owned(), text);
    }

    fn write_to(self, st: &mut Map<String, Value>) {
        let mut notes: Map<String, Value> = self.notes.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
        for (k, n) in &self.counts {
            if *n > MAX_OFFENDERS && !notes.contains_key(k) {
                notes.insert(k.clone(), Value::String(format!("{n}건 중 앞 {MAX_OFFENDERS}건만 목록에 보입니다.")));
            }
        }
        st.insert("offenders".to_owned(), Value::Object(self.items.into_iter().map(|(k, v)| (k, Value::Array(v))).collect()));
        st.insert("notes".to_owned(), Value::Object(notes));
    }
}

/// `featureLabel` — point_id·feature_no·section_id·artifact_no·survey_name·name 가운데 처음 찬 값, 없으면 「#fid」.
pub(crate) fn feature_label(f: &strata_storage::edit_buffer::FeatureRecord) -> String {
    ["point_id", "feature_no", "section_id", "artifact_no", "survey_name", "name"]
        .iter()
        .find_map(|k| attr(f, k).filter(|v| !v.is_empty()))
        .unwrap_or_else(|| format!("#{}", f.fid))
}

/// 칸 값(앞뒤 공백 뺌). 칸이 없거나 NULL 이면 None — QgsFields::lookupField 처럼 대소문자는 가리지 않는다.
pub(crate) fn attr(f: &strata_storage::edit_buffer::FeatureRecord, field: &str) -> Option<String> {
    f.attributes.iter().find(|(k, _)| k.eq_ignore_ascii_case(field)).map(|(_, v)| v.trim().to_owned())
}

/// `ProjectStateBuilder::empty`.
fn empty() -> Map<String, Value> {
    let v = json!({
        "survey_area_count": 0, "control_points_count": 0, "feature_poly_count": 0, "feature_line_count": 0,
        "project_crs_set": false, "project_crs_authid": "",
        "has_datum": false, "has_ellipsoid": false, "has_projection": false, "has_origin": false, "has_accuracy": false,
        "has_kind_period": true, "has_abstract_marker": false, "survey_is_polygon": false,
        "features_within_survey": true, "features_real_geometry": true, "geometries_valid": true,
        "geometries_nonempty": true, "geometries_nonzero_area": true, "export_crs_valid": true,
        "required_fields_filled": true, "control_points_point_id_unique": true, "feature_poly_feature_no_unique": true,
        "sheet_covers_targets": true, "sheet_has_elements": true, "HERITAGE_PLEDGE_SCOPE": true,
        "layout_exists:site_location": false, "layout_exists:feature_plan": false,
        "layout_exists:feature_detail": false, "layout_exists:survey_area_map": false,
    });
    v.as_object().cloned().unwrap_or_default()
}

/// Active composed working sheet snapshot evaluated against target extents
/// (`ProjectStateBuilder.cpp:89-139`, `ChecklistStateSheets.cpp:52-108`).
struct ComposedSheetSnapshot {
    /// Ground map extent `[min_x, min_y, max_x, max_y]` in work CRS metres (EPSG:5186 or EPSG:5187).
    map_ext: [f64; 4],
    scale_denom: f64,
    missing_elements: Vec<&'static str>,
}

fn union_extent(extents: impl Iterator<Item = [f64; 4]>) -> Option<[f64; 4]> {
    let mut acc: Option<[f64; 4]> = None;
    for b in extents {
        if !b.iter().all(|v| v.is_finite()) {
            continue;
        }
        acc = Some(match acc {
            None => b,
            Some(c) => [c[0].min(b[0]), c[1].min(b[1]), c[2].max(b[2]), c[3].max(b[3])],
        });
    }
    acc
}

/// Evaluates whether `sheet_ext` shows and/or covers `target` (`ChecklistStateSheets.cpp:74-82`).
/// Both boxes are in work CRS metres (EPSG:5186 or EPSG:5187).
fn sheet_view(sheet_ext: [f64; 4], target: Option<[f64; 4]>) -> (bool, bool) {
    let Some(t) = target else {
        return (false, false);
    };
    let point_like = t[2] <= t[0] || t[3] <= t[1];
    let overlaps = if point_like {
        let cx = 0.5 * (t[0] + t[2]);
        let cy = 0.5 * (t[1] + t[3]);
        cx >= sheet_ext[0] && cx <= sheet_ext[2] && cy >= sheet_ext[1] && cy <= sheet_ext[3]
    } else {
        sheet_ext[0] <= t[2] && sheet_ext[2] >= t[0] && sheet_ext[1] <= t[3] && sheet_ext[3] >= t[1]
    };
    if !overlaps {
        return (false, false);
    }
    // `ChecklistStateSheets.cpp:79-81` — half a percent of the frame absorbs rounding.
    let pad = 0.005 * (sheet_ext[2] - sheet_ext[0]).max(sheet_ext[3] - sheet_ext[1]);
    let covers = t[0] >= sheet_ext[0] - pad
        && t[2] <= sheet_ext[2] + pad
        && t[1] >= sheet_ext[1] - pad
        && t[3] <= sheet_ext[3] + pad;
    (true, covers)
}

fn apply_sheet_checks(
    sheet: &ComposedSheetSnapshot,
    layers: &[DomainLayer<'_>],
    work_crs: strata_types::crs::WorkCrs,
    sa_count: usize,
    has_features: bool,
    st: &mut Map<String, Value>,
    off: &mut Offenders,
) {
    let survey_ext = union_extent(
        layers_for(layers, "survey_area")
            .filter_map(|l| crate::survey_paint_layers::table_extent_in(l.table, work_crs)),
    );
    let features_ext = union_extent(
        layers_for(layers, "feature_poly")
            .chain(layers_for(layers, "feature_line"))
            .filter_map(|l| crate::survey_paint_layers::table_extent_in(l.table, work_crs)),
    );
    let (survey_shows, survey_covers) = sheet_view(sheet.map_ext, survey_ext);
    let (features_shows, features_covers) = sheet_view(sheet.map_ext, features_ext);

    // ProjectStateBuilder.cpp:105-117
    st.insert("layout_exists:site_location".to_owned(), json!(sa_count > 0 && survey_shows));
    st.insert("layout_exists:feature_plan".to_owned(), json!(has_features && features_shows));
    st.insert("layout_exists:survey_area_map".to_owned(), json!(sa_count > 0 && survey_shows));
    st.insert(
        "layout_exists:feature_detail".to_owned(),
        json!(has_features && features_shows && sheet.scale_denom <= FEATURE_DETAIL_MAX_SCALE),
    );

    // ProjectStateBuilder.cpp:120-137
    let mut cut: Vec<&'static str> = Vec::new();
    if survey_ext.is_some() && !survey_covers {
        cut.push("조사구역");
    }
    if features_ext.is_some() && !features_covers {
        cut.push("유구");
    }
    let covers = cut.is_empty();
    st.insert("sheet_covers_targets".to_owned(), json!(covers));
    if !covers {
        off.note("sheet_covers_targets", format!("잘린 것: {}", cut.join("·")));
    }
    let has_elements = sheet.missing_elements.is_empty();
    st.insert("sheet_has_elements".to_owned(), json!(has_elements));
    if !has_elements {
        off.note("sheet_has_elements", format!("빠진 것: {}", sheet.missing_elements.join("·")));
    }
}

/// Builds checklist state from legend survey tables, work CRS, heritage intranet status, and
/// active composed working sheet (`target/cpp-ref/src/core/ProjectStateBuilder.cpp:53-141`).
fn build_checklist_state(
    layers: &[DomainLayer<'_>],
    work_crs: strata_types::crs::WorkCrs,
    heritage_ok: bool,
    composed_sheet: Option<&ComposedSheetSnapshot>,
) -> Value {
    let work_epsg = strata_types::crs::CrsCode::from(work_crs).epsg_number();
    let mut st = empty();
    let mut off = Offenders::default();
    st.insert("HERITAGE_PLEDGE_SCOPE".to_owned(), json!(heritage_ok));
    st.insert("project_crs_set".to_owned(), json!(true));
    st.insert("project_crs_authid".to_owned(), json!(format!("EPSG:{work_epsg}")));
    off.note("project_crs_authid", format!("지금 EPSG:{work_epsg}"));
    let total = |key: &str| layers_for(layers, key).map(|l| l.table.layer.features.len()).sum::<usize>();
    let sa_count = total("survey_area");
    let fp_count = total("feature_poly");
    let fl_count = total("feature_line");
    st.insert("survey_area_count".to_owned(), json!(sa_count));
    st.insert("feature_poly_count".to_owned(), json!(fp_count));
    st.insert("feature_line_count".to_owned(), json!(fl_count));
    st.insert("control_points_count".to_owned(), json!(total("control_points")));
    crate::checklist_state_geometry::scan_geometry(layers, work_epsg, &mut st, &mut off);
    crate::checklist_state_fields::scan_fields(layers, &mut st, &mut off);
    let mut unique_numbers = true;
    for layer in layers_for(layers, "feature_poly") {
        for (fid, label) in crate::checklist_state_fields::feature_number_duplicates(layer.table) {
            unique_numbers = false;
            off.add("feature_poly_feature_no_unique", layer, fid, &label);
        }
    }
    st.insert("feature_poly_feature_no_unique".to_owned(), json!(unique_numbers));
    if let Some(sheet) = composed_sheet {
        apply_sheet_checks(sheet, layers, work_crs, sa_count, fp_count > 0 || fl_count > 0, &mut st, &mut off);
    }
    off.write_to(&mut st);
    Value::Object(st)
}

impl StrataAppState {
    fn composed_sheet_snapshot(&self) -> Option<ComposedSheetSnapshot> {
        if !self.has_composed_working_sheet() {
            return None;
        }
        let s = &self.drawing.sheet;
        let scale_denom = f64::from(s.scale_denominator);
        let center = self
            .drawing
            .sheet_center
            .or_else(|| self.reference_circle_centre())
            .unwrap_or(self.home_map.viewport.center_xy);
        if !center[0].is_finite() || !center[1].is_finite() {
            return None;
        }
        let half_w = scale_denom * (s.map_frame.width_mm / 1000.0) * 0.5;
        let half_h = scale_denom * (s.map_frame.height_mm / 1000.0) * 0.5;
        let map_ext = [center[0] - half_w, center[1] - half_h, center[0] + half_w, center[1] + half_h];
        // ChecklistStateSheets.cpp:87-108 (`missingSheetElements`).
        let mut missing_elements = Vec::new();
        if !self.sheet_item_on(SheetItem::NorthArrow) {
            missing_elements.push("방위");
        }
        if !self.sheet_item_on(SheetItem::ScaleBar) {
            missing_elements.push("축척");
        }
        if !self.sheet_item_on(SheetItem::Legend) {
            missing_elements.push("범례");
        }
        Some(ComposedSheetSnapshot { map_ext, scale_denom, missing_elements })
    }

    /// 「검수·제출」이 판정할 상태(C++ ProjectStateBuilder::fromProject(QgsProject::instance())).
    pub(crate) fn checklist_state(&self) -> Value {
        let layers: Vec<DomainLayer<'_>> = DOMAIN_KEYS
            .iter()
            .flat_map(|key| {
                self.left_layers.entries.iter().filter(move |e| e.layer_key == *key).filter_map(|e| {
                    let table = self.survey_tables.iter().find(|t| t.table == e.layer_key)?;
                    Some(DomainLayer { table, name: e.label_ko.clone() })
                })
            })
            .collect();
        // HeritagePledge.cpp:89-109 — fail warning when either legacy fixture polygons or downloaded
        // intranet `ref_heritage:*` layers are present in the project.
        let has_heritage = !self.home_map.real_survey.heritage_polys.is_empty()
            || self
                .left_layers
                .entries
                .iter()
                .any(|e| e.layer_key.starts_with(crate::heritage_run::KEY_PREFIX));
        let composed = self.composed_sheet_snapshot();
        build_checklist_state(&layers, self.work_crs, !has_heritage, composed.as_ref())
    }
}

#[cfg(test)]
#[path = "checklist_state_tests.rs"]
mod tests;
