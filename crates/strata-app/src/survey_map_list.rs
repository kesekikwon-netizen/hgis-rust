//! Survey workspace sidecar (`<survey name>.strata-maps.json`) persistence and restore
//! (`target/cpp-ref/src/app/MainWindowSession.cpp:299-368`, S3-15c).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use strata_engine::ShapeKind;
use strata_types::crs::CrsCode;

use crate::app_state::picture_layers::{picture_layer_of, PICTURE_PREFIX};
use crate::app_state::user_files::{user_look, user_shapefile, USER_PREFIX};
use crate::app_state::StrataAppState;
use crate::heritage_run::{dataset_of_key, KEY_PREFIX as HERITAGE_PREFIX};
use crate::left_layer_panel::LayerTreeEntry;
use crate::ref_tile_layers::{ensure_row, history::MAP_1919, ref_tile_layer, RefTileLayer};
use crate::ref_vector::cadastral::layer::{kept_style, CADASTRAL_KEY};
use crate::ref_vector::data::{LabelLook, LoadSpec, Look, PolygonFill};
use crate::ref_vector::map::{dem_landform_spec, ref_map_kind_by_key, DEM_LANDFORM_KEY, DEM_LANDFORM_TITLE};
use crate::topo_download::dem::{files_of, DEM_KEY, RELIEF_KEY};
use crate::topo_download::post::{held_topographic_merge, topo_spec, TOPO_KEY, TOPO_TITLE};

#[path = "survey_map_list_io.rs"]
mod io;

pub(crate) use io::list_path;
use io::{KeptList, KeptRow, LabelViewDto, StyleDto, VERSION};

const CONTOUR_PREFIX: &str = "contour:";

/// Rows whose layers can be reconstructed from files in the survey folder or tile definitions.
fn kept_key(key: &str) -> bool {
    [TOPO_KEY, DEM_KEY, RELIEF_KEY, CADASTRAL_KEY, DEM_LANDFORM_KEY].contains(&key)
        || ref_map_kind_by_key(key).is_some()
        || ref_tile_layer(key).is_some()
        || (key.starts_with(USER_PREFIX) && !key.starts_with("user:buffer_"))
        || key.starts_with(PICTURE_PREFIX)
        || key.starts_with(CONTOUR_PREFIX)
        || key.starts_with(HERITAGE_PREFIX)
}

impl StrataAppState {
    fn effective_row_visible(&self, entry: &LayerTreeEntry) -> bool {
        if let Some(s) = self.align.vector.as_ref().filter(|s| !s.saved && s.original.key == entry.layer_key) {
            return s.original.visible;
        }
        self.home_map.real_survey.is_layer_visible(&entry.label_ko)
    }

