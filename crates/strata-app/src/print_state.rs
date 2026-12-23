//! Print tab state, target/cpp-ref/src/app/KaPrintDialog.cpp:83-166,327-460,521-561.

use std::collections::BTreeSet;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use strata_layout::sheet_composer::SheetPaperSize;

use super::print_device::{PrintRequest, Printer};
use super::print_job::PrintJobSlot;
use super::print_output_scale::{output_factor, PrintOutputTarget};
use super::print_plan::{apply_skipped, build_plan, build_plan_scaled, DevicePaper, PrintMode, PrintPlan};
use super::print_settings_ini::PrintIniSettings;

#[derive(Debug, Default)]
pub(crate) enum CatalogState {
    #[default]
    Unrequested,
    Loading(Receiver<Result<Vec<Printer>, String>>),
    Ready(Vec<Printer>),
    Failed(String),
}

impl Clone for CatalogState {
    fn clone(&self) -> Self {
        match self {
            Self::Ready(printers) => Self::Ready(printers.clone()),
            Self::Failed(why) => Self::Failed(why.clone()),
            Self::Unrequested | Self::Loading(_) => Self::Unrequested,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PrintTabState {
    pub single_sheet: bool,
    pub paper: SheetPaperSize,
    pub dpi: u32,
    pub overlap_mm: f64,
    pub marks: bool,
    pub overview: bool,
    pub selected: Option<String>,
    pub output_path: String,
    pub output_target: PrintOutputTarget,
    pub skipped: BTreeSet<usize>,
    pub(crate) grid_shape: (u32, u32),
    pub(crate) ini_loaded: bool,
    pub(crate) ini_sheet_set: bool,
    pub(crate) catalog_initialized: bool,
    pub(crate) single_sheet_user_chosen: bool,
    pub(crate) single_sheet_default_drawing_mm: Option<[f64; 2]>,
    pub saved_tiles_notice: Option<String>,
    pub catalog: CatalogState,
    pub job: PrintJobSlot,
}

impl Default for PrintTabState {
    fn default() -> Self {
        Self {
            single_sheet: true,
            paper: SheetPaperSize::A4,
            dpi: 300,
            overlap_mm: 10.0,
            marks: true,
            overview: true,
            selected: None,
            output_path: String::new(),
            output_target: PrintOutputTarget::Drawing,
            skipped: BTreeSet::new(),
            grid_shape: (0, 0),
            ini_loaded: false,
            ini_sheet_set: false,
            catalog_initialized: false,
            single_sheet_user_chosen: false,
            single_sheet_default_drawing_mm: None,
            saved_tiles_notice: None,
            catalog: CatalogState::Unrequested,
            job: PrintJobSlot::default(),
        }
    }
}

impl PrintTabState {
    pub(crate) fn ensure_catalog(&mut self) {
        if !matches!(self.catalog, CatalogState::Unrequested) {
            return;
        }
        let (send, receive) = channel();
        let read: fn() -> Result<Vec<Printer>, String> = if cfg!(test) { || Ok(Vec::new()) } else { super::print_device::discover };
        std::thread::spawn(move || {
            drop(send.send(read()));
        });
        self.catalog = CatalogState::Loading(receive);
    }

    pub(crate) fn poll_catalog(&mut self) {
        let CatalogState::Loading(receive) = &self.catalog else { return };
        match receive.try_recv() {
            Ok(Ok(printers)) => self.install_catalog(printers),
            Ok(Err(why)) => self.catalog = CatalogState::Failed(why),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.catalog = CatalogState::Failed("Printer discovery stopped".to_owned()),
        }
    }

    pub(crate) fn install_catalog(&mut self, printers: Vec<Printer>) {
        let first = !self.catalog_initialized;
        self.catalog_initialized = true;
        if !printers.iter().any(|p| Some(&p.name) == self.selected.as_ref()) {
            self.selected = printers.iter().find(|p| p.is_default).or_else(|| printers.first()).map(|p| p.name.clone());
        }
        self.catalog = CatalogState::Ready(printers);
        if first && !self.ini_sheet_set && self.selected_printer().is_some_and(|p| paper_for(p, SheetPaperSize::A3).is_some()) {
            self.paper = SheetPaperSize::A3;
            if !self.single_sheet_user_chosen {
                if let Some(drawing_mm) = self.single_sheet_default_drawing_mm {
                    self.single_sheet = self.default_single_sheet_for(drawing_mm);
                }
            }
        }
    }

    pub(crate) fn selected_printer(&self) -> Option<&Printer> {
        let CatalogState::Ready(printers) = &self.catalog else { return None };
        printers.iter().find(|p| Some(&p.name) == self.selected.as_ref())
    }

    /// Selected printer's physical paper when known, else C++ 5 mm default margins (`KaPrintDialog.cpp:36,363-378`).
    pub(crate) fn effective_paper(&self) -> DevicePaper {
        self.selected_printer()
            .and_then(|printer| paper_for(printer, self.paper))
            .cloned()
            .unwrap_or_else(|| DevicePaper::default_with_margins(self.paper))
    }

    /// True when `drawing_mm` fits on a single sheet without tiling (`KaPrintDialog.cpp:221-223`).
    pub(crate) fn default_single_sheet_for(&self, drawing_mm: [f64; 2]) -> bool {
        if drawing_mm.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return false;
        }
        let landscape = drawing_mm[0] > drawing_mm[1];
        let (paper_mm, _) = self.effective_paper().clamped_printable(landscape);
        drawing_mm[0] <= paper_mm[0] + 0.5 && drawing_mm[1] <= paper_mm[1] + 0.5
    }

    /// Toggles 0-based sheet index in `skipped`, always preserving at least 1 sheet (`KaPrintDialog.cpp:327-333`).
    pub(crate) fn toggle_sheet(&mut self, index: usize, total_sheets: usize) {
        if self.single_sheet || total_sheets == 0 || index >= total_sheets {
            return;
        }
        if !self.skipped.remove(&index) {
            self.skipped.insert(index);
            if self.skipped.len() >= total_sheets {
                self.skipped.remove(&index);
            }
        }
    }

    pub(crate) fn restore_all_sheets(&mut self) {
        self.skipped.clear();
    }

    /// Clears skipped indices whenever the tile grid dimensions change (`KaPrintDialog.cpp:434-438`).
    pub(crate) fn sync_grid_shape(&mut self, rows: u32, cols: u32) {
        if (rows, cols) != self.grid_shape {
            self.skipped.clear();
            self.grid_shape = (rows, cols);
        }
    }

    #[cfg(test)]
    pub(crate) fn plan(&self, drawing: [f64; 2]) -> Result<PrintPlan, String> {
        self.plan_with_scale(drawing, 0.0)
    }

    pub(crate) fn plan_with_scale(&self, drawing: [f64; 2], drawing_scale: f64) -> Result<PrintPlan, String> {
        let paper = self.effective_paper();
        if self.single_sheet {
            build_plan(drawing, &paper, PrintMode::Single)
        } else {
            let factor = output_factor(self.output_target, drawing, drawing_scale);
            build_plan_scaled(drawing, &paper, PrintMode::Tiled { overlap_mm: self.overlap_mm, marks: self.marks, overview: self.overview }, factor)
        }
    }

    pub(crate) fn synced_plan(&mut self, drawing: [f64; 2], drawing_scale: f64) -> Result<PrintPlan, String> {
        let plan = self.plan_with_scale(drawing, drawing_scale)?;
        if !self.single_sheet {
            self.sync_grid_shape(plan.rows, plan.cols);
        }
        Ok(plan)
    }

    pub(crate) fn filtered_tiled_plan(&self, drawing: [f64; 2], drawing_scale: f64) -> Result<PrintPlan, String> {
        let paper = self.effective_paper();
        let factor = output_factor(self.output_target, drawing, drawing_scale);
        let mut plan = build_plan_scaled(
            drawing,
            &paper,
            PrintMode::Tiled { overlap_mm: self.overlap_mm, marks: self.marks, overview: self.overview },
            factor,
        )?;
        apply_skipped(&mut plan, &self.skipped)?;
        Ok(plan)
    }

    #[cfg(test)]
    pub(crate) fn request(&self, title: &str, drawing_mm: [f64; 2]) -> Result<PrintRequest, String> {
        self.request_with_scale(title, drawing_mm, 0.0)
    }

    pub(crate) fn request_with_scale(&self, title: &str, drawing_mm: [f64; 2], drawing_scale: f64) -> Result<PrintRequest, String> {
        let printer = self.selected_printer().ok_or("설치된 프린터가 없습니다. 나눈 장을 PDF로 저장해 다른 PC나 출력소에서 찍으세요.")?;
        let paper = paper_for(printer, self.paper).ok_or("이 용지로는 인쇄할 수 없습니다")?;
        let plan = if self.single_sheet {
            build_plan(drawing_mm, paper, PrintMode::Single)?
        } else {
            let factor = output_factor(self.output_target, drawing_mm, drawing_scale);
            let mut plan = build_plan_scaled(
                drawing_mm,
                paper,
                PrintMode::Tiled { overlap_mm: self.overlap_mm, marks: self.marks, overview: self.overview },
                factor,
            )?;
            apply_skipped(&mut plan, &self.skipped)?;
            plan
        };
        let output = if printer.file_output {
            if self.output_path.trim().is_empty() {
                return Err("저장할 PDF 파일 경로를 지정하세요.".to_owned());
            }
            Some(std::path::PathBuf::from(self.output_path.trim()))
        } else {
            None
        };
        Ok(PrintRequest { printer: printer.name.clone(), title: title.to_owned(), paper: paper.clone(), plan, drawing_mm, dpi: self.dpi, output })
    }

    /// Button text matching `KaPrintDialog::printButtonText` (`KaPrintDialog.cpp:521-526`).
    #[must_use]
    pub(crate) fn button_text_for_plan(single_sheet: bool, plan: &PrintPlan) -> String {
        if single_sheet {
            return "인쇄 · 1장".to_owned();
        }
        let sheets = plan.pages.len();
        if plan.overview && sheets > 0 {
            format!("인쇄 · {sheets}장 + 안내 1장")
        } else {
            format!("인쇄 · {sheets}장")
        }
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn print_button_text(&self, drawing_mm: [f64; 2], drawing_scale: f64) -> String {
        if self.single_sheet {
            return "인쇄 · 1장".to_owned();
        }
        let Ok(plan) = self.filtered_tiled_plan(drawing_mm, drawing_scale) else {
            return "인쇄".to_owned();
        };
        Self::button_text_for_plan(false, &plan)
    }

    pub(crate) fn apply_ini_settings(&mut self, settings: &PrintIniSettings) {
        if !settings.printer.is_empty() {
            self.selected = Some(settings.printer.clone());
        }
        if settings.sheet.is_some() {
            self.paper = settings.paper_size();
            self.ini_sheet_set = true;
        }
        self.overlap_mm = settings.overlap;
        self.dpi = settings.dpi;
        self.marks = settings.marks;
        self.overview = settings.overview;
    }

    #[must_use]
    pub(crate) fn to_ini_settings(&self) -> PrintIniSettings {
        PrintIniSettings {
            printer: self.selected.clone().unwrap_or_default(),
            sheet: Some(i32::from(self.paper == SheetPaperSize::A3)),
            overlap: self.overlap_mm,
            dpi: self.dpi,
            marks: self.marks,
            overview: self.overview,
        }
    }
}

pub(crate) fn paper_for(printer: &Printer, paper: SheetPaperSize) -> Option<&DevicePaper> {
    let (width, height) = paper.portrait_dimensions_mm();
    printer.papers.iter().find(|p| (p.width_mm - width).abs() <= 2.0 && (p.height_mm - height).abs() <= 2.0)
}
