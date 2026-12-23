//! Writes the package folder. `ExportService.cpp:73-241`. DXF is not a submit file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use eframe::egui;
use strata_check_export::submit_builder::{export_submission_package, SubmitPackageInputs};
use strata_check_export::{survey_user_sheet, SheetCheck};
use strata_engine::{SubmitEncoding, SubmitSource, SUBMIT_KEYS};
use strata_storage::survey_gpkg_read::SurveyFileTable;

use super::package_folder_name;
use crate::app_state::StrataAppState;
use crate::gui_tab_drawing::gui_tab_drawing_print::{build_vector_pdf, SheetPdfInputs};
use crate::gui_tab_drawing::sheet_scene::{encode_basemap_jpeg, RasterInput};
use crate::real_survey::{DistanceRing, SubmitWorkerMsg, SubmitWorkerPlan};

#[path = "submit_package_refs.rs"]
mod refs;
#[cfg(test)]
pub(super) use refs::{submit_reference_lines, submit_reference_lines_with};

const NO_SURVEY: &str = "먼저 조사 파일을 열어 주세요.";
const MADE_WITH_PDF: &str = "제출 꾸러미를 만들었습니다. 인트라넷에는 SHP를 하나씩 올리세요.";
const MADE_WITHOUT_PDF: &str =
    "제출 꾸러미를 만들었습니다. 도면 용지가 없어 조사도면.pdf는 빠졌습니다. 인트라넷에는 SHP를 하나씩 올리세요.";
pub(super) const SUBMIT_CANCELED_MSG: &str =
    "제출 꾸러미 만들기를 취소했습니다. 이전 결과는 그대로입니다.";

static NEXT_SUBMIT_COPY_SEQ: AtomicU64 = AtomicU64::new(1);

pub(super) enum SubmitBackdrop {
    PreEncoded(Vec<u8>, [u32; 2]),
    Raster(RasterInput, [f64; 4], f32),
}

pub(super) fn native(path: &Path) -> String {
    let s = path.to_string_lossy();
    if cfg!(windows) { s.replace('/', "\\") } else { s.into_owned() }
}

fn layer_titles_for(app: &StrataAppState) -> Vec<(&'static str, String)> {
    SUBMIT_KEYS
        .iter()
        .filter(|k| app.survey_tables.iter().any(|t| t.table == **k) && app.left_layers.entries.iter().any(|e| e.layer_key == **k))
        .map(|k| {
            let title = app.left_layers.entries.iter().find(|e| e.layer_key == *k).map_or_else(|| (*k).to_owned(), |e| e.label_ko.clone());
            (*k, title)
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

fn copy_unsaved_snapshot(
    survey: &Path,
    tables: &[SurveyFileTable],
    rings: &BTreeMap<u32, DistanceRing>,
) -> Result<HeldCopy, String> {
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let seq = NEXT_SUBMIT_COPY_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ka-hgis-submit-{}-{millis}-{seq}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("제출 임시 폴더를 만들 수 없습니다: {e}"))?;
    let copy = dir.join("survey.gpkg");
    if let Err(e) = strata_storage::survey_gpkg_save::copy_survey_snapshot(survey, &copy) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    match strata_storage::survey_gpkg_save::save_survey(&copy, tables, rings) {
        Ok(gpkg) => Ok(HeldCopy { dir, gpkg }),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(match e {
                strata_storage::survey_gpkg_save::SaveFailure::Message(m) => m,
                strata_storage::survey_gpkg_save::SaveFailure::Layer { table, detail } => format!("{table}: {detail}"),
            })
        }
    }
}

fn render_submit_pdf(
    inputs: &mut SheetPdfInputs,
    backdrop: Option<SubmitBackdrop>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize, &str) -> bool,
) -> Result<Vec<u8>, String> {
    if !progress(0, SUBMIT_KEYS.len() + 5, "조사도면.pdf") || cancel.load(Ordering::Acquire) {
        return Err(SUBMIT_CANCELED_MSG.to_owned());
    }
    inputs.resolve_pending_badges();
    let jpeg = match backdrop {
        Some(SubmitBackdrop::PreEncoded(bytes, px)) => Some((bytes, px)),
        Some(SubmitBackdrop::Raster(raster, frame, dpi)) => encode_basemap_jpeg(&raster, frame, dpi),
        None => None,
    };
    if cancel.load(Ordering::Acquire) { return Err(SUBMIT_CANCELED_MSG.to_owned()); }
    let (jpeg_bytes, jpeg_px) = jpeg.as_ref().map_or((None, [0, 0]), |(b, px)| (Some(b.as_slice()), *px));
    build_vector_pdf(inputs, jpeg_bytes, jpeg_px).map_err(|reason| {
        if reason.is_empty() { "조사도면.pdf 내보내기 실패".to_owned() } else { format!("조사도면.pdf 내보내기 실패: {reason}") }
    })
}