    /// Writes `<survey>.strata-maps.json` atomically; removes an owned sidecar when empty.
    pub(crate) fn write_survey_map_list(&self, survey: &Path) -> std::io::Result<()> {
        let list_file = list_path(survey);
        let folder = std::path::absolute(survey)?.parent().map(Path::to_path_buf).unwrap_or_default();
        let from_folder = |file: &Path| file.strip_prefix(&folder).unwrap_or(file).to_path_buf();
        let rows: Vec<KeptRow> = self.left_layers.entries.iter().filter(|e| kept_key(&e.layer_key)).map(|e| {
            if let Some(s) = self.align.vector.as_ref().filter(|s| !s.saved && s.original.key == e.layer_key) {
                return KeptRow {
                    key: e.layer_key.clone(), title: e.label_ko.clone(), visible: s.original.visible, opacity: s.original.opacity,
                    file: Some(from_folder(&s.original.spec.file)),
                    table: (!s.original.spec.table.is_empty()).then(|| s.original.spec.table.clone()),
                    raw_local: self.ref_vectors.is_raw_local(&e.layer_key), knock_out_white: None,
                };
            }
            let spec = self.ref_vectors.spec_of(&e.layer_key);
            let picture = self.pictures.layers.iter().find(|l| l.key == e.layer_key);
            KeptRow {
                key: e.layer_key.clone(), title: e.label_ko.clone(), visible: self.effective_row_visible(e), opacity: e.opacity,
                file: spec.map(|s| from_folder(&s.file)).or_else(|| picture.map(|l| from_folder(&l.file))),
                table: spec.and_then(|s| (!s.table.is_empty()).then(|| s.table.clone())),
                raw_local: self.ref_vectors.is_raw_local(&e.layer_key), knock_out_white: picture.map(|l| l.knock_out_white),
            }
        }).collect();
        let rs = &self.home_map.real_survey;
        let layer_styles = rs.layer_styles.iter().map(|(k, &s)| (k.clone(), StyleDto::from_style(s))).collect();
        let label_views = rs.label_views.iter().filter_map(|(k, v)| LabelViewDto::from_view(v).map(|d| (k.clone(), d))).collect();
        let (mut layer_visible, mut label_visible) = (BTreeMap::new(), BTreeMap::new());
        for e in &self.left_layers.entries {
            if !self.effective_row_visible(e) { layer_visible.insert(e.layer_key.clone(), false); }
            if !rs.is_label_visible(&e.label_ko) { label_visible.insert(e.layer_key.clone(), false); }
        }
        let mut payload = KeptList { version: VERSION, rows, layer_styles, label_views, layer_visible, label_visible, workspace_base_sha256: None };
        if payload.is_empty() { return io::remove_if_owned(&list_file); }
        payload.workspace_base_sha256 = io::workspace_base_sha256(survey);
        let text = serde_json::to_string_pretty(&payload).map_err(std::io::Error::other)?;
        io::atomic_write_json(&list_file, text.as_bytes())
    }

    /// Restores kept maps, styles, label views, and `layer_key`-keyed visibility on survey open.
    pub(crate) fn restore_survey_maps(&mut self) {
        let Some(survey) = self.survey_path.clone() else { return };
        let Some(folder) = crate::survey_folder::survey_folder(Some(&survey)) else { return };
        let Some(list) = io::read_list(&list_path(&survey)) else { return };
        if let Some(saved_sha) = list.workspace_base_sha256.as_deref() {
            if !io::is_valid_sha256_hex(saved_sha) || io::workspace_base_sha256(&survey).as_deref() != Some(saved_sha) { return; }
        }
        let before: Vec<String> = self.left_layers.entries.iter().map(|e| e.layer_key.clone()).collect();
        let back: Vec<&KeptRow> = list.rows.iter().filter(|row| self.restore_row(row, &survey, &folder)).collect();
        let listed = |key: &String| before.contains(key) || back.iter().any(|row| &row.key == key);
        let extra: Vec<String> = self.left_layers.entries.iter().map(|e| e.layer_key.clone()).filter(|k| !listed(k)).collect();
        for key in &extra { self.remove_reference_vector_row(key); }
        for row in &back {
            self.rename_layer_to(&row.key, &row.title);
            let opacity = if row.opacity.is_finite() { row.opacity.clamp(0.0, 1.0) } else { 1.0 };
            if let Some(entry) = self.left_layers.entries.iter_mut().find(|e| e.layer_key == row.key) {
                entry.opacity = opacity;
                entry.visible = row.visible;
            }
            self.home_map.real_survey.layer_visible.insert(row.title.clone(), row.visible);
        }
        self.put_rows_in_order(&back.iter().map(|row| row.key.as_str()).collect::<Vec<_>>());
        for (key, dto) in list.layer_styles {
            if let Some(style) = dto.into_style() { self.home_map.real_survey.layer_styles.insert(key, style); }
        }
        for (key, dto) in list.label_views {
            if let Some(view) = dto.into_view() { self.home_map.real_survey.label_views.insert(key, view); }
        }
        for (key, vis) in list.layer_visible {
            if let Some(entry) = self.left_layers.entries.iter_mut().find(|e| e.layer_key == key) {
                entry.visible = vis;
                let title = entry.label_ko.clone();
                self.home_map.real_survey.layer_visible.insert(title, vis);
            }
        }
        for (key, vis) in list.label_visible {
            if let Some(title) = self.left_layers.entries.iter().find(|e| e.layer_key == key).map(|e| e.label_ko.clone()) {
                self.home_map.real_survey.label_visible.insert(title, vis);
            }
        }
    }

