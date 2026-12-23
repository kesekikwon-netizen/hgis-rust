//! 레이어 메뉴를 만들 때 보는 레이어 상태 — 범례 줄(layer_key)과 그 조사 표에서. C++ showLayerTreeContextMenu(:216-238)이
//! QGIS 레이어에서 읽는 값(벡터·유효·도형 수·형식·조사 파일·참조·xyz·묶음 맨 아래·불투명도·라벨)을 같은 뜻으로 모은다.

use strata_types::schema::LegendGroup;

use crate::app_state::picture_layers::PICTURE_PREFIX;
use crate::app_state::StrataAppState;
use crate::layer_menu_label::{describe_label, LabelSetting};
use crate::layer_menu_model::{menu_kind, LayerMenuInput, MenuGeom};
use crate::ref_vector::data::Look;
use crate::survey_style::{detect_name_field, label_rule, GeomKind, LabelRule, LABEL_SIZE_PT};

/// 우리 라벨 모양 → QGIS 라벨이 하는 일.
fn label_setting(rule: &LabelRule) -> LabelSetting {
    match rule {
        LabelRule::Area1 | LabelRule::Area2 => LabelSetting::Area(None),
        LabelRule::NameWithArea(f) => LabelSetting::Area(Some(f.clone())),
        LabelRule::Field(f) => LabelSetting::Field(f.clone()),
        LabelRule::Empty => LabelSetting::Empty,
        LabelRule::None => LabelSetting::Unconfigured,
    }
}

impl StrataAppState {
    /// Zero-filesystem-stat label-column caption for per-frame layer row rendering (`gui_layer_panel_rows.rs`).
    /// Matches `layer_menu_input(key).filter(|i| i.has_labeling).map(|i| i.label.caption)` without calling `Path::is_file`/`exists`.
    pub(crate) fn layer_row_label_caption(&self, key: &str) -> Option<String> {
        let entry = self.left_layers.entries.iter().find(|e| e.layer_key == key)?;
        let t = self.survey_tables.iter().find(|t| t.table == key)?;
        let g = t.geometry_type.to_ascii_uppercase();
        let (geom_kind, polygon) = if g.contains("POLYGON") {
            (GeomKind::Polygon, true)
        } else if g.contains("LINE") {
            (GeomKind::Line, false)
        } else {
            (GeomKind::Point, false)
        };
        let rule = self
            .home_map
            .real_survey
            .label_views
            .get(key)
            .and_then(|v| v.rule.clone())
            .unwrap_or_else(|| label_rule(key, geom_kind, &t.columns));
        let setting = label_setting(&rule);
        if setting == LabelSetting::Unconfigured {
            return None;
        }
        let fields: Vec<String> = std::iter::once("fid".to_owned())
            .chain(t.columns.iter().map(|(c, _)| c.clone()))
            .collect();
        let is_picture = key.starts_with(PICTURE_PREFIX) || self.pictures.layers.iter().any(|p| p.key == key);
        let vector = entry.group != LegendGroup::Basemap
            && key != "vworld_cadastral_wms"
            && crate::ref_tile_layers::ref_tile_layer(key).is_none()
            && !is_picture
            && !matches!(self.ref_vectors.spec_of(key).map(|s| &s.look), Some(Look::Heights { .. } | Look::Relief { .. }));
        let info = describe_label(&setting, &fields, vector, polygon, key, entry.group == LegendGroup::Cadastral);
        Some(info.caption)
    }

