//! 모달 대화상자 모음 — 각 대화상자는 자기 파일에 있다.
//!
//! 원래 3,431줄 한 파일이던 것을 300줄 규칙(마스터플랜 Chapter 07)에 맞춰 나눴다.
//! 기존 경로 `crate::dialogs_modal::<이름>` 은 그대로 동작한다.

use crate::app_state::StrataAppState;
use crate::dialogs_download_print::render_download_and_print_dialogs;
use crate::gui_theme_fonts::ui_colors;
use crate::ribbon_icons::paint_strata_logo;
use eframe::egui::{self, Color32, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveModalDialog {
    NewSurvey,
    SurveyContour,
    AccountSettings,
    TrenchGenerator,
    ExportSubmitPackage,
    PaperSetup,
    DemDownload,
    HeritageRegionSelect,
    CadastralDownload,
    CadastralStyle,
    PdfPreparing,
    ControlPoint,
    SurveyArea,
    LineColor,
    VectorStyle,
    DemClass,
    ReferenceStatus,
    HeritageBrowser,
    TopographicImport,
    CadImportNotice,
    /// R7 background GeoTIFF export progress/cancel dialog.
    GeoTiffExporting,
    /// D3-12 DEM hillshade file options and progress dialog (`MainWindow.cpp:1707-1774`).
    DemHillshade,
    /// `QMessageBox::about` titled 「정보」 (MainWindow.cpp:3048).
    About,
}

impl ActiveModalDialog {
    /// True for C++ `QDialog::exec()` / `QMessageBox` blocking dialogs; false for the 8 modeless windows.
    #[must_use]
    pub(crate) const fn is_blocking_modal(self) -> bool {
        match self {
            Self::NewSurvey
            | Self::SurveyContour
            | Self::AccountSettings
            | Self::ExportSubmitPackage
            | Self::PaperSetup
            | Self::HeritageRegionSelect
            | Self::PdfPreparing
            | Self::ControlPoint
            | Self::SurveyArea
            | Self::LineColor
            | Self::VectorStyle
            | Self::CadastralStyle
            | Self::GeoTiffExporting
            | Self::DemHillshade
            | Self::About => true,
            Self::HeritageBrowser
            | Self::CadastralDownload
            | Self::DemDownload
            | Self::DemClass
            | Self::ReferenceStatus
            | Self::TrenchGenerator
            | Self::TopographicImport
            | Self::CadImportNotice => false,
        }
    }
}

pub use crate::modal_types::{topo_crs_label_ko, topo_default_crs_idx, topo_record_key, TOPO_CRS_CANDIDATES, TOPO_CRS_UNKNOWN};
pub use crate::modal_types::{ModalDialogController, TopoTableRow};

pub fn render_strata_modal_header(ui: &mut egui::Ui, title: &str, open: &mut bool) {
    ui.horizontal(|ui| {
        let (logo_r, _) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), egui::Sense::hover());
        paint_strata_logo(&ui.painter_at(logo_r), logo_r);
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).size(13.5).color(ui_colors::ink()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close_btn = egui::Button::new(egui::RichText::new("×").size(18.0).color(ui_colors::ink_muted()))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE);
            if ui.add(close_btn).clicked() {
                *open = false;
            }
        });
    });
    ui.add_space(8.0);
}

/// Primary Ash-Gold CTA button (`#D4A84B` fill, `#E8C16A` border, `#111114` ink, 8.44:1 AAA).
pub(crate) fn primary_cta_button(text: egui::RichText) -> egui::Button<'static> {
    egui::Button::new(text.color(ui_colors::gold_ink()).strong())
        .fill(ui_colors::gold_solid())
        .stroke(Stroke::new(1.0, ui_colors::gold_bright()))
        .corner_radius(ui_colors::RADIUS_CTRL)
}

/// Secondary / cancel Ash-Gold button (inherits `#1B1B21` tile rest, `#23232B` hover, `#241F14` active).
pub(crate) fn secondary_modal_button(text: egui::RichText) -> egui::Button<'static> {
    egui::Button::new(text.color(ui_colors::ink())).corner_radius(ui_colors::RADIUS_CTRL)
}