    fn restore_row(&mut self, row: &KeptRow, survey: &Path, folder: &Path) -> bool {
        if let Some(layer) = ref_tile_layer(&row.key) {
            return self.restore_tile_row(layer);
        }
        let file = row.file.as_ref().map(|f| folder.join(f)).filter(|f| f.is_file() || !files_of(f).is_empty());
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        if row.key.starts_with(PICTURE_PREFIX) {
            let Some((mut layer, _)) = file.and_then(|f| picture_layer_of(&f, row.key.clone(), work_epsg)) else { return false };
            if let Some(kw) = row.knock_out_white {
                layer.knock_out_white = kw;
            }
            self.put_picture_row(layer, &row.title);
            return true;
        }
        if row.key.starts_with(CONTOUR_PREFIX) {
            return self.restore_contour_row(row, file.or_else(|| io::contour_fallback_file(folder, &row.key)), work_epsg);
        }
        if row.key.starts_with(HERITAGE_PREFIX) {
            return self.restore_heritage_row(row, file, work_epsg);
        }
        if row.key.starts_with(USER_PREFIX) {
            return self.restore_user_row(row, file, work_epsg);
        }
        if row.key == TOPO_KEY {
            let Some(file) = file.or_else(|| held_topographic_merge(Some(survey))) else { return false };
            self.show_reference_vector_layer(TOPO_KEY, TOPO_TITLE, topo_spec(file, work_epsg));
            return true;
        }
        let Some(file) = file else { return false };
        match row.key.as_str() {
            DEM_KEY | RELIEF_KEY => {
                if !self.left_layers.entries.iter().any(|e| e.layer_key == row.key) {
                    self.show_dem_layers(&file);
                }
            }
            CADASTRAL_KEY => {
                let style = file.parent().and_then(Path::parent).and_then(|dir| kept_style(dir, &file));
                self.show_cadastral_layer(file, style);
            }
            DEM_LANDFORM_KEY => {
                self.show_reference_vector_layer(DEM_LANDFORM_KEY, DEM_LANDFORM_TITLE, dem_landform_spec(file, work_epsg));
            }
            key => {
                let Some(kind) = ref_map_kind_by_key(key) else { return false };
                let spec = self.load_spec(kind, file);
                self.show_reference_vector_layer(kind.key, kind.title, spec);
            }
        }
        true
    }

    fn restore_contour_row(&mut self, row: &KeptRow, file: Option<PathBuf>, work_epsg: u32) -> bool {
        let Some(file) = file.filter(|f| f.is_file()) else { return false };
        let (is_points, default_table) = match row.key.rsplit_once(':') {
            Some((_, "points")) => (true, "survey_points"),
            Some((_, "lines")) => (false, "contour_lines"),
            _ => return false,
        };
        let table = row.table.as_deref().filter(|t| !t.is_empty()).unwrap_or(default_table);
        let Ok(facts) = strata_engine::table_facts(&file, table) else { return false };
        if facts.epsg.is_none_or(|epsg| strata_engine::Transformer::new(epsg, work_epsg).is_err()) {
            return false;
        }
        let look = match (is_points, facts.kind) {
            (true, ShapeKind::Points) if facts.rows > 0 => Look::Points { fill: [0x5c, 0x6b, 0x73, 255], stroke: [0x5c, 0x6b, 0x73, 255], size_mm: 1.6 },
            (false, ShapeKind::Lines) => Look::Lines { stroke: [0x8a, 0x7a, 0x66, 255], width_mm: 0.35 },
            _ => return false,
        };
        self.show_reference_vector_layer(&row.key, &row.title, LoadSpec { file, table: table.to_owned(), work_epsg, look, label: None });
        if let Some(entry) = self.left_layers.entries.iter_mut().find(|e| e.layer_key == row.key) {
            entry.feature_count = usize::try_from(facts.rows).unwrap_or(usize::MAX);
        }
        true
    }

