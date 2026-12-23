//! `app_state` 는 실행 상태(`StrataAppState`)와 그 조작의 재수출 창구다.
//!
//! 원래 682줄 한 파일이던 것을 300줄 규칙(마스터플랜 Chapter 07)에 맞춰 나눴다.
//! 기존 `crate::app_state::<이름>` 경로는 그대로 동작한다.
//!
//! `StrataAppState` **구조체 정의는 이 파일에 그대로 남긴다** — 여러 파일이
//! `crate::app_state::StrataAppState` 를 가져다 쓴다. `impl` 블록만 주제별 파일로 나눴다
//! (Rust 는 같은 타입에 여러 파일의 `impl` 을 허용한다).

use strata_canvas2d::map_tools::MapToolKind;
use strata_types::crs::WorkCrs;
use strata_types::theme_tokens::{DisplayOptions, ThemeTokens};

use crate::dialogs_account::AccountDialogState;
use crate::dialogs_modal::ModalDialogController;
use crate::left_layer_panel::LeftLayerPanel;
use crate::ribbon::KaBeginnerRibbon;
use crate::right_inspector::RightInspectorState;
use crate::tab_drawing::DrawingTabState;
use crate::tabs_home_map::HomeMapTabState;

#[path = "app_state_lifecycle.rs"]
mod app_state_lifecycle;
#[path = "app_state_projects.rs"]
mod app_state_projects;
#[path = "app_state_draw_entry.rs"]
mod app_state_draw_entry;
#[path = "app_state_draw_commit.rs"]
mod app_state_draw_commit;
#[path = "app_state_draw_row.rs"]
mod app_state_draw_row;
#[path = "app_state_popup_input.rs"]
mod app_state_popup_input;
#[path = "app_state_buffer.rs"]
mod app_state_buffer;
#[path = "app_state_buffer_save.rs"]
mod app_state_buffer_save;
#[path = "app_state_erase.rs"]
mod app_state_erase;
#[path = "app_state_merge.rs"]
mod app_state_merge;
#[path = "app_state_split.rs"]
mod app_state_split;
#[path = "app_state_save_before.rs"]
pub(crate) mod app_state_save_before;
#[path = "survey_map_list.rs"]
pub(crate) mod survey_map_list;
#[path = "user_files.rs"]
pub(crate) mod user_files;
#[path = "feature_bbox.rs"]
pub(crate) mod feature_bbox;
#[path = "picture_layers.rs"]
pub(crate) mod picture_layers;
#[path = "app_state_snap_lines.rs"]
mod app_state_snap_lines;
#[path = "vertex_edit_geom.rs"]
pub(crate) mod vertex_edit_geom;
#[path = "app_state_vertex_edit.rs"]
pub(crate) mod vertex_edit;
#[path = "app_state_recent.rs"]
mod app_state_recent;
#[path = "app_state_status_bar.rs"]
mod app_state_status_bar;
#[path = "app_state_types.rs"]
mod app_state_types;
#[path = "user_error.rs"]
pub(crate) mod user_error;
#[path = "dlg_user_error.rs"]
mod dlg_user_error;
#[path = "drawn_erase.rs"]
pub(crate) mod drawn_erase;
#[path = "shapefile_encoding.rs"]
mod shapefile_encoding;
#[path = "parcel_clipboard.rs"]
pub(crate) mod parcel_clipboard;
#[path = "parcel_copy_keys.rs"]
pub(crate) mod parcel_copy_keys;

pub use app_state_types::*;

