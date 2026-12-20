//! Single-layer EPSG:5179 SHP export behind 「레이어 5179 변환…」 in 「검수·제출」.
//! C++: `KaSubmitDialog::setConvertLayerName` (`KaSubmitDialog.cpp:139-145`),
//! `MainWindow::convertSelectedTo5179` (`MainWindowExport.cpp:100-129`),
//! `LayerOps::convertToShp5179` (`LayerOps.cpp:2440-2451`).

use std::path::{Path, PathBuf};

use strata_engine::{export_layer_to_epsg5179_shp, SubmitEncoding, SubmitSource};

use super::folder_name_part;
use super::write::{native, HeldCopy};
use crate::app_state::StrataAppState;
use crate::left_layer_panel::LayerTreeEntry;
use crate::ref_vector::data::Look;

/// `KaSubmitDialog.cpp:142`.
pub(crate) const CONVERT_TIP_EMPTY: &str =
    "지도 목록에서 레이어 하나를 고르면 그 레이어만 EPSG:5179 SHP 파일로 바꿉니다.";

/// `MainWindowExport.cpp:106-107`.
const NO_SELECTED_LAYER: &str =
    "지도 목록에서 변환할 레이어를 선택한 뒤 다시 누르세요. SHP·조사도면.pdf·MANIFEST를 함께 내려면 「검수·제출」의 제출 꾸러미를 쓰세요.";

/// `MainWindowExport.cpp:123`.
const CONVERT_DONE_NOTE: &str =
    "이 레이어만 파일로 저장했습니다. 지도에는 올리지 않았고, 검수·PDF·MANIFEST는 없습니다.";

/// Exact C++ tooltip for 「레이어 5179 변환…」 (`KaSubmitDialog.cpp:141-144`).
#[must_use]
pub(crate) fn convert_layer_tooltip(layer_name: Option<&str>) -> String {
    match layer_name {
        Some(name) if !name.is_empty() => format!(
            "「{name}」만 EPSG:5179 SHP 파일로 저장합니다. 검수·PDF·MANIFEST는 없습니다."
        ),
        _ => CONVERT_TIP_EMPTY.to_owned(),
    }
}

enum ConvertSource {
    SurveyTable { table: String, title: String },
    RefVector { file: PathBuf, table: String, title: String },
}

impl StrataAppState {
    fn selected_entry(&self) -> Option<&LayerTreeEntry> {
        let sel = self.right_inspector.selected_layer_key.as_deref()?;
        self.left_layers
            .entries
            .iter()
            .find(|e| e.label_ko == sel || e.layer_key == sel)
    }

    fn resolve_convert_source(&self) -> Option<ConvertSource> {
        let entry = self.selected_entry()?;
        if self.survey_tables.iter().any(|t| t.table == entry.layer_key) {
            return Some(ConvertSource::SurveyTable {
                table: entry.layer_key.clone(),
                title: entry.label_ko.clone(),
            });
        }
        let spec = self.ref_vectors.spec_of(&entry.layer_key)?;
        if self.ref_vectors.is_raw_local(&entry.layer_key) {
            return None;
        }
        if matches!(spec.look, Look::Points { .. } | Look::Lines { .. } | Look::Polygons { .. }) && spec.file.is_file() {
            return Some(ConvertSource::RefVector {
                file: spec.file.clone(),
                table: spec.table.clone(),
                title: entry.label_ko.clone(),
            });
        }
        None
    }

    /// Name of the currently selected convertible vector layer (`KaSubmitFlow.cpp:66-67`).
    #[must_use]
    pub(crate) fn convert_layer_name(&self) -> Option<String> {
        match self.resolve_convert_source()? {
            ConvertSource::SurveyTable { title, .. }
            | ConvertSource::RefVector { title, .. } => Some(title),
        }
    }

    /// `MainWindow::convertSelectedTo5179` (`MainWindowExport.cpp:100-129`).
    /// Never modifies the original survey or adds the written SHP to the map.
    pub(crate) fn convert_selected_to_5179(&mut self) -> Result<PathBuf, String> {
        let Some(name) = self.convert_layer_name() else {
            self.show_status_message(NO_SELECTED_LAYER);
            return Err(NO_SELECTED_LAYER.to_owned());
        };
        let Some(target) = self.pick_convert_5179_target(&name) else {
            return Err(String::new());
        };
        self.convert_selected_layer_to_5179(&target)
    }

