//! Submit package from the open survey. `KaSubmitFlow.cpp:81-171` asks, then
//! `ExportService::exportSubmissionPackage` (`ExportService.cpp:73-241`) writes the folder.
//! DXF is not a submit file (`CLAUDE.md` product rule; only `SUBMIT_KEYS` are written).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, Stroke, Vec2};
use strata_engine::SubmitEncoding;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;
use crate::gui_tab_drawing::gui_tab_drawing_print::{print_dpi, DESIGN_PX_PER_MM};
use crate::gui_tab_drawing::sheet_scene::SheetScene;
use crate::gui_theme_fonts::ui_colors;
use crate::real_survey::{SubmitExportJob, SubmitExportStage, SubmitWorkerMsg};

/// The question in front of the folder (`KaSubmitFlow.cpp:84-122`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SubmitPhase {
    Errors { errors: usize, summary: String },
    Unsaved { summary: String, errors_remain: bool },
    Encoding { summary: String, errors_remain: bool, save_first: bool },
}

const SAVE_FAILED: &str =
    "저장하지 못해 제출 꾸러미를 만들지 않았습니다. 저장 문제를 해결한 뒤 다시 만드세요.";

/// `SubmitReadme.cpp:106-110`.
pub(crate) fn folder_name_part(text: &str) -> String {
    let mut safe: String = text
        .trim()
        .chars()
        .map(|c| if c < ' ' || "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    while safe.ends_with('.') || safe.ends_with(' ') {
        safe.pop();
    }
    safe.chars().take(40).collect()
}

