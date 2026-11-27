//! 「열기」 — C++ `MainWindow::openProject`(`MainWindowSession.cpp:1634-1650`)와, 작업공간(.qgz·
//! 내장 프로젝트) 없이 조사 데이터만 여는 `openSurveyGpkg` 길(:242-420, `loadSurveyLayers`
//! :762-790). 열기 전 저장 확인은 app_state_save_before.rs, 받은 지도 되살리기는 survey_map_list.rs. 작업공간 복원(2D)은 아직 없다.

use std::path::Path;

use strata_storage::survey_gpkg_read::{read_survey_tables, validate_survey_for_open, SurveyFileTable};
use strata_types::schema::{DomainLayerKey, LegendGroup};

use crate::app_state::{MainTab, StrataAppState};
use crate::left_layer_panel::{LayerTreeEntry, LeftLayerPanel};

impl StrataAppState {
    /// C++ `MainWindowSession.cpp:1634-1650` openProject 의 파일 선택(시작 폴더 없음).
    pub fn open_survey_file_dialog(&mut self) {
        let picked = ::rfd::FileDialog::new()
            .set_title("열기")
            .add_filter("조사", &["gpkg", "qgz", "qgs"])
            .add_filter("GeoPackage", &["gpkg"])
            .add_filter("QGIS", &["qgz", "qgs"])
            .pick_file();
        let Some(path) = picked else {
            // 사용자가 취소했다 — C++ 은 아무 것도 하지 않는다.
            return;
        };
        self.request_open_survey(path);
    }

    /// C++ openSurveyGpkg 의 조사 데이터만 여는 길. 열 수 없으면 알리고 지금 조사는 그대로 둔다(false).
    pub fn open_survey_gpkg(&mut self, path: &Path) -> bool {
        // C++ :1646-1650 — .qgz/.qgs 를 고르면 옆의 같은 이름 .gpkg 를 연다.
        let mut target = path.to_path_buf();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gpkg")) {
            let companion = path.with_extension("gpkg");
            if !companion.exists() {
                self.home_map.draw_guide_message = Some(format!(
                    "「{}」은(는) GeoPackage 조사 파일이 아니고 같은 이름의 .gpkg 도 없습니다.",
                    path.display()
                ));
                return false;
            }
            target = companion;
        }
        // C++ :246-251 — 바꾸기 전에 검사하고, 실패하면 「조사 열기 실패」만 알린다.
        let read = validate_survey_for_open(&target).and_then(|()| {
            let sets = crate::gui_layer_panel::layer_sets::persistence::read(&target)?;
            let tables = read_survey_tables(&target).map_err(|e| e.to_string())?;
            let (tables, buffers) = strata_storage::survey_gpkg_buffers::read_buffers(&target, tables)?;
            let buffers = self.buffers_in_work_crs(buffers)?;
            Ok((tables, buffers, sets))
        });
        let (tables, buffers, sets) = match read {
            Ok(t) => t,
            Err(msg) => {
                self.home_map.draw_guide_message = Some(format!("조사 열기 실패: {msg}"));
                return false;
            }
        };
        // C++ :389 kaSafeClearQgisProject — 이전 조사를 비운다. 작업 좌표계는 바꾸지 않는다(:770).
        let title = target.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.reset_survey_workspace(&title);
        self.layer_sets = sets;
        // C++ 은 이 길에서 상태줄에 아무 말도 띄우지 않는다(빈 글 = 기본 안내도 없음).
        self.home_map.draw_guide_message = Some(String::new());
        // C++ :775 addNonEmptyDomainLayers — 도형이 있는 표만 올린다.
        for t in &tables {
            if !t.layer.features.is_empty() {
                add_saved_layer_on_top(&mut self.left_layers, &t.table, t.layer.features.len());
            }
        }
        self.survey_tables = tables;
        for (meters, ring) in buffers {
            self.install_distance_ring(meters, ring);
        }
        self.left_layers.apply_default_basemaps();
        self.survey_path = Some(target.clone());
        // The received maps and drawing sheets it had when it was saved (survey_map_list.rs, sheet_sidecar.rs).
        self.restore_survey_maps();
        self.restore_survey_sheet_sidecar();
        // The survey area comes into view, as in the C++ open with its workspace (`MainWindowSession.cpp:
        // 186-188` zoomToProjectDataLayers, else all of Korea); owner 2026-11-15: 「모든도면은 조사구역이
        // 중심이되게하라」. The size of the map frame is known at the next map frame: the view is set there.
        self.home_map.zoom_to_korea(self.work_crs);
        self.home_map.korea_view_pending = true;
        self.home_map.survey_view_pending = true;
        // C++ :412-419 rememberSurvey · showMapWorkspace · rememberSurveyDir · markSurveySaved.
        self.remember_survey(&target, &strata_storage::recent_surveys::complete_base_name(&target.to_string_lossy()));
        self.active_tab = MainTab::Map;
        self.remember_survey_dir(&target);
        self.is_dirty = false;
        true
    }
}

