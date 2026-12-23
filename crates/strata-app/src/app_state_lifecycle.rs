//! 시작 상태·스튜디오 탭 열고 닫기·도구 전환·스모크 요약.
//!
//! `app_state.rs` 가 300줄 규칙에 맞춰 나눈 파일이다. 옮긴 메서드는 그대로다.
//! 같은 타입에 여러 파일의 `impl` 을 두는 것은 Rust 가 허용한다.

use strata_canvas2d::map_tools::MapToolKind;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;
use strata_types::theme_tokens::{AppThemeKind, DisplayOptions, ThemeTokens};

use super::app_state_types::MainTab;
use crate::app_state::StrataAppState;
use crate::dialogs_account::AccountDialogState;
use crate::dialogs_modal::ModalDialogController;
use crate::left_layer_panel::LeftLayerPanel;
use crate::ribbon::{KaBeginnerRibbon, RibbonCategory};
use crate::right_inspector::RightInspectorState;
use crate::tab_drawing::DrawingTabState;
use crate::tabs_home_map::HomeMapTabState;

impl StrataAppState {
    #[must_use]
    pub fn new_startup() -> Self {
        let accounts = AccountDialogState::probe_user_accounts();
        let (basemap_fetch, cadastral_fetch) = crate::basemap_cadastral_jobs::shared_tile_fetchers();
        let default_opts = DisplayOptions { paper_look: true, ..DisplayOptions::default() };
        let mut app = Self {
            explorer: crate::gui_tab_home::explorer::ExplorerState::default(),
            printing: crate::dlg_drawing_print::print_state::PrintTabState::default(),
            layer_sets: crate::gui_layer_panel::layer_sets::LayerSetState::default(),
            active_tab: MainTab::Home,
            last_active_tab: MainTab::Home,
            open_studio_tabs: Vec::new(),
            scale_menu_open: false,
            map_rendering_enabled: true,
            scale_input_buf: String::new(),
            map_context_menu_open: false,
            map_context_menu_pos: [0.0, 0.0],
            map_context_menu_world: [0.0, 0.0],
            layer_context_menu_open: false,
            layer_context_menu_pos: [0.0, 0.0],
            layer_context_menu_key: None,
            close_prompt_open: false,
            save_before: None,
            closing_unsaved: false,
            cad_import_path: String::new(),
            status_bar_hint: String::new(),
            align: crate::gui_ribbon_bar::AlignSessionState::default(),
            theme_menu_open: false,
            large_font_mode: false,
            display_options: default_opts,
            work_crs: WorkCrs::Epsg5187,
            theme: ThemeTokens::for_options(&default_opts),
            theme_dirty: true,
            survey_path: None,
            survey_tables: Vec::new(),
            settings_ini: None,
            opacity_rail_ini: [None, None],
            recent_surveys: Vec::new(),
            edit_layer_key: None,
            draw_sketch: crate::draw_sketch::DrawSketch::default(),
            undo_tables: Vec::new(),
            redo_tables: Vec::new(),
            map_menu_sub_open: false,
            paper_look: true,
            project_title: "새 고고학 지표·시굴조사".to_owned(),
            last_window_title: String::new(),
            is_dirty: false,
            startup_window_fitted: false,
            snap: None,
            basemap_textures: crate::basemap_paint::TileTextureCache::default(),
            ref_circle: crate::ref_tile_layers::RefCircleCache::default(),
            ref_vectors: crate::ref_vector::RefVectorLayers::default(),
            pictures: crate::app_state::picture_layers::PictureLayers::default(),
            ref_maps: crate::ref_vector::map::run::RefMapJobs::default(),
            dem_landform: crate::ref_vector::map::dem_landform::DemLandformJobs::default(),
            cadastral: crate::ref_vector::cadastral::CadastralJobs::default(),
            basemap_tiles_painted: 0,
            cadastral_cells: crate::basemap_paint::CadastralCellCache::default(),
            cadastral_fetch,
            basemap_fetch,
            vworld_api_key: crate::basemap_cadastral_jobs::CachedApiKey::default(),
            download_jobs: crate::download_jobs::DownloadJobList::default(),
            topo: crate::topo_download::TopoDownload::default(),
            dem: crate::topo_download::TopoDownload::default(),
            dem_look: crate::topo_download::dem::look::DemLook::default(),
            dem_follow: crate::topo_download::dem::look::DemFollow::default(),
            dem_zoom_wanted: false,
            sheet_numbers: crate::sheet_numbers::SheetNumbers::default(),
            heritage: crate::heritage_run::HeritageRun::default(),
            heritage_run_requested: false,
            history_gis_key: String::new(),
            history_gis_key_reader: strata_secrets::vworld::VworldSettings::load_history_gis_api_key,
            active_tool: MapToolKind::Pan,
            ribbon: KaBeginnerRibbon::default(),
            left_layers: LeftLayerPanel::new_empty(),
            right_inspector: RightInspectorState::new_default(),
            home_map: HomeMapTabState::default(),
            terrain3d_z_exaggeration: 2.0,
            drawing: DrawingTabState::default(),
            accounts,
            modals: ModalDialogController::default(),
            field_error: None,
            // KaShellStartup.cpp:53-54 — the log folder is set once, from KaSessionLog::dir.
            log_folder: super::user_error::session_log_dir().to_string_lossy().into_owned(),
            log_opener_records: None,
            field_action_chosen: false,
            submit_phase: None,
            submit_parent_override: None,
            convert_5179_target_override: None,
            trench_place_job: None,
            feature_bbox_cache: crate::app_state::feature_bbox::FeatureBboxCache::default(),
        };
        // C++ `MainWindow.cpp:1493-1507` ensureStartupViewReady — 지도 탭을 처음 볼 때 한반도 전체.
        crate::gui_theme_fonts::ui_colors::set_active_theme(app.display_options.app_theme);
        app.home_map.zoom_to_korea(app.work_crs);
        app.home_map.korea_view_pending = true;
        app
    }

