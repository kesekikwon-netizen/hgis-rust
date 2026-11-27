//! Nearby heritage Excel (`.xlsx`) collection and export from `StrataAppState`
//! (`target/cpp-ref/src/app/MainWindowExport.cpp:512-540`, `MainWindowRibbon.cpp:802-839`,
//! `NearbyHeritageCollect.cpp:144-258`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use strata_check_export::nearby_collect::{collect_nearby_items, NearbyHeritageItem};
use strata_check_export::nearby_xlsx::export_nearby_heritage_xlsx;
use strata_engine::Transformer;
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::CrsCode;

use crate::app_state::user_error::{native_separators, FieldError};
use crate::app_state::StrataAppState;

#[path = "app_state_buffer_excel_read.rs"]
mod read;

/// Collected nearby heritage items along with the active buffer radius (m).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NearbyExportCollected {
    pub(crate) items: Vec<NearbyHeritageItem>,
    pub(crate) max_radius_m: f64,
}

impl StrataAppState {
    /// Active buffer radius matching C++ `NearbyHeritageExport::activeMaxRadiusMeters`
    /// (`NearbyHeritageCollect.cpp:144-158`).
    pub(crate) fn active_nearby_max_radius_m(&self) -> f64 {
        let has_ring = |key: &str, require_visible: bool| -> bool {
            self.left_layers.entries.iter().any(|e| {
                e.layer_key == key
                    && (!require_visible || self.home_map.real_survey.is_layer_visible(&e.label_ko))
            })
        };
        if has_ring("user:buffer_ring_1000", true) {
            return 1000.0;
        }
        if has_ring("user:buffer_ring_500", true) {
            return 500.0;
        }
        if has_ring("user:buffer_ring_500", false) && !has_ring("user:buffer_ring_1000", false) {
            500.0
        } else {
            1000.0
        }
    }

    /// Collects nearby heritage items in the work CRS within `max_radius_m` (or active ring radius if `None`).
    pub(crate) fn collect_nearby_heritage(
        &self,
        max_radius_m: Option<f64>,
    ) -> Result<NearbyExportCollected, String> {
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let site_polygons = self.buffer_source_polygons(work_epsg)?;
        let layers = self.heritage_layers_for_export();
        if layers.is_empty() {
            return Err(
                "지도에 주변유적(유산) 레이어가 없습니다. 먼저 「유산」을 눌러 자료를 받아 오세요."
                    .to_owned(),
            );
        }
        let radius = max_radius_m
            .filter(|r| r.is_finite() && *r >= 1.0)
            .unwrap_or_else(|| self.active_nearby_max_radius_m());
        let mut candidates = Vec::new();
        for (dataset_key, dataset_name, layer_name, file, table) in layers {
            read::read_layer_candidates(
                dataset_key,
                dataset_name,
                &layer_name,
                &file,
                &table,
                work_epsg,
                &mut candidates,
            )?;
        }
        let items = collect_nearby_items(&site_polygons, &candidates, radius);
        Ok(NearbyExportCollected { items, max_radius_m: radius })
    }

    /// Exports collected nearby heritage items directly to `path`, showing `FieldError` on failure.
    #[cfg(test)]
    pub(crate) fn export_nearby_heritage_excel_to(&mut self, path: &Path) -> bool {
        let target = path.to_path_buf();
        self.export_nearby_heritage_excel_with(|_, _, _| Some(target))
    }

    /// Runs `rfd::FileDialog` save flow for 「버퍼 › 엑셀 내보내기」 (`MainWindowExport.cpp:512-540`).
    pub(crate) fn export_nearby_heritage_excel(&mut self) {
        self.export_nearby_heritage_excel_with(|title, dir, suggest| {
            let mut dialog = rfd::FileDialog::new()
                .set_title(title)
                .set_file_name(suggest)
                .add_filter("Excel 파일", &["xlsx"]);
            if dir.is_dir() {
                dialog = dialog.set_directory(dir);
            }
            dialog.save_file()
        });
    }

