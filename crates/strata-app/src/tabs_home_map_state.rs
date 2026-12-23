//! `HomeMapTabState` — 홈 지도 탭 상태와 그 조작.
//!
//! `tabs_home_map.rs` 가 300줄 규칙에 맞춰 나눈 파일이다.
//! 옮긴 항목의 이름·시그니처·동작은 그대로다.

use strata_canvas2d::cad_interaction::CadSessionController;
use strata_canvas2d::canvas_painter::MapSceneModel;
use strata_canvas2d::map_tools::MapToolKind;
use strata_canvas2d::viewport::ViewportTransform;
use strata_net::address_search::sido_presets;
use strata_net::tile_fetcher::BasemapSource;

use crate::real_survey::RealSurveyData;

use super::tabs_home_map_undo::{HGIS_BASEMAP_DEFAULT_BRIGHTNESS, HGIS_BASEMAP_DEFAULT_OPACITY};

/// 도형선택 겹친 도형 돌기 — (지난 후보 (표, fid), 고른 차례, 누른 화면 자리).
pub type PickCycle = (Vec<(String, i64)>, usize, [f32; 2]);

/// Highlighted parcel polygon + pin or administrative boundary outline placed by location search
/// (`EPSG:4326`; reprojected and triangulated once per `(rev, work_epsg)` in `gui_tab_map_search_highlight.rs`).
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHighlight {
    pub title: String,
    pub lon: f64,
    pub lat: f64,
    pub ring_wgs84: Vec<[f64; 2]>,
    pub polygons_wgs84: Vec<Vec<Vec<[f64; 2]>>>,
    pub is_parcel: bool,
    pub rev: u64,
}

