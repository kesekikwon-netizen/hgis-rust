//! 「PDF 내보내기」 and 「나눈 장을 PDF로 저장…」 — vector PDFs built and written off the UI thread
//! (`KaDrawingStudio.cpp:3758-3855`, `KaPrintDialog.cpp:563-620`, `TilePrint.cpp:419-453`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

#[cfg(test)]
use super::sheet_scene::ready;
pub(crate) use super::sheet_pdf_file::{print_dpi, CANCELLED, DESIGN_PX_PER_MM};
use super::sheet_pdf_file::render_note;
pub(crate) use super::sheet_pdf_source::{build_vector_pdf, SheetPdfInputs};
use super::sheet_pdf_source::spawn_pdf_worker;
use super::sheet_scene::SheetScene;
use crate::app_state::user_error::FieldError;
use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;
use crate::dlg_drawing_print::print_plan::PrintPlan;
use eframe::egui;

enum Stage {
    Painting,
    Making(Receiver<Made>),
}

#[derive(Clone)]
pub(crate) struct TiledPdfJob {
    pub(crate) plan: PrintPlan,
    pub(crate) sheet_name: &'static str,
}

impl TiledPdfJob {
    fn page_count(&self) -> usize {
        self.plan.pages.len() + usize::from(self.plan.overview)
    }
}

pub(crate) enum Made {
    Progress { done: usize, total: usize },
    Saving,
    Done(Result<usize, String>),
}

pub(crate) fn saved_words(target: &std::path::Path, left_out: usize) -> String {
    match left_out {
        0 => format!("저장: {}", target.display()),
        _ => format!("저장: {} · 그림 {left_out}개는 PDF에 넣지 못했습니다.", target.display()),
    }
}

pub(crate) struct SheetPdf {
    target: PathBuf,
    scene: SheetScene,
    stage: Stage,
    saving: bool,
    tiled_progress: Option<(usize, usize)>,
    tiled: Option<TiledPdfJob>,
    pub(crate) cancel: Arc<AtomicBool>,
}

impl SheetPdf {
    pub(crate) fn title(&self) -> &'static str {
        if self.tiled.is_some() { "나눈 장 PDF" } else { "PDF 내보내기" }
    }

    pub(crate) fn words(&self) -> String {
        if let Some(tiled) = &self.tiled {
            return match self.stage {
                Stage::Painting => "도면을 정리하는 중…".to_owned(),
                Stage::Making(_) if self.saving => "나눈 장을 PDF로 저장하는 중…".to_owned(),
                // KaPrintDialog.cpp:585, 606
                Stage::Making(_) => match self.tiled_progress {
                    Some((done, total)) => format!("나눈 장을 PDF로 저장하는 중… {done} / {total}쪽"),
                    None => format!("나눈 장을 PDF로 저장하는 중… ({}쪽)", tiled.page_count()),
                },
            };
        }
        match self.stage {
            Stage::Painting => "도면을 정리하는 중…".to_owned(),
            Stage::Making(_) if self.saving => "파일을 저장하는 중…".to_owned(),
            Stage::Making(_) => render_note(self.scene.paper_mm, self.scene.dpi),
        }
    }
}

#[derive(Default)]
pub(crate) struct SheetPdfSlot(
    pub(crate) Option<Box<SheetPdf>>,
    pub(crate) crate::real_survey::AppAsyncSlots,
);

impl Clone for SheetPdfSlot {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for SheetPdfSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "SheetPdf(making)" } else { "SheetPdf(none)" })
    }
}

impl StrataAppState {
    pub(crate) fn export_sheet_pdf(&mut self) {
        if self.drawing.pdf.0.is_some() {
            return;
        }
        let mut dialog = rfd::FileDialog::new().set_title("도면 PDF 저장").set_file_name("도면.pdf").add_filter("PDF", &["pdf"]);
        if let Some(folder) = self.survey_path.as_ref().and_then(|path| path.parent()) {
            dialog = dialog.set_directory(folder);
        }
        if let Some(target) = dialog.save_file() {
            self.start_sheet_pdf(target);
        }
    }