impl StrataAppState {
    /// The view of an opened survey, set at the first map frame after the opening: there the size of the
    /// map frame is known.
    pub(crate) fn apply_pending_survey_view(&mut self) {
        if std::mem::take(&mut self.home_map.survey_view_pending) {
            self.zoom_to_project_data_layers();
        }
    }

    /// C++ `zoomToProjectDataLayers` (`BasemapOps.cpp:653-716`): the first survey-area layer that has shapes
    /// (`zoomToLayerMax`), else what the other layers of the survey cover. `false`, and the view as it was,
    /// when the survey has no shape to show.
    pub(crate) fn zoom_to_project_data_layers(&mut self) -> bool {
        let work = self.work_crs;
        let extent = |t: &SurveyFileTable| crate::survey_paint_layers::table_extent_in(t, work);
        let areas: Vec<[f64; 4]> = self.survey_tables.iter().filter(|t| crate::survey_area_setup::is_survey_area_key(&t.table)).filter_map(extent).collect();
        if areas.into_iter().any(|area| self.home_map.zoom_to_layer_max(Some(area), false, work)) {
            return true;
        }
        let all: Vec<[f64; 4]> = self.survey_tables.iter().filter_map(extent).collect();
        self.home_map.zoom_to_data_extents(all.into_iter(), work)
    }
}

/// C++ `LayerOps.cpp:1749-1759` kaSavedGpkgLayerTitle — 범례 이름, 저장 실패 문구에도 쓴다.
pub(crate) fn saved_gpkg_layer_title(table: &str) -> String {
    match table {
        "survey_area" => "조사구역",
        "feature_poly" => "유구 (면)",
        "feature_line" => "유구 (선)",
        "section_line" => "단면선",
        "control_points" => "기준점",
        "artifact_point" => "유물",
        "trial_trench" => "시굴격자",
        crate::app_state::parcel_clipboard::CADASTRAL_COPY_KEY => crate::app_state::parcel_clipboard::CADASTRAL_COPY_TITLE,
        t if t.starts_with("user_poly_") => "면",
        t => t,
    }
    .to_owned()
}

/// C++ `LayerOps.cpp:1885-1913` — 도메인 표는 `ensure_domain_layer` 로, 그 밖의 도형 표는 표 이름
/// 그대로 조사 데이터에 올린다. QGIS 는 새 레이어를 트리 맨 위에 넣으므로(:1727-1738) 범례는
/// 표 순서의 거꾸로 보인다.
fn add_saved_layer_on_top(panel: &mut LeftLayerPanel, table: &str, count: usize) {
    if let Some(key) = DomainLayerKey::from_id(table) {
        panel.ensure_domain_layer(key);
    } else if !panel.entries.iter().any(|e| e.layer_key == table) {
        let is_cadastral_copy = table == crate::app_state::parcel_clipboard::CADASTRAL_COPY_KEY;
        panel.entries.push(LayerTreeEntry {
            layer_key: table.to_owned(),
            label_ko: String::new(),
            group: if is_cadastral_copy { LegendGroup::Cadastral } else { LegendGroup::SurveyData },
            visible: true,
            opacity: 1.0,
            brightness: 0.0,
            read_only: is_cadastral_copy,
            snap_enabled: true,
            feature_count: 0,
        });
    }
    if let Some(i) = panel.entries.iter().position(|e| e.layer_key == table) {
        let mut entry = panel.entries.remove(i);
        entry.label_ko = saved_gpkg_layer_title(table);
        entry.feature_count = count;
        panel.entries.insert(0, entry);
    }
}

#[cfg(test)]
#[path = "gui_tab_home_open_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "gui_tab_home_open_view_tests.rs"]
mod view_tests;