pub(super) fn run_submit_worker_plan(
    plan: SubmitWorkerPlan,
    mut pdf_inputs: Option<SheetPdfInputs>,
    backdrop: Option<SubmitBackdrop>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize, &str) -> bool,
) -> Result<PathBuf, String> {
    let check_cancel = || (!cancel.load(Ordering::Acquire)).then_some(()).ok_or_else(|| SUBMIT_CANCELED_MSG.to_owned());
    check_cancel()?;
    let disk_user_sheet = match survey_user_sheet(&plan.survey) {
        Ok(SheetCheck::UserSheetWithMap) => true,
        Ok(_) => false,
        Err(reason) => return Err(format!("도면 용지를 확인하지 못해 제출 꾸러미를 만들지 않았습니다. {reason}")),
    };
    // Never substitute an unedited default `self.drawing` for a saved QGS/QGZ `user_sheet`
    // that Rust cannot load yet (`PORT_PARITY_CHECKLIST.md:225-229`, `SHEET0.md:692-693`).
    let composed = disk_user_sheet || plan.working_sheet;
    check_cancel()?;
    let held = match &plan.unsaved_snapshot {
        Some((tables, rings)) => Some(copy_unsaved_snapshot(&plan.survey, tables, rings)?),
        None => None,
    };
    let gpkg = held.as_ref().map_or_else(|| plan.survey.clone(), |h| h.gpkg.clone());
    check_cancel()?;
    let sheet_pdf = pdf_inputs.as_mut().map(|i| render_submit_pdf(i, backdrop, cancel, progress)).transpose()?;
    let sources: Vec<(&'static str, Vec<SubmitSource>)> = plan
        .layer_titles
        .into_iter()
        .map(|(key, title)| (key, vec![SubmitSource { gpkg: gpkg.clone(), table: key.to_owned(), title }]))
        .collect();
    let inputs = SubmitPackageInputs {
        sources: &sources, encoding: plan.encoding, survey_name: &plan.survey_name, survey_path: Some(&plan.survey),
        unsaved_edits_included: plan.unsaved, checklist_summary: &plan.summary, checklist_errors_remain: plan.errors_remain,
        reference_lines: &plan.reference_lines, app_line: &plan.app_line, block_on_checklist_errors: false,
        composed_user_sheet: composed, sheet_pdf: sheet_pdf.as_deref(),
    };
    let built = export_submission_package(&plan.out, &inputs, progress);
    drop(held);
    built
}

pub(super) fn spawn_submit_worker(
    plan: SubmitWorkerPlan,
    pdf_inputs: Option<SheetPdfInputs>,
    backdrop: Option<SubmitBackdrop>,
    cancel: Arc<AtomicBool>,
    wake: Option<egui::Context>,
) -> Receiver<SubmitWorkerMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = run_submit_worker_plan(plan, pdf_inputs, backdrop, &cancel, &mut |done, total, label| {
            let _ = tx.send(SubmitWorkerMsg::Progress { done, total, label: label.to_owned() });
            if let Some(ctx) = &wake { ctx.request_repaint(); }
            !cancel.load(Ordering::Acquire)
        });
        let _ = tx.send(SubmitWorkerMsg::Done(res));
        if let Some(ctx) = wake { ctx.request_repaint(); }
    });
    rx
}

impl StrataAppState {
    pub(super) fn build_submit_plan(
        &mut self,
        parent: &Path,
        encoding: SubmitEncoding,
        summary: &str,
        errors_remain: bool,
        save_first: bool,
    ) -> Result<SubmitWorkerPlan, String> {
        let Some(survey) = self.survey_path.clone() else { return Err(NO_SURVEY.to_owned()) };
        let unsaved = self.is_dirty && !save_first;
        let working_sheet = self.has_composed_working_sheet();
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        let survey_name = survey.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = package_folder_name(&survey_name, &stamp, |name| parent.join(name).exists());
        // `SubmitReadme.cpp:66-90`: only list reference data drawn onto an emitted sheet PDF.
        let reference_lines = if working_sheet { refs::submit_reference_lines(self) } else { Vec::new() };
        let unsaved_snapshot = unsaved.then(|| (self.survey_tables.clone(), self.home_map.real_survey.distance_rings.clone()));
        Ok(SubmitWorkerPlan {
            survey, out: parent.join(folder), encoding, summary: summary.to_owned(), errors_remain, unsaved,
            survey_name, app_line: refs::submit_app_line(), reference_lines, layer_titles: layer_titles_for(self),
            unsaved_snapshot, working_sheet,
        })
    }