    /// 범례의 그 레이어(layer_key)로 메뉴 입력을 만든다. 없는 레이어면 None.
    pub(crate) fn layer_menu_input(&self, key: &str) -> Option<LayerMenuInput> {
        let entry = self.left_layers.entries.iter().find(|e| e.layer_key == key)?;
        let table = self.survey_tables.iter().find(|t| t.table == key);
        let spec = self.ref_vectors.spec_of(key);
        let look = spec.map(|s| &s.look);
        let is_picture =
            key.starts_with(PICTURE_PREFIX) || self.pictures.layers.iter().any(|p| p.key == key);
        let buffer = Self::parse_buffer_key_for_menu(key);
        let contour_points = self.resolve_contour_points_for_menu(key);
        // Exclude basemaps, WMS/reference tiles, DEM/relief elevation grids, and `picture:*` rasters.
        let vector = entry.group != LegendGroup::Basemap
            && key != "vworld_cadastral_wms"
            && crate::ref_tile_layers::ref_tile_layer(key).is_none()
            && !is_picture
            && !matches!(look, Some(Look::Heights { .. } | Look::Relief { .. }));
        let geom = if let Some(t) = table {
            let g = t.geometry_type.to_ascii_uppercase();
            if g.contains("POLYGON") {
                Some(MenuGeom::Polygon)
            } else if g.contains("LINE") {
                Some(MenuGeom::Line)
            } else {
                Some(MenuGeom::Point)
            }
        } else if let Some((_, is_ring)) = buffer {
            Some(if is_ring { MenuGeom::Line } else { MenuGeom::Point })
        } else if contour_points.is_some() || key.starts_with("contour:") && key.ends_with(":points") {
            Some(MenuGeom::Point)
        } else {
            match look {
                Some(Look::Points { .. }) => Some(MenuGeom::Point),
                Some(Look::Lines { .. }) => Some(MenuGeom::Line),
                Some(Look::Polygons { .. }) => Some(MenuGeom::Polygon),
                None if vector => Some(MenuGeom::Polygon),
                _ => None,
            }
        };
        let valid = if table.is_some() {
            true
        } else if let Some((meters, _)) = buffer {
            self.home_map.real_survey.distance_rings.contains_key(&meters)
        } else if key.starts_with("contour:") && key.ends_with(":points") {
            contour_points.as_ref().is_some_and(|p| p.is_file())
        } else if is_picture {
            self.pictures.layers.iter().find(|p| p.key == key).is_some_and(|p| p.file.is_file())
        } else if let Some(s) = spec {
            if matches!(s.look, Look::Heights { .. } | Look::Relief { .. }) {
                s.file.exists()
            } else {
                s.file.is_file()
            }
        } else {
            true
        };
        let (feature_count, export5179_count_deferred) = if let Some(t) = table {
            (t.layer.features.len(), false)
        } else if let Some((meters, is_ring)) = buffer {
            let n = self.home_map.real_survey.distance_rings.get(&meters).map_or(0, |r| {
                if is_ring { r.lines.len() } else { r.labels.len() }
            });
            (n, false)
        } else if let Some(loaded) = self.ref_vectors.loaded_row_count(key) {
            (loaded, false)
        } else if spec.is_some() && vector && entry.feature_count == 0 {
            (0, valid)
        } else {
            (entry.feature_count, false)
        };
        let export5179_missing_crs = if let Some(t) = table {
            t.srs_id <= 0
        } else if spec.is_some() {
            self.ref_vectors.is_raw_local(key)
        } else {
            false
        };
        let reference = entry.group != LegendGroup::SurveyData;
        let kind = menu_kind(key, vector, reference);
        let columns = table.map(|t| t.columns.clone()).unwrap_or_default();
        // QGIS 는 GPKG 의 fid 를 맨 앞 항목으로 보인다.
        let fields: Vec<String> = if table.is_some() {
            std::iter::once("fid".to_owned()).chain(columns.iter().map(|(c, _)| c.clone())).collect()
        } else {
            Vec::new()
        };
        let geom_kind = match geom {
            Some(MenuGeom::Polygon) => GeomKind::Polygon,
            Some(MenuGeom::Line) => GeomKind::Line,
            _ => GeomKind::Point,
        };
        let view = self.home_map.real_survey.label_views.get(key);
        let rule = match (table, view.and_then(|v| v.rule.clone())) {
            (Some(_), Some(r)) => r,
            (Some(_), None) => label_rule(key, geom_kind, &columns),
            (None, _) => LabelRule::None,
        };
        let setting = label_setting(&rule);
        let label = describe_label(&setting, &fields, vector, geom == Some(MenuGeom::Polygon), key, entry.group == LegendGroup::Cadastral);
        let same_group: Vec<&str> = self.left_layers.entries.iter().filter(|e| e.group == entry.group).map(|e| e.layer_key.as_str()).collect();
        Some(LayerMenuInput {
            kind,
            vector,
            valid,
            feature_count,
            geom,
            busy: false,
            survey_open: self.survey_path.is_some(),
            own_survey: table.is_some() && self.survey_path.is_some(),
            read_only: entry.read_only,
            reference_or_cadastral: reference,
            shp: spec.is_some_and(|s| s.file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("shp"))),
            xyz: entry.group == LegendGroup::Basemap,
            at_group_bottom: same_group.last() == Some(&key),
            opacity: f64::from(entry.opacity),
            has_labeling: setting != LabelSetting::Unconfigured,
            labels_visible: setting != LabelSetting::Unconfigured && self.home_map.real_survey.is_label_visible(&entry.label_ko),
            current_label_field: match &rule {
                LabelRule::Field(f) | LabelRule::NameWithArea(f) => f.clone(),
                _ if table.is_some() => detect_name_field(&columns),
                _ => String::new(),
            },
            show_area: matches!(rule, LabelRule::Area1 | LabelRule::Area2 | LabelRule::NameWithArea(_)),
            label_size_pt: view.and_then(|v| v.size_tenths).map_or(f64::from(LABEL_SIZE_PT), |t| f64::from(t) / 10.0),
            label,
            fields,
            export5179_missing_crs,
            export5179_count_deferred,
            export5179_running: self.is_export5179_running(),
        })
    }
}

#[cfg(test)]
#[path = "layer_menu_input_tests.rs"]
mod tests;