    fn restore_heritage_row(&mut self, row: &KeptRow, file: Option<PathBuf>, work_epsg: u32) -> bool {
        let Some(dataset) = dataset_of_key(&row.key) else { return false };
        let Some(file) = file.filter(|f| f.is_file()) else { return false };
        let table = row.table.as_deref().filter(|t| !t.is_empty()).unwrap_or(strata_refmap::heritage::TABLE);
        let Ok(facts) = strata_engine::table_facts(&file, table) else { return false };
        if facts.epsg.is_none_or(|epsg| strata_engine::Transformer::new(epsg, work_epsg).is_err()) {
            return false;
        }
        let [r, g, b] = dataset.colour;
        let stroke = [r, g, b, 255];
        let look = match facts.kind {
            ShapeKind::Points => Look::Points { fill: stroke, stroke, size_mm: 2.0 },
            ShapeKind::Polygons => Look::Polygons { stroke, width_mm: 0.35, fill: PolygonFill::None },
            ShapeKind::Lines => Look::Lines { stroke, width_mm: 0.35 },
        };
        let label = io::table_column_has_text(&file, table, &facts, strata_refmap::heritage::NAME_COLUMN).then_some(LabelLook {
            column: strata_refmap::heritage::NAME_COLUMN, size_pt: 7.0, ink: [31, 35, 40], halo_mm: 0.8,
            halo: [255, 255, 255, 230], bold: true, closest_scale: Some(10_000.0), inside_only: false,
        });
        self.show_reference_vector_layer(&row.key, &row.title, LoadSpec { file, table: table.to_owned(), work_epsg, look, label });
        true
    }

    fn restore_user_row(&mut self, row: &KeptRow, file: Option<PathBuf>, work_epsg: u32) -> bool {
        let Some(file) = file else { return false };
        let (spec, raw_local) = if file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gpkg")) {
            let (table, facts) = if let Some(t) = row.table.as_deref().filter(|t| !t.is_empty()) {
                let Ok(facts) = strata_engine::table_facts(&file, t) else { return false };
                (t.to_owned(), facts)
            } else {
                let Ok(layers) = strata_engine::list_gpkg_layers(&file) else { return false };
                let Some(info) = layers.into_iter().next() else { return false };
                let Ok(facts) = strata_engine::table_facts(&file, &info.name) else { return false };
                (info.name, facts)
            };
            if facts.epsg.is_none_or(|epsg| strata_engine::Transformer::new(epsg, work_epsg).is_err()) {
                return false;
            }
            let has_text = facts.kind == ShapeKind::Points && io::table_column_has_text(&file, &table, &facts, "text");
            (LoadSpec { file, table, work_epsg, look: user_look(facts.kind), label: has_text.then_some(crate::ref_vector::pdf::DXF_TEXT_LABEL) }, row.raw_local)
        } else {
            let Ok((spec, _, _, has_epsg)) = user_shapefile(&file, work_epsg) else { return false };
            (spec, row.raw_local || (!has_epsg && !strata_engine::shapefile_has_valid_srs(&file)))
        };
        self.show_user_vector_layer(&row.key, &row.title, spec);
        self.ref_vectors.set_raw_local(&row.key, raw_local);
        true
    }

    fn restore_tile_row(&mut self, layer: &'static RefTileLayer) -> bool {
        if layer.key == MAP_1919.key {
            let key = (self.history_gis_key_reader)();
            if !key.trim().is_empty() {
                key.trim().clone_into(&mut self.history_gis_key);
            }
        }
        ensure_row(&mut self.left_layers, layer);
        true
    }

    fn put_rows_in_order(&mut self, keys: &[&str]) {
        let entries = &mut self.left_layers.entries;
        let places: Vec<usize> = entries.iter().enumerate().filter(|(_, e)| keys.contains(&e.layer_key.as_str())).map(|(at, _)| at).collect();
        let rows: Vec<LayerTreeEntry> = keys.iter().filter_map(|key| entries.iter().find(|e| e.layer_key == *key).cloned()).collect();
        if rows.len() == places.len() {
            for (at, row) in places.into_iter().zip(rows) {
                entries[at] = row;
            }
        }
    }
}

#[cfg(test)]
#[path = "survey_map_list_tests.rs"]
mod tests;
