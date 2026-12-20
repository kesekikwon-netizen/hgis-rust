//! Writes the package folder. `ExportService.cpp:73-241`. DXF is not a submit file.

use std::path::{Path, PathBuf};

use strata_check_export::submit_builder::{export_submission_package, SubmitPackageInputs};
use strata_check_export::{survey_user_sheet, SheetCheck};
use strata_engine::{SubmitEncoding, SubmitSource, SUBMIT_KEYS};

use super::package_folder_name;
use crate::app_state::StrataAppState;

#[path = "submit_package_refs.rs"]
mod refs;
#[cfg(test)]
pub(super) use refs::{submit_reference_lines, submit_reference_lines_with};

const NO_SURVEY: &str = "먼저 조사 파일을 열어 주세요.";
const MADE_WITH_PDF: &str = "제출 꾸러미를 만들었습니다. 인트라넷에는 SHP를 하나씩 올리세요.";
const MADE_WITHOUT_PDF: &str =
    "제출 꾸러미를 만들었습니다. 도면 용지가 없어 조사도면.pdf는 빠졌습니다. 인트라넷에는 SHP를 하나씩 올리세요.";

pub(super) fn native(path: &Path) -> String {
    let s = path.to_string_lossy();
    if cfg!(windows) {
        s.replace('/', "\\")
    } else {
        s.into_owned()
    }
}

fn titles_for(app: &StrataAppState, gpkg: &Path) -> Vec<(&'static str, Vec<SubmitSource>)> {
    SUBMIT_KEYS
        .iter()
        .filter(|key| {
            app.survey_tables.iter().any(|t| t.table == **key)
                && app.left_layers.entries.iter().any(|e| e.layer_key == **key)
        })
        .map(|key| {
            let title = app
                .left_layers
                .entries
                .iter()
                .find(|e| e.layer_key == *key)
                .map(|e| e.label_ko.clone())
                .unwrap_or_else(|| (*key).to_owned());
            (
                *key,
                vec![SubmitSource {
                    gpkg: gpkg.to_path_buf(),
                    table: (*key).to_owned(),
                    title,
                }],
            )
        })
        .collect()
}

pub(super) struct HeldCopy {
    pub(super) dir: PathBuf,
    pub(super) gpkg: PathBuf,
}

impl Drop for HeldCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl StrataAppState {
    pub(super) fn write_submit_package(
        &mut self,
        parent: &Path,
        encoding: SubmitEncoding,
        summary: &str,
        errors_remain: bool,
        save_first: bool,
    ) -> Result<PathBuf, String> {
        let Some(survey) = self.survey_path.clone() else {
            return self.fail_submit_package(NO_SURVEY.to_owned());
        };
        let unsaved = self.is_dirty && !save_first;
        let held = if unsaved {
            match self.copy_for_unsaved_export(&survey) {
                Ok(copy) => Some(copy),
                Err(err) => return self.fail_submit_package(err),
            }
        } else {
            None
        };
        let gpkg = held
            .as_ref()
            .map(|h| h.gpkg.clone())
            .unwrap_or_else(|| survey.clone());
        let disk_user_sheet = match survey_user_sheet(&survey) {
            Ok(SheetCheck::UserSheetWithMap) => true,
            Ok(_) => false,
            Err(reason) => {
                return self.fail_submit_package(format!(
                    "도면 용지를 확인하지 못해 제출 꾸러미를 만들지 않았습니다. {reason}"
                ));
            }
        };
        let working_sheet = self.has_composed_working_sheet();
        // Never substitute an unedited default `self.drawing` for a saved QGS/QGZ `user_sheet`
        // that Rust cannot load yet (`PORT_PARITY_CHECKLIST.md:225-229`, `SHEET0.md:692-693`).
        let composed = disk_user_sheet || working_sheet;
        let sheet_pdf = if working_sheet {
            // WU-12a vector sheet PDF rendered from the exact active working sheet with offscreen
            // basemap/reference backdrop JPEG (`KaDrawingStudio.cpp:3758-3855`, `PdfExportSettings.cpp:25`).
            let backdrop = self.sheet_pdf_map_jpeg();
            let (jpeg_bytes, jpeg_px) = match backdrop.as_ref() {
                Some((bytes, px)) => (Some(bytes.as_slice()), *px),
                None => (None, [0, 0]),
            };
            match self.vector_sheet_pdf(jpeg_bytes, jpeg_px) {
                Ok(bytes) => Some(bytes),
                Err(reason) => {
                    let err = if reason.is_empty() {
                        "조사도면.pdf 내보내기 실패".to_owned()
                    } else {
                        format!("조사도면.pdf 내보내기 실패: {reason}")
                    };
                    return self.fail_submit_package(err);
                }
            }
        } else {
            None
        };
        let sources = titles_for(self, &gpkg);
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        let survey_name = survey
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = package_folder_name(&survey_name, &stamp, |name| parent.join(name).exists());
        let out = parent.join(folder);
        let app_line = refs::submit_app_line();
        // `SubmitReadme.cpp:66-90`: only list reference data drawn onto an emitted sheet PDF.
        let reference_lines = if working_sheet {
            refs::submit_reference_lines(self)
        } else {
            Vec::new()
        };
        let inputs = SubmitPackageInputs {
            sources: &sources,
            encoding,
            survey_name: &survey_name,
            survey_path: Some(&survey),
            unsaved_edits_included: unsaved,
            checklist_summary: summary,
            checklist_errors_remain: errors_remain,
            reference_lines: &reference_lines,
            app_line: &app_line,
            block_on_checklist_errors: false,
            composed_user_sheet: composed,
            sheet_pdf: sheet_pdf.as_deref(),
        };
        let built = export_submission_package(&out, &inputs, &mut |_, _, _| true);
        drop(held);
        match built {
            Ok(path) => {
                let msg = if path.join("조사도면.pdf").is_file() {
                    MADE_WITH_PDF
                } else {
                    MADE_WITHOUT_PDF
                };
                let full = format!("{msg}\n제출 꾸러미: {}", native(&path));
                self.modals.submit_result_banner = Some(Ok(full.clone()));
                self.show_status_message(full);
                Ok(path)
            }
            Err(err) => self.fail_submit_package(err),
        }
    }