    /// Switches the active workspace theme (Dark Ash-Gold, White Studio, or Gray Studio) and syncs tokens.
    pub(crate) fn set_app_theme(&mut self, kind: AppThemeKind) {
        self.display_options.app_theme = kind;
        self.theme = ThemeTokens::for_options(&self.display_options);
        self.theme_dirty = true;
        crate::gui_theme_fonts::ui_colors::set_active_theme(kind);
    }

    /// Reads `strata-rust.ini` once at startup (skipped in `--snap` or when no settings folder is attached).
    pub(crate) fn load_rust_startup_settings(&mut self) {
        if self.snap.is_some() {
            return;
        }
        if let Some(rust_ini) = self.settings_ini.as_deref().and_then(crate::user_settings::rust_settings_ini_from_shared) {
            self.display_options.sound_level = crate::rust_settings::load_sound_level(&rust_ini);
            let theme_kind = crate::rust_settings::load_app_theme(&rust_ini);
            self.set_app_theme(theme_kind);
            self.ref_maps.soil_library_dir = crate::rust_settings::load_soil_library_dir(&rust_ini);
        }
    }

    /// `MainWindowExport.cpp:252` — 도면 화면을 처음 열 때 상태줄에 남기는 C++ 원문.
    pub const DRAWING_STUDIO_WELCOME: &'static str = "도면 화면입니다. 좌표점은 용지 아래 아이콘으로 찍습니다.";

    /// C++ `MainWindowChrome::openDrawingStudio` 등 스튜디오 탭 열기 생명주기 1:1
    pub fn open_studio_tab(&mut self, tab: MainTab) {
        if tab == MainTab::Print {
            self.printing.ensure_catalog();
            self.prepare_print_tab_open();
        }
        if matches!(tab, MainTab::Drawing | MainTab::Print | MainTab::Terrain3d) && !self.open_studio_tabs.contains(&tab) {
            self.open_studio_tabs.push(tab);
        }
        self.switch_active_tab(tab);
    }

    /// C++ `MainWindowChrome::closeViewTab` 스튜디오 탭 `×` 닫기 및 메인 지도 복귀 1:1
    pub fn close_studio_tab(&mut self, tab: MainTab) {
        self.open_studio_tabs.retain(|&t| t != tab);
        if self.active_tab == tab {
            self.switch_active_tab(MainTab::Map);
        }
    }

    /// C++ `MainWindowSession.cpp:1327-1335` refreshWindowTitle + `KaSurveyBadge.cpp:40-44`
    /// windowTitleFor — 「<조사 파일 이름>[ *] - Strata」, 조사가 없으면 「Strata[ *]」.
    #[must_use]
    pub fn window_title(&self) -> String {
        let star = if self.is_dirty { " *" } else { "" };
        let name = self.survey_path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().trim().to_owned()).unwrap_or_default();
        if name.is_empty() {
            format!("Strata{star}")
        } else {
            format!("{name}{star} - Strata")
        }
    }

    pub fn trigger_map_ribbon_tool(&mut self, tool: MapToolKind) {
        if KaBeginnerRibbon::is_map_only_tool(tool) && self.active_tab != MainTab::Map {
            self.switch_active_tab(MainTab::Map);
        }
        self.active_tool = tool;
        self.home_map.update_guide_for_tool(tool);
        // 그릴 대상을 고르지 않고 켠 그리기 도구는 앞서 고른 레이어에 넣지 않는다(대상은 그리기 줄에서 고른다).
        if matches!(tool, MapToolKind::DrawPolygon | MapToolKind::DrawLine | MapToolKind::PlacePoint) {
            self.edit_layer_key = None;
            self.draw_sketch = crate::draw_sketch::DrawSketch::default();
        }
        if matches!(tool, MapToolKind::DrawPolygon | MapToolKind::DrawLine | MapToolKind::PlacePoint) {
            self.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
            self.ribbon.active_category = RibbonCategory::Survey;
        }
    }

    #[must_use]
    pub fn smoke_summary(&self) -> String {
        let tab_names: Vec<&str> = MainTab::all().iter().map(|t| t.label_ko()).collect();
        format!(
            "SMOKE_OK title=\"{}\" start_tab=\"{}\" tabs=[{}] crs={} paper_look={}",
            self.window_title(),
            self.active_tab.label_ko(),
            tab_names.join(","),
            self.work_crs.auth_id(),
            self.paper_look
        )
    }
}