#[path = "dlg_about.rs"]
mod dlg_about;
#[path = "map_offscreen_labels.rs"]
pub(crate) mod map_offscreen_labels;
#[path = "map_offscreen_survey.rs"]
pub(crate) mod map_offscreen_survey;
#[path = "map_offscreen_render.rs"]
pub(crate) mod map_offscreen_render;
#[path = "map_geotiff_export.rs"]
pub(crate) mod map_geotiff_export;
#[path = "dlg_geotiff_export.rs"]
mod dlg_geotiff_export;
#[path = "dlg_dem_hillshade.rs"]
pub(crate) mod dlg_dem_hillshade;

pub(crate) use crate::modal_control::render_control_point;
pub(crate) use crate::modal_export::render_export_submit_package;
pub(crate) use crate::modal_paper_account::render_account_settings;
pub(crate) use crate::modal_paper_account::render_paper_setup;
pub(crate) use crate::modal_reference::render_reference_status;
pub(crate) use crate::modal_style::render_line_color;
pub(crate) use crate::modal_style_demclass::render_dem_class;
pub(crate) use crate::modal_survey::render_survey_area;

pub(crate) fn cancel_topo_import_modal_jobs(app: &mut StrataAppState) {
    app.modals.topo_scan_async.cancel_active();
    crate::dlg_topographic_import::topo_import_load::cancel_topo_import_job(app);
}

fn poll_background_jobs(app: &mut StrataAppState, ctx: &egui::Context) {
    if app.modals.strata3d.poll_for_survey(app.survey_path.as_deref()) {
        ctx.request_repaint_after(std::time::Duration::from_millis(80));
    }
    if app.modals.active != Some(ActiveModalDialog::TopographicImport)
        && crate::dlg_topographic_import::topo_import_load::poll_topo_import_job(app)
    {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    if app.modals.active != Some(ActiveModalDialog::GeoTiffExporting)
        && app.modals.geotiff_export.running
        && app.poll_geotiff_export_job()
    {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    if app.modals.active != Some(ActiveModalDialog::DemHillshade)
        && app.modals.dem_hillshade.running
        && app.poll_dem_hillshade_job()
    {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

pub fn render_active_modal_dialogs(app: &mut StrataAppState, ctx: &egui::Context) {
    poll_background_jobs(app, ctx);
    let Some(kind) = app.modals.active else {
        return;
    };
    let mut open = true;
    match kind {
        ActiveModalDialog::PaperSetup => render_paper_setup(app, ctx, &mut open),
        ActiveModalDialog::DemDownload => crate::dem_download_ui::render_dem_download(app, ctx, &mut open),
        ActiveModalDialog::AccountSettings => render_account_settings(app, ctx, &mut open),
        ActiveModalDialog::About => dlg_about::render_about(ctx, &mut open),
        ActiveModalDialog::ExportSubmitPackage => render_export_submit_package(app, ctx, &mut open),
        ActiveModalDialog::ControlPoint => render_control_point(app, ctx, &mut open),
        ActiveModalDialog::SurveyArea => render_survey_area(app, ctx, &mut open),
        ActiveModalDialog::LineColor => render_line_color(app, ctx, &mut open),
        ActiveModalDialog::VectorStyle => crate::modal_vector_style::render_vector_style(app, ctx, &mut open),
        ActiveModalDialog::DemClass => render_dem_class(app, ctx, &mut open),
        ActiveModalDialog::CadastralStyle => crate::ref_vector::cadastral::layer::render_cadastral_style(app, ctx, &mut open),
        ActiveModalDialog::ReferenceStatus => render_reference_status(app, ctx, &mut open),
        ActiveModalDialog::GeoTiffExporting => dlg_geotiff_export::render_geotiff_exporting(app, ctx, &mut open),
        ActiveModalDialog::DemHillshade => dlg_dem_hillshade::render_dem_hillshade(app, ctx, &mut open),
        other => render_download_and_print_dialogs(app, ctx, other, &mut open),
    }
    if !open {
        if matches!(kind, ActiveModalDialog::ExportSubmitPackage) {
            app.submit_phase = None;
            app.modals.submit_result_banner = None;
        }
        if matches!(kind, ActiveModalDialog::GeoTiffExporting) && app.modals.geotiff_export.running {
            app.modals.geotiff_export.cancel.store(true, std::sync::atomic::Ordering::Release);
            return;
        }
        if matches!(kind, ActiveModalDialog::DemHillshade) && app.modals.dem_hillshade.running {
            app.modals.dem_hillshade.cancel.store(true, std::sync::atomic::Ordering::Release);
            return;
        }
        if matches!(kind, ActiveModalDialog::TopographicImport) {
            cancel_topo_import_modal_jobs(app);
        }
        app.modals.active = None;
    }
}