    /// Surfaces submit package failure on both the status bar and the existing `KaUserError` window
    /// (`KaSubmitFlow.cpp:175-178`).
    fn fail_submit_package(&mut self, err: String) -> Result<PathBuf, String> {
        self.modals.submit_result_banner = Some(Err(err.clone()));
        self.show_status_message(err.clone());
        self.warn_field(crate::app_state::user_error::FieldError::warn(
            "검수·제출",
            "제출 꾸러미를 만들지 못했습니다.",
            &err,
            "저장 위치와 조사 도형을 확인한 뒤 다시 만드세요. 이전에 만든 꾸러미는 그대로입니다.",
        ));
        Err(err)
    }

    /// True when the active working drawing sheet (`self.drawing`) is user-composed and valid to
    /// render via `vector_sheet_pdf` (`LayoutService::isComposedStudioSheet`,
    /// `LayoutService.cpp:1168-1232`, `docs/research/sheet/SHEET0.md:692-693`).
    /// Does not require the Drawing tab to remain open; stored sheets are never exported directly.
    pub(crate) fn has_composed_working_sheet(&self) -> bool {
        if !self.drawing.user_composed {
            return false;
        }
        let s = &self.drawing.sheet;
        let valid_frame = s.scale_denominator > 0
            && s.width_mm.is_finite()
            && s.width_mm > 0.0
            && s.height_mm.is_finite()
            && s.height_mm > 0.0
            && s.map_frame.is_valid();
        if !valid_frame {
            return false;
        }
        let center = self
            .drawing
            .sheet_center
            .or_else(|| self.reference_circle_centre())
            .unwrap_or(self.home_map.viewport.center_xy);
        if !center[0].is_finite() || !center[1].is_finite() {
            return false;
        }
        // LayoutService.cpp:1206-1231 — at least one visible survey (non-reference, non-cadastral,
        // non-basemap) layer with features.
        let rs = &self.home_map.real_survey;
        let has_survey_table = self.survey_tables.iter().any(|t| {
            !t.layer.features.is_empty()
                && self.left_layers.entries.iter().any(|e| {
                    e.layer_key == t.table
                        && e.group == strata_types::schema::LegendGroup::SurveyData
                        && rs.is_layer_visible(&e.label_ko)
                })
        });
        let has_survey_ref_vector = self.left_layers.entries.iter().any(|e| {
            e.group == strata_types::schema::LegendGroup::SurveyData
                && self.ref_vectors.has(&e.layer_key)
                && rs.is_layer_visible(&e.label_ko)
        });
        let has_legacy_survey = (!rs.survey_rings.is_empty() && rs.is_layer_visible("조사구역"))
            || (!rs.trenches.is_empty() && rs.is_layer_visible("시굴격자"));
        has_survey_table
            || has_survey_ref_vector
            || has_legacy_survey
            || !self.home_map.scene.polygons.is_empty()
    }

    /// 「저장하지 않고 만들기」 reads the edit buffer (`KaSubmitFlow.cpp:111-128`) from a copy.
    /// The open survey file is not written.
    pub(super) fn copy_for_unsaved_export(&self, survey: &Path) -> Result<HeldCopy, String> {
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("ka-hgis-submit-{}-{millis}", std::process::id()));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("제출 임시 폴더를 만들 수 없습니다: {e}"))?;
        let copy = dir.join("survey.gpkg");
        if let Err(e) = strata_storage::survey_gpkg_save::copy_survey_snapshot(survey, &copy) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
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
}
