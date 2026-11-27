//! `ModalDialogController` 구조체와 기본값.
//!
//! `modal_types.rs` 가 300줄을 넘어 나눴다. `dialogs_modal` 이 재수출한다.

use strata_geo::trench_grid::{TrenchShapeKind, TrenchStandardLength};
use strata_types::crs::WorkCrs;
use crate::dialogs_modal::ActiveModalDialog;

#[path = "topo_scan_async.rs"]
pub(crate) mod topo_scan_async;

/// One adjacent 시·군 intersecting the survey area's 1~5 km buffer (`HeritageNearbyRegions.cpp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearbyHeritageChoice {
    pub sido: String,
    pub city: String,
    pub checked: bool,
    /// True when the adjacent 시·군 lies within 1 km of the survey area (auto-checked ON).
    pub within_1km: bool,
}


#[derive(Debug, Clone)]
pub struct ModalDialogController {
    pub active: Option<ActiveModalDialog>,
    /// KaCadImportNotice.cpp — 끌어 놓은 CAD 도면 경로
    pub cad_import_path: String,
    pub new_survey_name: String,
    pub new_survey_crs: WorkCrs,
    pub new_survey_crs_manual: bool,
    pub new_survey_error: Option<String>,
    pub contour_file_path: String,
    pub contour_empty_rejected: bool,
    /// Shown in the preview after 「등고선 만들기」 fails. Cleared when the path changes.
    pub contour_build_note: Option<String>,
    pub contour_interval_m: f64,
    pub contour_swap_axes: bool,
    pub contour_exclude_suspicious: bool,
    pub contour_use_breaklines: bool,
    pub contour_advanced_open: bool,
    pub contour_max_edge_m: f64,
    pub contour_cell_size_m: f64,
    pub vworld_key_input: String,
    pub heritage_id_input: String,
    pub ngii_id_input: String,
    pub trench_length: TrenchStandardLength,
    pub trench_shape: TrenchShapeKind,
    pub trench_grid_snap: bool,
    pub trench_auto_place: bool,
    pub trench_azimuth_deg: f64,
    pub trench_coverage_pct: f32,
    // D6 KaTrenchDialog.cpp / KaTrenchDialogPlan.cpp
    /// 0 = 시굴조사 10%, 1 = 표본조사 2%, 2 = 직접 지정 (KaTrenchDialog.cpp:27-155)
    pub trench_survey_kind_idx: usize,
    /// "지형 사면 방향으로 넣기(등고선 직교)"
    pub trench_slope_align: bool,
    /// 둑(간격) m
    pub trench_balk_m: f64,
    pub trench_rows: usize,
    pub trench_cols: usize,
    pub trench_prefix: String,
    // D6 KaSurveyContourDialog.cpp — 파일 좌표계 선택 (5개 라벨)
    pub contour_file_crs_idx: usize,
    pub custom_paper_mode: bool,
    // T6 (1) KaControlPointDialog 상태
    pub cp_id: String,
    pub cp_x: String,
    pub cp_y: String,
    pub cp_z: String,
    pub cp_swap_axes: bool,
    pub cp_datum: String,
    pub cp_ellipsoid: String,
    pub cp_projection: String,
    pub cp_origin: String,
    pub cp_accuracy: String,
    pub cp_pdop: String,
    pub cp_fix: String,
    pub control_points_world: Vec<(String, [f64; 2], Option<f64>)>,
    // T6 (2) KaSurveyAreaDialog 상태
    pub survey_area_layer_name: String,
    pub survey_area_continue_idx: usize,
    pub survey_area_color_idx: usize,
    pub survey_area_width_mm: f32,
    // T6 (3) KaLineColorDialog 상태
    pub line_color_idx: usize,
    pub line_color_rgb: [u8; 3],
    pub line_width_mm: f32,
    pub applied_line_color_rgb: Option<[u8; 3]>,
    pub(crate) vector_style: Option<crate::modal_vector_style::VectorStyleSession>,
    // T6 (4) KaDemClassDialog 상태
    pub dem_preset_idx: usize,
    pub dem_relief_enabled: bool,
    pub dem_exaggeration: f32,
    pub dem_relief_strength_pct: u32,
    pub dem_status_text: String,
    // T8 KaHeritageBrowser ("주변유적 받기") 상태
    pub heritage_sido: String,
    pub heritage_city: String,
    pub heritage_nearby: Vec<NearbyHeritageChoice>,
    pub heritage_nearby_note: Option<String>,
    pub heritage_reuse_recent: bool,
    pub heritage_show_details: bool,
    pub heritage_request_log: Vec<String>,
    // T9 KaTopographicImportDialog ("수치지형도 — 좌표계 확인과 지도 추가") 상태
    /// C++ `MainWindowTopographic.cpp:131-148` `showTopographicFiles(folder)` 의 그 폴더.
    /// 비어 있으면 아직 고르지 않았다.
    pub topo_folder: String,
    /// 폴더를 실제로 스캔했는가(`TopographicCatalog::scan` 을 한 번 돌렸는가).
    pub topo_scanned: bool,
    /// C++ `KaTopographicImportDialog::m_records` — 스캔 결과 그대로.
    pub topo_records: Vec<strata_net::topographic_catalog::Record>,
    pub topo_row_checks: Vec<bool>,
    pub topo_row_crs_idx: Vec<usize>,
    pub topo_row_already_loaded: Vec<bool>,
    pub topo_selected_row: usize,
    pub topo_maps_enabled: bool,
    pub topo_progress_pct: f32,
    pub topo_status_text: String,
    pub topo_imported_count: usize,
    /// C++ `ScanResult.filesRead` / `cacheHits` / `warnings` — 상태줄 문구용.
    pub topo_files_read: usize,
    pub topo_cache_hits: usize,
    pub topo_warnings: Vec<String>,
    pub topo_scan_error: Option<String>,
    // D4 KaTopographicBrowser ("수치지형도 내려받기") 상태
    /// false = compact summary panel, true = expanded official details
    pub topo_browser_detail: bool,
    /// 0..=5 -> "도엽 확인" .. "지도에 올리기"
    pub topo_browser_stage: usize,
    pub topo_browser_login_id: String,
    pub topo_browser_login_pw: String,
    pub topo_browser_birth_date: String,
    pub topo_browser_purpose: String,
    pub topo_browser_auto_stopped: bool,
    pub topo_browser_log: Vec<String>,
    /// Cached checklist evaluation for `ExportSubmitPackage` (`PERF-08`).
    pub(crate) checklist_cache: Option<crate::modal_export::ChecklistCache>,
    pub(crate) checklist_recheck_nonce: u64,
    /// Last submit package outcome shown inside `ExportSubmitPackage` (`C-01`).
    pub(crate) submit_result_banner: Option<Result<String, String>>,
    /// PERF-06 / PERF-16(2) async topo folder scanner and row cache.
    pub(crate) topo_scan_async: topo_scan_async::TopoScanAsyncState,
    /// R7 background GeoTIFF export worker state.
    pub(crate) geotiff_export: crate::dialogs_modal::map_geotiff_export::GeoTiffExportState,
    /// D3-12 DEM hillshade options and worker state.
    pub(crate) dem_hillshade: crate::dialogs_modal::dlg_dem_hillshade::DemHillshadeState,
    /// D3-16 external `strata-3d` Named Pipe UI bridge state.
    pub(crate) strata3d: crate::gui_tab_terrain3d::strata3d_link::Strata3dUiState,
}