    pub(super) fn write_submit_package(
        &mut self,
        parent: &Path,
        encoding: SubmitEncoding,
        summary: &str,
        errors_remain: bool,
        save_first: bool,
    ) -> Result<PathBuf, String> {
        let plan = match self.build_submit_plan(parent, encoding, summary, errors_remain, save_first) {
            Ok(p) => p,
            Err(err) => return self.fail_submit_package(err),
        };
        let (pdf_inputs, backdrop) = if plan.working_sheet {
            let backdrop = self.sheet_pdf_map_jpeg().map(|(b, px)| SubmitBackdrop::PreEncoded(b, px));
            (Some(self.sheet_pdf_inputs()), backdrop)
        } else {
            (None, None)
        };
        let cancel = AtomicBool::new(false);
        let built = run_submit_worker_plan(plan, pdf_inputs, backdrop, &cancel, &mut |_, _, _| true);
        self.finish_submit_package_result(built)
    }

    pub(super) fn finish_submit_package_result(&mut self, built: Result<PathBuf, String>) -> Result<PathBuf, String> {
        match built {
            Ok(path) => {
                let msg = if path.join("조사도면.pdf").is_file() { MADE_WITH_PDF } else { MADE_WITHOUT_PDF };
                let full = format!("{msg}\n제출 꾸러미: {}", native(&path));
                self.modals.submit_result_banner = Some(Ok(full.clone()));
                self.show_status_message(full);
                Ok(path)
            }
            Err(err) if err == SUBMIT_CANCELED_MSG => {
                self.modals.submit_result_banner = None;
                self.show_status_message(err.clone());
                Err(err)
            }
            Err(err) => self.fail_submit_package(err),
        }
    }

    /// Surfaces submit package failure on both the status bar and `KaUserError` (`KaSubmitFlow.cpp:175-178`).
    pub(super) fn fail_submit_package(&mut self, err: String) -> Result<PathBuf, String> {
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
    /// render via `vector_sheet_pdf` (`LayoutService.cpp:1168-1232`, `SHEET0.md:692-693`).
    pub(crate) fn has_composed_working_sheet(&self) -> bool {
        let s = &self.drawing.sheet;
        let center = self.drawing.sheet_center.or_else(|| self.reference_circle_centre()).unwrap_or(self.home_map.viewport.center_xy);
        if !self.drawing.user_composed
            || s.scale_denominator == 0
            || !s.width_mm.is_finite() || s.width_mm <= 0.0
            || !s.height_mm.is_finite() || s.height_mm <= 0.0
            || !s.map_frame.is_valid()
            || !center[0].is_finite() || !center[1].is_finite()
        {
            return false;
        }
        let rs = &self.home_map.real_survey;
        let has_table = self.survey_tables.iter().any(|t| {
            !t.layer.features.is_empty()
                && self.left_layers.entries.iter().any(|e| {
                    e.layer_key == t.table && e.group == strata_types::schema::LegendGroup::SurveyData && rs.is_layer_visible(&e.label_ko)
                })
        });
        let has_ref = self.left_layers.entries.iter().any(|e| {
            e.group == strata_types::schema::LegendGroup::SurveyData && self.ref_vectors.has(&e.layer_key) && rs.is_layer_visible(&e.label_ko)
        });
        let has_legacy = (!rs.survey_rings.is_empty() && rs.is_layer_visible("조사구역"))
            || (!rs.trenches.is_empty() && rs.is_layer_visible("시굴격자"));
        has_table || has_ref || has_legacy || !self.home_map.scene.polygons.is_empty()
    }

    /// 「저장하지 않고 만들기」 reads the edit buffer (`KaSubmitFlow.cpp:111-128`) from a copy.
    pub(super) fn copy_for_unsaved_export(&self, survey: &Path) -> Result<HeldCopy, String> {
        copy_unsaved_snapshot(survey, &self.survey_tables, &self.home_map.real_survey.distance_rings)
    }
}