    pub(crate) fn start_sheet_pdf(&mut self, target: PathBuf) {
        let paper_mm = [self.drawing.sheet.width_mm, self.drawing.sheet.height_mm];
        let px_per_mm = self.drawing.screen_px_per_mm.unwrap_or(DESIGN_PX_PER_MM);
        let dpi = print_dpi(paper_mm);
        let job = SheetPdf {
            target,
            scene: SheetScene::new_backdrop(paper_mm, px_per_mm, dpi),
            stage: Stage::Painting,
            saving: false,
            tiled_progress: None,
            tiled: None,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        self.drawing.mark_user_composed();
        self.drawing.pdf.0 = Some(Box::new(job));
        self.modals.active = Some(ActiveModalDialog::PdfPreparing);
    }

    pub(crate) fn export_tiled_sheet_pdf(&mut self) {
        if self.drawing.pdf.0.is_some() || self.printing.job.0.is_some() {
            return;
        }
        let paper_mm = [self.drawing.sheet.width_mm, self.drawing.sheet.height_mm];
        let scale = f64::from(self.drawing.sheet.scale_denominator);
        if let Err(why) = self.printing.filtered_tiled_plan(paper_mm, scale) {
            self.warn_field(FieldError::warn("나눈 장 PDF", "나눈 장을 PDF로 저장하지 못했습니다", &why, ""));
            return;
        }
        let trimmed = self.drawing.title_ko.trim();
        let base = if trimmed.is_empty() { "도면" } else { trimmed };
        let mut dialog = rfd::FileDialog::new()
            .set_title("나눈 장 PDF 저장")
            .set_file_name(format!("{base}-나눠찍기.pdf"))
            .add_filter("PDF", &["pdf"]);
        if let Some(folder) = self.survey_path.as_ref().and_then(|path| path.parent()) {
            dialog = dialog.set_directory(folder);
        }
        if let Some(target) = dialog.save_file() {
            if let Err(why) = self.start_tiled_sheet_pdf(target) {
                self.warn_field(FieldError::warn("나눈 장 PDF", "나눈 장을 PDF로 저장하지 못했습니다", &why, ""));
            }
        }
    }

    pub(crate) fn start_tiled_sheet_pdf(&mut self, target: PathBuf) -> Result<(), String> {
        let paper_mm = [self.drawing.sheet.width_mm, self.drawing.sheet.height_mm];
        let scale = f64::from(self.drawing.sheet.scale_denominator);
        let plan = self.printing.filtered_tiled_plan(paper_mm, scale)?;
        let sheet_name = self.printing.paper.label_ko();
        let px_per_mm = self.drawing.screen_px_per_mm.unwrap_or(DESIGN_PX_PER_MM);
        let dpi = print_dpi(paper_mm).min(self.printing.dpi as f32);
        let job = SheetPdf {
            target,
            scene: SheetScene::new_backdrop(paper_mm, px_per_mm, dpi),
            stage: Stage::Painting,
            saving: false,
            tiled_progress: None,
            tiled: Some(TiledPdfJob { plan, sheet_name }),
            cancel: Arc::new(AtomicBool::new(false)),
        };
        self.printing.saved_tiles_notice = None;
        self.drawing.pdf.0 = Some(Box::new(job));
        self.modals.active = Some(ActiveModalDialog::PdfPreparing);
        Ok(())
    }

    pub(crate) fn advance_sheet_pdf(&mut self, screen: &egui::Context) {
        self.drawing.pdf.1.ui_ctx = Some(screen.clone());
        self.poll_submit_export(screen);
        self.poll_buffer_heritage(screen);
        let Some(mut job) = self.drawing.pdf.0.take() else { return };
        let cancelled = job.cancel.load(Ordering::Acquire);
        let ended = match &job.stage {
            Stage::Painting if cancelled => Some(Err(CANCELLED.to_owned())),
            Stage::Painting => {
                job.scene.pass(self);
                if job.scene.ready() {
                    let f = if self.drawing.sheet.map_frame.is_valid() {
                        self.drawing.sheet.map_frame
                    } else {
                        self.drawing.sheet.standard_chrome().map
                    };
                    let basemap = if self.has_rendered_sheet_backdrop(&job.scene) {
                        Some((job.scene.raster(), [f.x_mm, f.y_mm, f.width_mm, f.height_mm], job.scene.dpi))
                    } else {
                        None
                    };
                    let inputs = self.sheet_pdf_inputs();
                    let rx = spawn_pdf_worker(job.target.clone(), Arc::clone(&job.cancel), job.tiled.clone(), inputs, basemap);
                    job.stage = Stage::Making(rx);
                }
                None
            }
            Stage::Making(receive) => {
                let mut done = None;
                loop {
                    match receive.try_recv() {
                        Ok(Made::Done(written)) => {
                            done = Some(written);
                            break;
                        }
                        Ok(Made::Saving) => job.saving = true,
                        Ok(Made::Progress { done: d, total }) => job.tiled_progress = Some((d, total)),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            done = Some(Err("PDF를 만드는 중에 멈췄습니다.".to_owned()));
                            break;
                        }
                    }
                }
                done
            }
        };
        let Some(ended) = ended else {
            self.modals.active = Some(ActiveModalDialog::PdfPreparing);
            self.drawing.pdf.0 = Some(job);
            // Throttle polling to ~30 Hz instead of spinning 100% CPU via immediate request_repaint().
            screen.request_repaint_after(Duration::from_millis(33));
            return;
        };
        screen.request_repaint();
        if self.modals.active == Some(ActiveModalDialog::PdfPreparing) {
            self.modals.active = None;
        }
        if let Some(tiled) = job.tiled {
            match ended {
                Ok(_) => {
                    self.save_print_settings_to_ini();
                    let pages = tiled.page_count();
                    self.printing.saved_tiles_notice = Some(format!(
                        "{pages}쪽을 저장했습니다.\n{}\n\n다른 PC나 출력소에서 찍을 때는 꼭 「실제 크기(100%)」로 찍으세요. 「용지에 맞춤」으로 찍으면 축척이 틀어집니다. 각 장 아래 5 cm 확인선을 자로 재어 확인할 수 있습니다.",
                        job.target.display()
                    ));
                    self.show_status_message(format!("{pages}쪽을 저장했습니다. {}", job.target.display()));
                }
                Err(why) if why == CANCELLED => self.show_status_message(CANCELLED),
                Err(why) => {
                    self.warn_field(FieldError::warn("나눈 장 PDF", "나눈 장을 PDF로 저장하지 못했습니다", &why, ""));
                    self.show_status_message(format!("나눈 장을 PDF로 저장하지 못했습니다 · {why}"));
                }
            }
            return;
        }
        match ended {
            Ok(left_out) => self.show_status_message(saved_words(&job.target, left_out)),
            Err(why) if why == CANCELLED => self.show_status_message(CANCELLED),
            Err(why) => self.show_status_message(format!("PDF를 저장하지 못했습니다. {why}")),
        }
    }

    pub(crate) fn drop_sheet_pdf(&mut self) {
        self.cancel_submit_export();
        self.cancel_buffer_heritage();
        if let Some(job) = self.drawing.pdf.0.take() {
            job.cancel.store(true, Ordering::Release);
            if self.modals.active == Some(ActiveModalDialog::PdfPreparing) {
                self.modals.active = None;
            }
        }
    }
}

#[cfg(test)]
#[path = "gui_tab_drawing_print_tests.rs"]
mod tests;