#[derive(Debug, Clone)]
pub struct StrataAppState {
    pub(crate) explorer: crate::gui_tab_home::explorer::ExplorerState,
    pub(crate) printing: crate::dlg_drawing_print::print_state::PrintTabState,
    pub(crate) layer_sets: crate::gui_layer_panel::layer_sets::LayerSetState,
    pub active_tab: MainTab,
    /// Previous `active_tab` observed by `gui_shell_tabs::reconcile_active_tab_transition`
    /// (`target/cpp-ref/src/app/MainWindow.cpp:1080-1122`).
    pub(crate) last_active_tab: MainTab,
    pub open_studio_tabs: Vec<MainTab>,
    pub scale_menu_open: bool,
    // D12 KaStatusBar.cpp:121-136,77-98 — 지도갱신 토글과 축척 직접 입력칸
    pub map_rendering_enabled: bool,
    pub scale_input_buf: String,
    // MainWindowContextMenus.cpp:112-161 — 지도 캔버스 우클릭 메뉴
    pub map_context_menu_open: bool,
    pub map_context_menu_pos: [f32; 2],
    /// 메뉴를 연 지도 좌표 (N, E)
    pub map_context_menu_world: [f64; 2],
    // MainWindowContextMenus.cpp:176-448 — 왼쪽 레이어 트리 우클릭 메뉴
    pub layer_context_menu_open: bool,
    pub layer_context_menu_pos: [f32; 2],
    pub layer_context_menu_key: Option<String>,
    /// 라벨 하위 메뉴 펼침 상태 (라벨·명칭 속성 / 투명도 / 깨진 한글)
    // MainWindowFiles.cpp:259-289 — 파일 끌어 놓기
    /// 종료 확인 (KaClosePrompt.cpp)
    pub close_prompt_open: bool,
    /// What waits for the answer to 「저장할까요?」 before unsaved work is left (새 조사, 열기).
    pub(crate) save_before: Option<app_state_save_before::SaveBefore>,
    /// The user chose 「저장하지 않고 끝내기」: the window closes with its unsaved edits.
    pub(crate) closing_unsaved: bool,
    /// KaCadImportNotice.cpp — 끌어 놓은 CAD 도면 경로
    pub cad_import_path: String,
    /// `KaStatusBar::showMessage` 대응 — 맞추기 같은 긴 작업의 결과를 상태줄에 남긴다
    pub status_bar_hint: String,
    /// `MainWindowAlign.cpp` — 정합(맞추기) 세션. `m_alignTool` + `m_alignApplied` 1:1
    pub align: crate::gui_ribbon_bar::AlignSessionState,
    pub theme_menu_open: bool,
    pub large_font_mode: bool,
    pub display_options: DisplayOptions,
    pub work_crs: WorkCrs,
    pub theme: ThemeTokens,
    /// C++ `KaThemeOptions.cpp` — 테마·고대비가 바뀌면 다음 프레임에 스타일을 다시 적용한다
    pub theme_dirty: bool,
    /// C++ `MainWindow::m_surveyPath` — 지금 열려 있는 조사 파일(.gpkg) 경로
    pub survey_path: Option<std::path::PathBuf>,
    /// 열린 조사 파일의 도형 표(gpkg_contents 순서)와 도형 — C++ 은 QGIS 레이어가 들고 있다.
    pub survey_tables: Vec<strata_storage::survey_gpkg_read::SurveyFileTable>,
    /// C++ `RecentSurveys::userSettings()` 의 ini 파일. `new_startup` 은 비워 두고(시험이 사용자 ini 를
    /// 읽고 쓰지 않게) 실행 파일만 `attach_user_settings` 로 붙인다.
    pub settings_ini: Option<std::path::PathBuf>,
    /// Points last read from `ui/opacityRail/map` and `ui/opacityRail/drawing` (`KaLayerOpacityRail.cpp:13-15`).
    pub(crate) opacity_rail_ini: [Option<(i32, i32)>; 2],
    /// 홈 「최근 조사」 목록 — C++ `KaStartPage::reload` 의 `RecentSurveys::loadAll`.
    pub recent_surveys: Vec<strata_storage::recent_surveys::RecentSurvey>,
    /// C++ `m_editLayer` — 그리기 입구가 정한 대상 표.
    pub edit_layer_key: Option<String>,
    /// C++ `KaCaptureMapTool::m_points` — 그리던 면.
    pub(crate) draw_sketch: crate::draw_sketch::DrawSketch,
    /// 되돌리기·다시 실행 차례(표 이름, 최근 것이 끝) — C++ newestUndoLayer·newestRedoLayer.
    pub(crate) undo_tables: Vec<crate::app_state_layer_remove::UndoStep>,
    pub(crate) redo_tables: Vec<Vec<String>>,
    /// 지도 우클릭 메뉴의 「조사 도형 그리기」 하위 메뉴가 펼쳐져 있는가.
    pub map_menu_sub_open: bool,
    pub paper_look: bool,
    pub project_title: String,
    /// Last title sent via `ViewportCommand::Title`, avoiding per-frame `SetWindowTextW`.
    pub(crate) last_window_title: String,
    pub is_dirty: bool,
    /// 첫 프레임에 창 크기를 모니터 작업영역 안으로 맞췄는지.
    /// 200% 배율 화면에서 eframe 이 inner_size 를 물리 픽셀로 잡아 창이 화면을
    /// 넘는 문제를 막는다(`gui_shell::update` 참조).
    pub startup_window_fitted: bool,
    /// --snap 검증 모드 상태(없으면 None). 실행 중에는 항상 None.
    pub snap: Option<crate::snap_shot::SnapRequest>,
    /// 배경지도 타일 텍스처 캐시(종류·줌·x·y).
    pub basemap_textures: crate::basemap_paint::TileTextureCache,
    /// Centre of the circle of the reference tile layers, kept between frames (`ref_tile_layers.rs`).
    pub(crate) ref_circle: crate::ref_tile_layers::RefCircleCache,
    /// Downloaded reference maps kept as tables in the survey folder (`ref_vector.rs`).
    pub(crate) ref_vectors: crate::ref_vector::RefVectorLayers,
    /// Pictures of the user on the map (`picture_layers.rs`).
    pub(crate) pictures: picture_layers::PictureLayers,
    /// Reference maps being fetched by a ribbon button (`ref_map.rs`).
    pub(crate) ref_maps: crate::ref_vector::map::run::RefMapJobs,
    pub(crate) dem_landform: crate::ref_vector::map::dem_landform::DemLandformJobs,
    /// The digital cadastral map being received by the 지적 button (`cadastral_run.rs`).
    pub(crate) cadastral: crate::ref_vector::cadastral::CadastralJobs,
    /// 마지막 프레임에 칠한 타일 수(진단·시험용).
    pub basemap_tiles_painted: usize,
    /// 연속지적도 z/x/y 타일별 텍스처(위성 타일과 같은 격자).
    pub cadastral_cells: crate::basemap_paint::CadastralCellCache,
    /// 연속지적도 타일을 뒤에서 받는 작업(화면을 멈추지 않는다).
    pub cadastral_fetch: crate::basemap_cadastral_jobs::CadastralFetcher,
    /// Background satellite/base XYZ tile fetcher (`target/cpp-ref/src/app/MainWindow.cpp:526`).
    pub basemap_fetch: crate::basemap_cadastral_jobs::BasemapFetcher,
    /// Cached VWorld API key refreshed at most every 2 seconds across both tile paths.
    pub(crate) vworld_api_key: crate::basemap_cadastral_jobs::CachedApiKey,
    // Running, queued, recovering, and stopped downloads (`docs/RUST_PLAN.md` §2.8).
    pub download_jobs: crate::download_jobs::DownloadJobList,
    /// The run of the 「수치지형」 button (`topo_download`).
    pub(crate) topo: crate::topo_download::TopoDownload,
    /// The run of the 「DEM」 button (the same hidden order for the portal's public DEM).
    pub(crate) dem: crate::topo_download::TopoDownload,
    /// How the DEM of the open survey is shown (「DEM 표현」), and what following the view remembers.
    pub(crate) dem_look: crate::topo_download::dem::look::DemLook,
    pub(crate) dem_follow: crate::topo_download::dem::look::DemFollow,
    /// A DEM file was imported: once it is read the map goes to it, if it is a small one (dem_import.rs).
    pub(crate) dem_zoom_wanted: bool,
    /// The numbers of the heritage sites on the sheet (`sheet_numbers.rs`).
    pub(crate) sheet_numbers: crate::sheet_numbers::SheetNumbers,
    /// The run of the 「유산」 button (`heritage_run.rs`).
    pub(crate) heritage: crate::heritage_run::HeritageRun,
    /// A 「받기」 press asked for a run; it starts on the next frame, where the window handle
    /// exists (`KaHeritageBrowser.cpp:596-600` starts the session there).
    pub(crate) heritage_run_requested: bool,
    /// The history-GIS key the tiles of the 1919 map are asked for with (ref_tile_history.rs); never shown.
    pub(crate) history_gis_key: String,
    pub(crate) history_gis_key_reader: fn() -> String,
    pub active_tool: MapToolKind,
    pub ribbon: KaBeginnerRibbon,
    pub left_layers: LeftLayerPanel,
    pub right_inspector: RightInspectorState,
    pub home_map: HomeMapTabState,
    /// Height exaggeration factor for Terrain 3D (`KaTerrain3dStudio.cpp:111-119`, default `2.0`).
    pub terrain3d_z_exaggeration: f32,
    pub drawing: DrawingTabState,
    pub accounts: AccountDialogState,
    pub modals: ModalDialogController,
    /// The field error window (`KaUserError`). `None` when it is closed.
    pub(crate) field_error: Option<user_error::FieldError>,
    /// `KaUserError::logFolder` — empty hides 「로그 폴더 열기」.
    pub(crate) log_folder: String,
    /// `Some` records the folder instead of opening a window (`setFolderOpener`).
    pub(crate) log_opener_records: Option<Vec<String>>,
    /// The action button was the one that closed the window (`Result::ActionChosen`).
    pub(crate) field_action_chosen: bool,
    /// `KaSubmitFlow.cpp:81` — the question before the folder dialog. `None` while the button is idle.
    pub(crate) submit_phase: Option<crate::submit_package_run::SubmitPhase>,
    /// Tests choose the folder. The product path uses the folder dialog (`KaSubmitFlow.cpp:126`).
    pub(crate) submit_parent_override: Option<std::path::PathBuf>,
    /// Tests choose the save path for 「레이어 5179 변환…」 (`MainWindowExport.cpp:113`).
    pub(crate) convert_5179_target_override: Option<std::path::PathBuf>,
    /// Background 「구역에 깔기」 search (`KaTrenchDialogPlan.cpp:121`).
    pub(crate) trench_place_job: Option<crate::trench_place::TrenchPlaceJob>,
    /// Per-table feature bbox cache keyed by `FeatureSnapshot` revision (PERF-16(1)).
    pub(crate) feature_bbox_cache: feature_bbox::FeatureBboxCache,
}

#[cfg(test)]
#[path = "app_state_save_tests.rs"]
mod save_tests;

#[cfg(test)]
#[path = "app_state_tests.rs"]
mod tests;