#[derive(Debug, Clone)]
pub struct HomeMapTabState {
    pub recent_filter: String,
    /// 홈 「인터넷 확인」(KaHomeConnectionCard::checkInternet).
    pub(crate) internet: crate::home_connection_model::InternetCheck,
    pub files_open: bool,
    pub layer_filter: String,
    pub selected_feature_idx: Option<usize>,
    /// 도형선택으로 고른 조사 도형(표 이름, fid) — C++ layer->selectedFeatureIds.
    pub selected_shape: Option<(String, i64)>,
    /// The vertex of the selected shape that was clicked (its handle is red): Delete removes it.
    pub active_vertex: Option<usize>,
    /// The shapes selected with Shift before the last one (`selected_shape`), in the order they were taken.
    pub(crate) also_selected: Vec<(String, i64)>,
    /// What 「폴리곤 묶기」 asks before it merges shapes with differing values.
    pub(crate) merge_ask: Option<String>,
    /// The polygon layer a line is drawn across while 「폴리곤 나누기」 is on (C++ `m_isSplittingPolygon`).
    pub(crate) splitting: Option<String>,
    /// The selection box being drawn in 「도형선택」.
    pub(crate) select_box: Option<crate::gui_tab_map::gui_tab_map_select_box::SelectBox>,
    /// A handle that is held with the mouse, and open flags for CM3 select menu / section split dialog.
    pub(crate) held_vertex: Option<crate::gui_tab_map::gui_tab_map_vertex::HeldVertex>,
    pub(crate) select_menu_open: bool,
    pub(crate) section_split_open: bool,
    /// A legend row was clicked after the map (Qt: the layer tree has the keyboard focus): Delete is the legend's.
    pub legend_focus: bool,
    /// The row of the legend that is held with the mouse (drag and drop of the layer list).
    pub(crate) legend_drag: Option<crate::app_state_layer_remove::order::LegendDrag>,
    /// 방금 그린 면(표 이름, fid) — C++ m_lastDrawnLayer·m_lastDrawnFid(「가까운 선에 붙이기」가 고른 것이 없을 때 쓴다).
    pub last_drawn_shape: Option<(String, i64)>,
    /// 도형선택 겹친 도형 돌기 — (지난 후보, 고른 차례, 누른 화면 자리)(m_lastPickCandidates·Index·Pos).
    pub pick_cycle: Option<PickCycle>,
    /// 열려 있는 「조사구역 그리기 설정」 창의 값(없으면 창이 닫혀 있다).
    pub(crate) survey_area_setup: Option<crate::survey_area_setup::SurveyAreaSetup>,
    /// 열려 있는 「이름·번호」 창(그린 도형 하나의 값).
    pub(crate) feature_form: Option<crate::feature_form_state::FeatureForm>,
    /// 지도 우클릭 메뉴를 연 자리의 조사 도형(표, fid) — 「이 도형 기록 입력」.
    pub(crate) menu_hit: Option<(String, i64)>,
    /// 오른쪽 카드가 보이는 도형, 적는 중인 글(칸 → 글), 마지막으로 못 바꾼 이유.
    pub(crate) card: Option<crate::app_state_feature_card::CardTarget>,
    pub(crate) card_drafts: std::collections::BTreeMap<String, String>,
    pub(crate) card_failure: Option<String>,
    /// 카드가 마지막으로 본 지도 도구(바뀌면 고른 것을 다시 읽는다).
    pub(crate) card_tool: Option<strata_canvas2d::map_tools::MapToolKind>,
    /// 레이어 메뉴의 열린 하위 메뉴(겹마다 줄 번호), 우클릭한 묶음 머리(레이어 아닌 줄).
    pub(crate) layer_menu_path: Vec<usize>,
    pub(crate) layer_menu_group: Option<strata_types::schema::LegendGroup>,
    /// 열린 「이름 바꾸기」 창.
    pub(crate) rename_layer: Option<crate::app_state_layer_menu::RenameLayer>,
    /// 목록 줄 두 번 클릭으로 그 자리에서 고치는 이름(layer_key, 글, 첫 프레임).
    pub(crate) inline_rename: Option<(String, String, bool)>,
    /// 홈 방문마다 한 번 센다(probeSurveyFacts), 홈 목록 조사들의 사실(경로 → Facts).
    pub(crate) facts_probed: bool,
    pub(crate) home_facts: std::collections::HashMap<String, strata_storage::survey_facts::Facts>,
    /// 열려 있는 「도형 속성」 창.
    pub(crate) feature_record: Option<crate::feature_record::FeatureRecordForm>,
    /// 「겹친 곳 지우기 / 그대로 두기」 after a sketch (`MainWindowErase.cpp:136-141`).
    pub(crate) drawn_erase: Option<crate::app_state::drawn_erase::DrawnErase>,
    pub grid_enabled: bool,
    pub cursor_world_xy: [f64; 2],
    /// 마우스가 지도 칸 위에 한 번이라도 왔는가 — 그 전에는 상태줄 좌표가 「X —    Y —」(KaStatusBar.cpp:173-175).
    pub cursor_seen: bool,
    pub viewport: ViewportTransform,
    /// 다음 지도 화면에서 한반도 전체 보기를 한 번 다시 맞출지(지도 칸 크기가 그때 정해진다).
    pub korea_view_pending: bool,
    /// While the painters of the map paint the map frame of a sheet: how many times the screen shows the
    /// paper enlarged. `None` on the map.
    pub sheet_zoom: Option<f32>,
    /// A survey was opened: its shapes come into view once the size of the map frame is known.
    pub survey_view_pending: bool,
    /// QGIS 지도 범위 이력(「이전·다음 지도 범위」).
    pub(crate) extent_history: crate::extent_history::ExtentHistory,
    pub draw_guide_message: Option<String>,
    pub scene: MapSceneModel,
    pub selected_sido_idx: usize,
    pub cad: CadSessionController,
    /// Active live snap hit (capture or measure) — `None` on miss or snap disabled.
    pub(crate) snap_hit: Option<crate::gui_tab_map::map_snap::MapSnapHit>,
    /// Copied cadastral parcels for Ctrl+C / Ctrl+V (`KaParcelCopyKeys.cpp`).
    pub(crate) parcel_clipboard: Vec<crate::app_state::parcel_clipboard::CopiedParcel>,
    pub(crate) parcel_copy_held: bool,
    pub(crate) parcel_paste_held: bool,
    pub active_basemap: BasemapSource,
    pub basemap_opacity: f32,
    pub basemap_brightness: f32,
    pub real_survey: RealSurveyData,
    /// 실제로 받은 DEM 표고 격자(없으면 「지형 음영」을 그리지 않는다).
    /// C++ 은 QgsRasterLayer 가 있을 때만 지형 음영 레이어를 만든다
    /// (LayerOps::addElevationHillshadeMap). 값은 (변환, 표고 배열) 쌍이다.
    pub dem_grid: Option<(
        strata_geo::grid_transform::GridTransform,
        Vec<f64>,
    )>,
    /// Real Terrain 3D session, cached render texture, and background worker state (`gui_tab_terrain3d_view.rs`).
    pub(crate) terrain3d: crate::gui_tab_terrain3d::Terrain3dSessionState,
    /// Temporary parcel highlight + pin from accurate address/jibun search (cleared on Escape).
    pub search_highlight: Option<SearchHighlight>,
    /// Last chosen VWorld cadastral zoom per slot `[Map, Drawing]` for N-S pan hysteresis.
    pub(crate) last_cadastral_z: [Option<u8>; 2],
}