    /// Testable entry point accepting a custom path chooser (`None` = user cancelled dialog).
    pub(crate) fn export_nearby_heritage_excel_with<F>(&mut self, choose_path: F) -> bool
    where
        F: FnOnce(&str, &Path, &str) -> Option<PathBuf>,
    {
        let collected = match self.collect_nearby_heritage(None) {
            Ok(c) => c,
            Err(why) => {
                self.warn_field(FieldError::warn(
                    "주변유적 엑셀 내보내기",
                    "주변유적 목록을 만들지 못했습니다.",
                    &why,
                    "조사구역을 그리고 「유산」 자료를 받은 뒤 다시 눌러 주세요.",
                ));
                return false;
            }
        };
        #[allow(clippy::cast_possible_truncation)]
        let radius_m = collected.max_radius_m.round() as i32;
        let title = format!("주변유적 현황 엑셀 저장 ({radius_m}m 이내 {}곳)", collected.items.len());
        let suggest = format!("주변유적_현황_{radius_m}m.xlsx");
        let start_dir = self.preferred_survey_dir();
        let Some(path) = choose_path(&title, &start_dir, &suggest) else {
            return false;
        };
        if let Err(err) = export_nearby_heritage_xlsx(&path, &collected.items) {
            self.warn_field(FieldError::warn(
                "주변유적 엑셀 내보내기",
                "엑셀 파일을 저장하지 못했습니다.",
                &err.to_string(),
                "파일이 열려 있으면 닫거나 다른 경로를 선택해 다시 저장하세요.",
            ));
            return false;
        }
        let display_path = native_separators(&path.to_string_lossy());
        self.show_status_message(format!(
            "주변유적 {radius_m}m 이내 {}곳 엑셀 저장 완료 · {display_path}",
            collected.items.len()
        ));
        true
    }

    fn buffer_source_polygons(&self, work_epsg: u32) -> Result<Vec<Vec<Vec<[f64; 2]>>>, String> {
        let Some(src) = self.buffer_source() else {
            return Err("조사구역 면 레이어를 먼저 그리거나 선택하세요.".to_owned());
        };
        let source_epsg = u32::try_from(src.srs_id)
            .map_err(|_| "조사구역 레이어의 좌표계를 알 수 없습니다.".to_owned())?;
        let tr = if source_epsg == work_epsg {
            None
        } else {
            Some(Transformer::new(source_epsg, work_epsg).map_err(|e| e.0)?)
        };
        let mut polygons = Vec::new();
        for feat in &src.layer.features {
            let Ok(parts) = wkt_to_parts(&feat.wkt_geom) else { continue };
            let moved = match &tr {
                Some(tr) => match crate::checklist_state_geometry::moved(&parts, tr) {
                    Some(m) => m,
                    None => continue,
                },
                None => parts,
            };
            for part in moved {
                if let WkbGeometry::Polygon(rings) = part {
                    polygons.push(rings);
                }
            }
        }
        if polygons.is_empty() {
            return Err("조사구역 면 도형이 없습니다. 조사구역을 먼저 그리세요.".to_owned());
        }
        Ok(polygons)
    }

    fn heritage_layers_for_export(&self) -> Vec<(&'static str, &'static str, String, PathBuf, String)> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for entry in &self.left_layers.entries {
            if !seen.insert(entry.layer_key.clone()) {
                continue;
            }
            let Some(spec) = self.ref_vectors.spec_of(&entry.layer_key) else {
                continue;
            };
            let Some((ds_key, ds_name)) =
                read::detect_heritage_dataset(&entry.layer_key, &entry.label_ko)
            else {
                continue;
            };
            out.push((ds_key, ds_name, entry.label_ko.clone(), spec.file.clone(), spec.table.clone()));
        }
        out
    }
}

#[cfg(test)]
#[path = "app_state_buffer_excel_tests.rs"]
mod tests;