    /// Converts the selected vector layer to `target` (EPSG:5179 SHP via PROJ).
    /// Every failure (including unsaved snapshot errors) surfaces a visible status message.
    pub(crate) fn convert_selected_layer_to_5179(
        &mut self,
        target: &Path,
    ) -> Result<PathBuf, String> {
        match self.run_convert_selected_layer_to_5179(target) {
            Ok(written) => {
                self.show_status_message(format!(
                    "5179 파일만 저장: {}\n{CONVERT_DONE_NOTE}",
                    native(&written)
                ));
                Ok(written)
            }
            Err(err) => {
                let msg = if err == NO_SELECTED_LAYER {
                    err.clone()
                } else {
                    format!("저장하지 못했습니다. {err}")
                };
                self.show_status_message(msg.clone());
                // Match existing app KaUserError dialog (`dlg_user_error.rs`, `MainWindowExport.cpp:119`).
                self.warn_field(crate::app_state::user_error::FieldError::warn(
                    "레이어 5179 변환",
                    "저장하지 못했습니다.",
                    &err,
                    "선택한 레이어의 도형·좌표계와 저장 위치를 확인한 뒤 다시 시도하세요.",
                ));
                Err(msg)
            }
        }
    }

    fn run_convert_selected_layer_to_5179(&self, target: &Path) -> Result<PathBuf, String> {
        if let Some(entry) = self.selected_entry() {
            if self.ref_vectors.is_raw_local(&entry.layer_key) {
                return Err("좌표계가 없는 레이어는 EPSG:5179로 내보낼 수 없습니다.".to_owned());
            }
        }
        let Some(resolved) = self.resolve_convert_source() else {
            return Err(NO_SELECTED_LAYER.to_owned());
        };
        if let Some(conflict) = self.target_conflicts_with_loaded_for_export(target) {
            return Err(conflict.to_owned());
        }
        let (held, source, source_encoding): (Option<HeldCopy>, SubmitSource, Option<String>) = match resolved {
            ConvertSource::SurveyTable { table, title } => {
                let held = match (&self.survey_path, self.is_dirty) {
                    (Some(survey), false) if survey.is_file() => None,
                    (Some(survey), _) if survey.is_file() => {
                        Some(self.copy_for_unsaved_export(survey)?)
                    }
                    _ => Some(self.snapshot_in_memory_survey()?),
                };
                let gpkg = held
                    .as_ref()
                    .map(|h| h.gpkg.clone())
                    .or_else(|| self.survey_path.clone())
                    .ok_or_else(|| "먼저 조사 파일을 열어 주세요.".to_owned())?;
                (held, SubmitSource { gpkg, table, title }, None)
            }
            ConvertSource::RefVector { file, table, title } => {
                let enc = Self::normalized_shp_encoding_for(&file);
                (None, SubmitSource { gpkg: file, table, title }, enc)
            }
        };
        let result = export_layer_to_epsg5179_shp(
            &source,
            target,
            SubmitEncoding::Utf8,
            source_encoding.as_deref(),
        )
        .map(|(written, _)| written);
        drop(held);
        result.map_err(|err| err.0)
    }

    fn snapshot_in_memory_survey(&self) -> Result<HeldCopy, String> {
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "ka-hgis-5179-src-{}-{millis}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("임시 폴더를 만들 수 없습니다: {e}"))?;
        let copy = dir.join("survey.gpkg");
        if let Err(e) =
            strata_storage::gpkg::GpkgRepository::create_new_survey(&copy, self.work_crs)
        {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e.to_string());
        }
        let gpkg = match strata_storage::survey_gpkg_save::save_survey(
            &copy,
            &self.survey_tables,
            &self.home_map.real_survey.distance_rings,
        ) {
            Ok(path) => path,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(match e {
                    strata_storage::survey_gpkg_save::SaveFailure::Message(m) => m,
                    strata_storage::survey_gpkg_save::SaveFailure::Layer { table, detail } => {
                        format!("{table}: {detail}")
                    }
                });
            }
        };
        Ok(HeldCopy { dir, gpkg })
    }

    fn pick_convert_5179_target(&self, layer_name: &str) -> Option<PathBuf> {
        if let Some(path) = &self.convert_5179_target_override {
            return Some(path.clone());
        }
        if cfg!(test) {
            return None;
        }
        let part = folder_name_part(layer_name);
        let file = if part.is_empty() {
            "layer_5179.shp".to_owned()
        } else {
            format!("{part}_5179.shp")
        };
        rfd::FileDialog::new()
            .set_title("EPSG:5179 SHP 저장 경로")
            .set_directory(self.preferred_survey_dir())
            .set_file_name(&file)
            .add_filter("SHP", &["shp"])
            .save_file()
    }
}