impl Default for HomeMapTabState {
    fn default() -> Self {
        // 시작에는 조사 자료가 없다(C++ 은 홈 화면만 띄운다). 열기·새 조사가 같은 빈 상태로 비운다.
        let real_survey = RealSurveyData::new_empty_survey();
        // 처음 지도 가운데는 한반도 범위 가운데(C++ 은 한반도 범위로 연다) — 경주 기본점이 아니다.
        let center = super::tabs_home_map_korea::korea_fill_extent(strata_types::crs::WorkCrs::Epsg5187)
            .map_or([0.0, 0.0], |e| [(e[0] + e[2]) * 0.5, (e[1] + e[3]) * 0.5]);
        Self {
            recent_filter: String::new(),
            internet: crate::home_connection_model::InternetCheck::NotChecked,
            files_open: true,
            layer_filter: String::new(),
            selected_feature_idx: None,
            selected_shape: None,
            active_vertex: None,
            also_selected: Vec::new(),
            merge_ask: None,
            splitting: None,
            select_box: None,
            held_vertex: None,
            select_menu_open: false,
            section_split_open: false,
            legend_focus: false,
            legend_drag: None,
            last_drawn_shape: None,
            pick_cycle: None,
            survey_area_setup: None,
            feature_form: None,
            feature_record: None,
            drawn_erase: None,
            menu_hit: None,
            card: None,
            card_drafts: std::collections::BTreeMap::new(),
            card_failure: None,
            card_tool: None,
            layer_menu_path: Vec::new(),
            layer_menu_group: None,
            rename_layer: None,
            inline_rename: None,
            facts_probed: false,
            home_facts: std::collections::HashMap::new(),
            grid_enabled: false,
            cursor_world_xy: center,
            cursor_seen: false,
            viewport: ViewportTransform::new(center, 2.55, [1060.0, 680.0]),
            korea_view_pending: false,
            sheet_zoom: None,
            survey_view_pending: false,
            extent_history: crate::extent_history::ExtentHistory::default(),
            draw_guide_message: None,
            scene: MapSceneModel::default(),
            selected_sido_idx: 0,
            cad: CadSessionController::default(),
            snap_hit: None,
            parcel_clipboard: Vec::new(),
            parcel_copy_held: false,
            parcel_paste_held: false,
            active_basemap: BasemapSource::VworldSatellite,
            basemap_opacity: HGIS_BASEMAP_DEFAULT_OPACITY,
            basemap_brightness: HGIS_BASEMAP_DEFAULT_BRIGHTNESS,
            real_survey,
            dem_grid: None,
            terrain3d: crate::gui_tab_terrain3d::Terrain3dSessionState::default(),
            search_highlight: None,
            last_cadastral_z: [None, None],
        }
    }
}