/// `KaSubmitFlow.cpp:124-130` — `제출_<name>_<stamp>`, then `_2` … `_99` when that folder exists.
pub(crate) fn package_folder_name(survey_name: &str, stamp: &str, exists: impl Fn(&str) -> bool) -> String {
    let part = folder_name_part(survey_name);
    let base = if part.is_empty() { format!("제출_{stamp}") } else { format!("제출_{part}_{stamp}") };
    let (mut name, mut n) = (base.clone(), 2);
    while exists(&name) && n < 100 {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

impl StrataAppState {
    /// `KaSubmitFlow.cpp:81` — open the review and ask before any folder dialog.
    pub(crate) fn begin_submit_package(&mut self) {
        if self.submit_phase.is_some() || self.drawing.pdf.1.submit_export.is_some() {
            return;
        }
        self.modals.submit_result_banner = None;
        self.modals.active = Some(ActiveModalDialog::ExportSubmitPackage);
        let snap = crate::modal_export::cached_checklist_snapshot(self);
        let (errors, summary) = (snap.err_cnt, snap.summary_txt.clone());
        self.submit_phase = Some(if errors > 0 {
            SubmitPhase::Errors { errors, summary }
        } else if self.is_dirty {
            SubmitPhase::Unsaved { summary, errors_remain: false }
        } else {
            SubmitPhase::Encoding { summary, errors_remain: false, save_first: false }
        });
    }

    pub(crate) fn cancel_submit_package(&mut self) {
        self.submit_phase = None;
        self.cancel_submit_export();
    }

    pub(crate) fn cancel_submit_export(&mut self) {
        if let Some(job) = self.drawing.pdf.1.submit_export.take() {
            job.cancel.store(true, Ordering::Release);
        }
    }

    /// 「그래도 만들기」 (`KaSubmitFlow.cpp:90-94`).
    pub(crate) fn accept_submit_errors(&mut self) {
        let Some(SubmitPhase::Errors { summary, .. }) = self.submit_phase.clone() else { return };
        self.submit_phase = Some(if self.is_dirty {
            SubmitPhase::Unsaved { summary, errors_remain: true }
        } else {
            SubmitPhase::Encoding { summary, errors_remain: true, save_first: false }
        });
    }

    /// `KaSubmitFlow.cpp:107-120`. `save_first` is 「저장하고 만들기」.
    pub(crate) fn answer_submit_unsaved(&mut self, save_first: bool) {
        let Some(SubmitPhase::Unsaved { summary, errors_remain }) = self.submit_phase.clone() else { return };
        if save_first && (!self.save_survey_project() || self.is_dirty) {
            self.submit_phase = None;
            self.modals.submit_result_banner = Some(Err(SAVE_FAILED.to_owned()));
            self.show_status_message(SAVE_FAILED);
            return;
        }
        self.submit_phase = Some(SubmitPhase::Encoding { summary, errors_remain, save_first });
    }

    /// `KaSubmitFlow.cpp:121-171`. An empty folder choice cancels, as `getExistingDirectory` does.
    pub(crate) fn choose_submit_encoding(&mut self, encoding: SubmitEncoding) -> Result<PathBuf, String> {
        let Some(SubmitPhase::Encoding { summary, errors_remain, save_first }) = self.submit_phase.clone() else {
            return Err(String::new());
        };
        self.submit_phase = None;
        let Some(parent) = self.pick_submit_parent() else { return Err(String::new()) };
        if self.submit_parent_override.is_some() {
            self.write_submit_package(&parent, encoding, &summary, errors_remain, save_first)
        } else {
            self.start_submit_package_async(&parent, encoding, &summary, errors_remain, save_first)
        }
    }

    fn start_submit_package_async(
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
        let out = plan.out.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let started_with_modal = self.modals.active == Some(ActiveModalDialog::ExportSubmitPackage);
        let wait_for_tiles = self.has_visible_sheet_tile_layers() && strata_net::network::is_allowed();
        let needs_backdrop = plan.working_sheet
            && (wait_for_tiles || self.has_visible_sheet_ref_vectors() || self.has_visible_sheet_pictures());
        let (stage, label) = if needs_backdrop {
            let paper_mm = [self.drawing.sheet.width_mm, self.drawing.sheet.height_mm];
            let px_per_mm = self.drawing.screen_px_per_mm.unwrap_or(DESIGN_PX_PER_MM);
            let scene = SheetScene::new_backdrop(paper_mm, px_per_mm, print_dpi(paper_mm));
            (
                SubmitExportStage::PaintingBackdrop {
                    scene: Box::new(scene),
                    wait_for_tiles,
                    deadline: Instant::now() + Duration::from_secs(2),
                    plan: Box::new(plan),
                },
                "도면 배경을 정리하는 중…".to_owned(),
            )
        } else {
            let pdf_inputs = plan.working_sheet.then(|| self.sheet_pdf_inputs());
            let rx = write::spawn_submit_worker(plan, pdf_inputs, None, Arc::clone(&cancel), self.drawing.pdf.1.ui_ctx.clone());
            (SubmitExportStage::Exporting { rx }, "제출 꾸러미 준비 중…".to_owned())
        };
        self.drawing.pdf.1.submit_export = Some(Box::new(SubmitExportJob {
            stage, cancel, done: 0, total: strata_engine::SUBMIT_KEYS.len() + 5, label, started_with_modal,
        }));
        self.modals.submit_result_banner = Some(Ok("제출 꾸러미를 만드는 중…".to_owned()));
        self.show_status_message("제출 꾸러미를 만드는 중…");
        if let Some(ctx) = &self.drawing.pdf.1.ui_ctx { ctx.request_repaint(); }
        Ok(out)
    }

    pub(crate) fn poll_submit_export(&mut self, ctx: &egui::Context) {
        let Some(boxed) = self.drawing.pdf.1.submit_export.take() else { return };
        let SubmitExportJob { stage, cancel, mut done, mut total, mut label, started_with_modal } = *boxed;
        if started_with_modal && self.modals.active != Some(ActiveModalDialog::ExportSubmitPackage) {
            cancel.store(true, Ordering::Release);
            self.show_status_message(write::SUBMIT_CANCELED_MSG);
            return;
        }
        match stage {
            SubmitExportStage::PaintingBackdrop { mut scene, wait_for_tiles, deadline, plan } => {
                if cancel.load(Ordering::Acquire) {
                    self.modals.submit_result_banner = None;
                    self.show_status_message(write::SUBMIT_CANCELED_MSG);
                    return;
                }
                scene.pass(self);
                let settled = (if wait_for_tiles { scene.ready() } else { scene.settled_local() }) || Instant::now() >= deadline;
                let next_stage = if !settled {
                    SubmitExportStage::PaintingBackdrop { scene, wait_for_tiles, deadline, plan }
                } else {
                    let backdrop = if self.has_rendered_sheet_backdrop(&scene) {
                        let f = if self.drawing.sheet.map_frame.is_valid() { self.drawing.sheet.map_frame } else { self.drawing.sheet.standard_chrome().map };
                        Some(write::SubmitBackdrop::Raster(scene.raster(), [f.x_mm, f.y_mm, f.width_mm, f.height_mm], scene.dpi))
                    } else {
                        None
                    };
                    let pdf_inputs = Some(self.sheet_pdf_inputs());
                    let rx = write::spawn_submit_worker(*plan, pdf_inputs, backdrop, Arc::clone(&cancel), Some(ctx.clone()));
                    label = "제출 꾸러미 준비 중…".to_owned();
                    SubmitExportStage::Exporting { rx }
                };
                self.drawing.pdf.1.submit_export = Some(Box::new(SubmitExportJob {
                    stage: next_stage, cancel, done, total, label, started_with_modal,
                }));
                ctx.request_repaint_after(Duration::from_millis(33));
            }
            SubmitExportStage::Exporting { rx } => {
                let mut finished = None;
                loop {
                    match rx.try_recv() {
                        Ok(SubmitWorkerMsg::Progress { done: d, total: t, label: l }) => (done, total, label) = (d, t, l),
                        Ok(SubmitWorkerMsg::Done(res)) => { finished = Some(res); break; }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            finished = Some(Err("제출 꾸러미 만들기가 중단되었습니다.".to_owned()));
                            break;
                        }
                    }
                }
                if let Some(res) = finished {
                    let _ = self.finish_submit_package_result(res);
                    ctx.request_repaint();
                } else {
                    self.drawing.pdf.1.submit_export = Some(Box::new(SubmitExportJob {
                        stage: SubmitExportStage::Exporting { rx }, cancel, done, total, label, started_with_modal,
                    }));
                    ctx.request_repaint_after(Duration::from_millis(33));
                }
            }
        }
    }

    fn pick_submit_parent(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.submit_parent_override { return Some(dir.clone()); }
        if cfg!(test) { return None; }
        rfd::FileDialog::new().set_title("제출 꾸러미를 만들 위치").set_directory(self.preferred_survey_dir()).pick_folder()
    }
}

#[path = "submit_package_write.rs"]
mod write;
#[path = "submit_layer_convert.rs"]
mod convert;
pub(crate) use convert::convert_layer_tooltip;
#[path = "submit_package_ask.rs"]
mod ask;

pub(crate) fn paint_submit_phase(app: &mut StrataAppState, ui: &mut egui::Ui) {
    if let Some(job) = app.drawing.pdf.1.submit_export.as_ref() {
        let cancelling = job.cancel.load(Ordering::Acquire);
        let (done, total) = (job.done, job.total);
        let status = if cancelling {
            "제출 꾸러미 만들기를 취소하는 중…".to_owned()
        } else if total > 0 {
            format!("제출 꾸러미를 만드는 중… ({done}/{total}) · {}", job.label)
        } else {
            format!("제출 꾸러미를 만드는 중… · {}", job.label)
        };
        let mut cancel_clicked = false;
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(ui_colors::tile())
            .stroke(Stroke::new(1.0, ui_colors::border_strong()))
            .corner_radius(ui_colors::RADIUS_CTRL)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(status).size(12.0).color(ui_colors::ink()));
                ui.add_space(4.0);
                let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), egui::Sense::hover());
                let p = ui.painter_at(bar);
                p.rect_filled(bar, 3.0, ui_colors::border());
                let frac = if total > 0 { (done.min(1000) as f32 / total.min(1000) as f32).clamp(0.05, 1.0) } else { 0.2 };
                p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * frac, bar.height())), 3.0, ui_colors::gold_solid());
                ui.add_space(4.0);
                let btn = egui::Button::new(egui::RichText::new("취소").size(12.0).color(ui_colors::ink()))
                    .fill(ui_colors::surface())
                    .stroke(Stroke::new(1.0, ui_colors::border_strong()))
                    .corner_radius(ui_colors::RADIUS_CTRL)
                    .min_size(Vec2::new(68.0, 28.0));
                cancel_clicked = ui.add_enabled(!cancelling, btn).clicked();
            });
        ui.add_space(4.0);
        if cancel_clicked { job.cancel.store(true, Ordering::Release); }
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        return;
    }
    ask::paint_submit_phase(app, ui);
}

#[cfg(test)]
#[path = "submit_package_run_tests.rs"]
mod tests;