impl Default for ModalDialogController {
    fn default() -> Self {
        Self {
            active: None,
            cad_import_path: String::new(),
            // target/cpp-ref/src/app/KaNewSurveyDialog.cpp:55-57 — starts empty.
            new_survey_name: String::new(),
            new_survey_crs: WorkCrs::Epsg5187,
            new_survey_crs_manual: false,
            new_survey_error: None,
            // target/cpp-ref/src/app/KaSurveyContourDialog.cpp:29,126-131 — starts with no file chosen.
            contour_file_path: String::new(),
            contour_empty_rejected: false,
            contour_build_note: None,
            contour_interval_m: 0.5,
            contour_swap_axes: false,
            contour_exclude_suspicious: true,
            contour_use_breaklines: true,
            contour_advanced_open: false,
            // KaSurveyContourDialog.cpp — 0 means the maximum edge is unused.
            contour_max_edge_m: 0.0,
            contour_cell_size_m: 0.5,
            vworld_key_input: String::new(),
            heritage_id_input: String::new(),
            ngii_id_input: String::new(),
            trench_length: TrenchStandardLength::M20,
            trench_shape: TrenchShapeKind::Straight,
            trench_grid_snap: false,
            trench_auto_place: true,
            trench_azimuth_deg: 0.0,
            trench_coverage_pct: 10.0,
            trench_survey_kind_idx: 0,
            trench_slope_align: false,
            trench_balk_m: 10.0,
            trench_rows: 2,
            trench_cols: 2,
            trench_prefix: "Tr-".to_owned(),
            contour_file_crs_idx: 0,
            custom_paper_mode: false,
            // target/cpp-ref/src/app/KaControlPointDialog.cpp:16-19,60-71 — id, x, y, z and origin start empty.
            cp_id: String::new(),
            cp_x: String::new(),
            cp_y: String::new(),
            cp_z: String::new(),
            cp_swap_axes: false,
            cp_datum: "세계측지계".to_owned(),
            cp_ellipsoid: "GRS80".to_owned(),
            cp_projection: "TM/UTM-K".to_owned(),
            cp_origin: String::new(),
            cp_accuracy: "1.0".to_owned(),
            cp_pdop: "1.5".to_owned(),
            cp_fix: "RTK".to_owned(),
            control_points_world: Vec::new(),
            survey_area_layer_name: "조사구역".to_owned(),
            survey_area_continue_idx: 0,
            survey_area_color_idx: 1,
            survey_area_width_mm: 1.5,
            line_color_idx: 1,
            line_color_rgb: [0xEA, 0x58, 0x0C],
            line_width_mm: 1.5,
            applied_line_color_rgb: None,
            vector_style: None,
            dem_preset_idx: 0,
            dem_relief_enabled: true,
            dem_exaggeration: 1.0,
            dem_relief_strength_pct: 30,
            // What the dialog says is written when it opens (dem_look.rs).
            dem_status_text: String::new(),
            // KaHeritageBrowser 처음 모습(KaHeritageBrowser.cpp:214-229): 단계 「대기」, 설명·진행 없음, 시·군은 고른 뒤에.
            heritage_sido: String::new(),
            heritage_city: String::new(),
            heritage_nearby: Vec::new(),
            heritage_nearby_note: None,
            heritage_reuse_recent: false,
            heritage_show_details: false,
            heritage_request_log: Vec::new(),
            topo_folder: String::new(),
            topo_scanned: false,
            topo_records: Vec::new(),
            topo_row_checks: Vec::new(),
            topo_row_crs_idx: Vec::new(),
            topo_row_already_loaded: Vec::new(),
            topo_selected_row: 0,
            topo_maps_enabled: true,
            topo_progress_pct: 1.0,
            topo_status_text: String::new(),
            topo_imported_count: 0,
            topo_files_read: 0,
            topo_cache_hits: 0,
            topo_warnings: Vec::new(),
            topo_scan_error: None,
            topo_browser_detail: false,
            topo_browser_stage: 0,
            topo_browser_login_id: String::new(),
            topo_browser_login_pw: String::new(),
            topo_browser_birth_date: String::new(),
            topo_browser_purpose: "고고학 발굴조사 현장 도면 작성 및 지형 확인".to_owned(),
            topo_browser_auto_stopped: false,
            topo_browser_log: vec![
                "도엽 확인 — 현재 조사 주변 1:25,000 DXF 도엽을 고릅니다.".to_owned(),
            ],
            checklist_cache: None,
            checklist_recheck_nonce: 0,
            submit_result_banner: None,
            topo_scan_async: topo_scan_async::TopoScanAsyncState::default(),
            geotiff_export: crate::dialogs_modal::map_geotiff_export::GeoTiffExportState::default(),
            dem_hillshade: crate::dialogs_modal::dlg_dem_hillshade::DemHillshadeState::default(),
            strata3d: crate::gui_tab_terrain3d::strata3d_link::Strata3dUiState::default(),
        }
    }
}

#[cfg(test)]
impl ModalDialogController {
    pub(crate) fn checklist_eval_count(&self) -> usize {
        self.checklist_cache.as_ref().map_or(0, |c| c.eval_count)
    }
}