impl HomeMapTabState {
    /// C++ `MapCanvasOverlay::setBasemapOpacity` — 배경지도 투명도 `[0.0, 1.0]` 클램핑 1:1
    pub fn set_basemap_opacity(&mut self, opacity: f32) {
        self.basemap_opacity = opacity.clamp(0.0, 1.0);
    }

    /// C++ `MapCanvasOverlay::setBasemapBrightness` — 배경지도 밝기 `[-1.0, 1.0]` 클램핑 1:1
    pub fn set_basemap_brightness(&mut self, brightness: f32) {
        self.basemap_brightness = brightness.clamp(-1.0, 1.0);
    }

    /// C++ `MapCanvasOverlay::syncUndoRedoPills` — 실행취소/다시실행 스택 상태에 따른 알약 버튼 활성화 여부 1:1
    #[must_use]
    pub const fn sync_undo_redo_pills(undo_count: usize, redo_count: usize) -> (bool, bool) {
        (undo_count > 0, redo_count > 0)
    }
    pub fn update_guide_for_tool(&mut self, tool: MapToolKind) {
        let hint = tool.guide_hint_ko();
        if hint.is_empty() {
            self.draw_guide_message = None;
        } else {
            self.draw_guide_message = Some(hint.to_owned());
        }
    }

    pub fn jump_to_sido(&mut self, idx: usize) {
        let presets = sido_presets();
        if let Some(p) = presets.get(idx) {
            self.selected_sido_idx = idx;
            self.viewport.center_xy = p.center_5187;
        }
    }

    #[must_use]
    pub fn snap_reference_rings(&self, around_xy: [f64; 2], radius_m: f64) -> Vec<Vec<[f64; 2]>> {
        let r_sq = radius_m * radius_m;
        let near = |ring: &[[f64; 2]]| {
            ring.iter().any(|pt| {
                let dx = pt[0] - around_xy[0];
                let dy = pt[1] - around_xy[1];
                dx * dx + dy * dy <= r_sq
            })
        };
        let mut out = Vec::new();
        for p in &self.real_survey.cadastral_parcels {
            if near(&p.ring) {
                out.push(p.ring.clone());
            }
        }
        for h in &self.real_survey.heritage_polys {
            if near(&h.ring) {
                out.push(h.ring.clone());
            }
        }
        out
    }

    pub fn update_cursor_snap_preview(&mut self) {
        let refs = self.snap_reference_rings(self.cursor_world_xy, 220.0);
        let mupp = self.viewport.meters_per_pixel;
        self.cad
            .update_cursor_preview(self.cursor_world_xy, &self.scene, &refs, mupp);
    }

    pub fn on_canvas_left_click(&mut self, world_xy: [f64; 2], tool: MapToolKind) {
        self.on_canvas_left_click_on_layer(world_xy, tool, None);
    }

    /// `KaSnapSettingsWidget.cpp:24-27` — 「현재 레이어」를 고르면 `current_layer_key` 도형에만 붙는다
    pub fn on_canvas_left_click_on_layer(
        &mut self,
        world_xy: [f64; 2],
        tool: MapToolKind,
        current_layer_key: Option<&str>,
    ) {
        let refs = self.snap_reference_rings(world_xy, 300.0);
        let mupp = self.viewport.meters_per_pixel;
        self.cad.on_left_click_with_refs_and_layer(
            world_xy,
            tool,
            &mut self.scene,
            &refs,
            mupp,
            current_layer_key,
        );
    }

}
