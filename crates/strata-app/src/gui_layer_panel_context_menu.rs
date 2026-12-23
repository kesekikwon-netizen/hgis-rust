//! 왼쪽 레이어 목록 우클릭 메뉴 — C++ `MainWindow::showLayerTreeContextMenu`(MainWindowContextMenus.cpp:176-448). 줄은
//! layer_menu_model(가지·줄·구분선·하위 메뉴·체크·흐림), 그리기는 menu_popup. 줄을 누르면 그 레이어를 현재로 한 뒤 한다(:240-247).
//! 창(모달)이 열려 있으면 열지 않는다.

use eframe::egui;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::layer_menu_model::{blank_menu_entries, layer_menu_entries, LayerMenuKind};
use crate::menu_popup::{show_menu, MenuPick};

#[path = "layer_menu_attrs.rs"]
mod attrs;
#[path = "layer_menu_clear.rs"]
mod clear;
#[path = "layer_menu_export5179.rs"]
pub(crate) mod export5179;
#[path = "layer_menu_export5179_source.rs"]
pub(crate) mod export5179_source;
#[path = "layer_menu_export5179_survey.rs"]
pub(crate) mod export5179_survey;
#[path = "layer_menu_offline.rs"]
mod offline;
#[path = "layer_menu_offline_pack.rs"]
mod offline_pack;
#[path = "layer_menu_offline_policy.rs"]
mod offline_policy;
#[path = "layer_menu_trench.rs"]
mod trench;
#[path = "layer_menu_ui_state.rs"]
mod ui_state;

impl StrataAppState {
    pub(crate) fn layer_menu_overlay_open(&self) -> bool {
        ui_state::layer_menu_overlay_open(self)
    }

    pub(crate) fn is_export5179_running(&self) -> bool {
        export5179::is_export5179_running(self)
    }

    pub(crate) fn request_export_merged_survey_5179(&mut self) -> bool {
        export5179_survey::request_export_merged_survey_5179(self)
    }

    pub(crate) fn shutdown_export5179_on_exit(&mut self) {
        export5179::shutdown_export5179(self);
    }

    pub(crate) fn normalized_shp_encoding_for(path: &std::path::Path) -> Option<String> {
        export5179_source::normalized_shp_encoding(path)
    }

    pub(crate) fn target_conflicts_with_loaded_for_export(&self, raw_target: &std::path::Path) -> Option<&'static str> {
        export5179::target_conflicts_with_loaded(self, raw_target)
    }

    pub(crate) fn parse_buffer_key_for_menu(key: &str) -> Option<(u32, bool)> {
        export5179_source::parse_buffer_key(key)
    }

    pub(crate) fn resolve_contour_points_for_menu(&self, key: &str) -> Option<std::path::PathBuf> {
        export5179_source::resolve_contour_points_gpkg(self, key)
    }

    pub(crate) fn render_layer_context_menu(&mut self, ctx: &egui::Context) {
        ui_state::with_ui_state(self, |st| {
            st.ctx_wake = Some(ctx.clone());
        });
        attrs::render_attr_picker(self, ctx);
        clear::render_clear_ask(self, ctx);
        export5179::poll_export5179(self, ctx);
        offline::poll_and_render_offline(self, ctx);
        trench::poll_trench_outside_dialog(self, ctx);

        let shown_id = egui::Id::unique("ka_layer_menu_shown_at");
        if !self.layer_context_menu_open || self.modal_window_open() || ui_state::layer_menu_overlay_open(self) {
            self.layer_context_menu_open = false;
            ctx.data_mut(|d| d.remove::<[f32; 2]>(shown_id));
            return;
        }
        let fresh = ctx.data(|d| d.get_temp::<[f32; 2]>(shown_id)) != Some(self.layer_context_menu_pos);
        if fresh {
            self.home_map.layer_menu_path.clear();
            ctx.data_mut(|d| d.insert_temp(shown_id, self.layer_context_menu_pos));
        }
        let key = self.layer_context_menu_key.clone();
        let entries = match &key {
            Some(k) => match self.layer_menu_input(k) {
                Some(input) => layer_menu_entries(&input),
                None => {
                    self.layer_context_menu_open = false;
                    return;
                }
            },
            None => {
                let group = self.home_map.layer_menu_group;
                let removable = group.is_some_and(|g| self.left_layers.entries.iter().any(|e| e.group == g));
                blank_menu_entries(removable, group.is_some())
            }
        };
        let pos = egui::Pos2::new(self.layer_context_menu_pos[0], self.layer_context_menu_pos[1]);
        let mut path = std::mem::take(&mut self.home_map.layer_menu_path);
        let (pick, rects) = show_menu(ctx, egui::Id::unique("ka_layer_context_menu"), &entries, pos, &mut path, 0);
        self.home_map.layer_menu_path = path;
        let outside = !fresh
            && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rects.iter().any(|r| r.contains(p))));
        if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.layer_context_menu_open = false;
        }
        if let Some(pick) = pick {
            self.layer_context_menu_open = false;
            self.run_layer_menu_action(key.as_deref(), &pick);
        }
    }

    /// 고른 줄을 한다 — 먼저 그 레이어를 현재 레이어로(:240-247).
    pub(crate) fn run_layer_menu_action(&mut self, key: Option<&str>, pick: &MenuPick) {
        let entry = key.and_then(|k| self.left_layers.entries.iter().find(|e| e.layer_key == k).cloned());
        if let Some(e) = &entry {
            self.right_inspector.selected_layer_key = Some(e.label_ko.clone());
        }
        let label = entry.as_ref().map_or_else(String::new, |e| e.label_ko.clone());
        match pick.id {
            // target/cpp-ref/src/app/MainWindowContextMenus.cpp:211,359: import vector/reference layer.
            "layer.import" => self.open_vector_layer(),
            // target/cpp-ref/src/app/MainWindowEditing.cpp:332-411: feature attributes editor / picker.
            "layer.attributes" => attrs::open_layer_attributes(self, key.unwrap_or_default()),
            // target/cpp-ref/src/app/MainWindowEditing.cpp:443-451: reference lines keep their own dialog.
            "layer.style" if entry.as_ref().is_some_and(|e| e.layer_key == crate::ref_vector::cadastral::CADASTRAL_KEY) => self.open_cadastral_style(),
            "layer.style" if entry.as_ref().is_some_and(|e| e.group == LegendGroup::SurveyData) => {
                if let Some(e) = &entry {
                    let kind = self.survey_tables.iter().find(|t| t.table == e.layer_key)
                        .and_then(|t| crate::survey_style::GeomKind::from_type_name(&t.geometry_type));
                    if let Some(kind) = kind { self.open_vector_style(&e.layer_key, &e.label_ko, kind); }
                    else { self.modals.active = Some(crate::dialogs_modal::ActiveModalDialog::LineColor); }
                }
            }
            "layer.style" => self.modals.active = Some(crate::dialogs_modal::ActiveModalDialog::LineColor),
            // beginEdit(vector) — 그 레이어를 편집 레이어로.
            "layer.draw" => {
                self.active_tab = crate::app_state::MainTab::Map;
                self.start_edit_from_legend(&label);
            }
            // target/cpp-ref/src/app/MainWindowContextMenus.cpp:263-268: enter Select / vertex edit mode.
            "layer.vertices" => {
                self.active_tab = crate::app_state::MainTab::Map;
                if self.active_tool != strata_canvas2d::map_tools::MapToolKind::Select {
                    self.active_tool = strata_canvas2d::map_tools::MapToolKind::Select;
                }
                self.edit_layer_key = key.map(str::to_owned);
                self.show_status_message("고칠 도형을 클릭한 뒤 꼭짓점을 끌어 옮기세요.");
            }
            // target/cpp-ref/src/app/MainWindowContextMenus.cpp:414-416: merge selected polygons.
            "layer.merge" => self.merge_selected_polygons(),
            // target/cpp-ref/src/app/MainWindowContextMenus.cpp:418-426: trench grid submenu.
            "layer.trench10" => trench::apply_trench_ratio(self, key.unwrap_or_default(), 10.0),
            "layer.trench2" => trench::apply_trench_ratio(self, key.unwrap_or_default(), 2.0),
            "layer.trenchCustom" => trench::open_trench_custom_dialog(self),
            // target/cpp-ref/src/app/MainWindowContextMenus.cpp:427-428, MainWindowOffline.cpp:230-315.
            "layer.offline" => {
                let _ = offline::request_offline_save(self, key.unwrap_or_default());
            }
            // target/cpp-ref/src/app/MainWindowEditing.cpp:1479-1515: confirm & clear features in one undo step.
            "layer.clear" => clear::request_clear_layer(self, key.unwrap_or_default()),
            // showLayerAreaSummary — C++ 은 알림 창이다. 창이 생기기 전까지 상태줄에 이어 쓴다.
            "layer.area" => {
                let trench = entry.as_ref().is_some_and(|e| crate::layer_menu_model::menu_kind(&e.layer_key, e.group != LegendGroup::Basemap, e.group != LegendGroup::SurveyData) == LayerMenuKind::Trench);
                if let Some(text) = self.layer_area_summary(&label, trench) {
                    self.show_status_message(text.replace('\n', " — "));
                }
            }
            "layer.zoom" => self.zoom_to_current_legend_layer(),
            // zoomMapToFullMax(MainWindowSession.cpp:1800).
            "layer.fullExtent" => self.home_map.zoom_to_full_max(self.work_crs),
            "layer.labelsVisible" => {
                // setVisible → refreshViews(프로젝트 고침).
                self.home_map.real_survey.toggle_label_visible(&label);
                self.is_dirty = true;
            }
            "layer.rename" => self.open_rename_layer(key.unwrap_or_default()),
            "layer.labelFieldValue" => {
                self.layer_label_field(key.unwrap_or_default(), &pick.value);
            }
            "layer.labelArea" => {
                self.layer_label_area(key.unwrap_or_default());
            }
            "layer.labelSizeValue" => {
                self.layer_label_size(key.unwrap_or_default(), pick.value.parse().unwrap_or(0.0));
            }
            "layer.opacityValue" => {
                self.layer_set_transparency(key.unwrap_or_default(), pick.value.parse().unwrap_or(0));
            }
            "layer.bottom" => {
                self.layer_to_group_bottom(key.unwrap_or_default());
            }
            // setShapefileEncoding (MainWindowContextMenus.cpp:350-356).
            "layer.encodingValue" => {
                let _ = self.set_shapefile_encoding(key.unwrap_or_default(), &pick.value);
            }
            // Single-layer EPSG:5179 SHP export (`S3-EXP5179`, `MainWindowExport.cpp:100-129`).
            "layer.export5179" => {
                let _ = export5179::request_export5179(self, key.unwrap_or_default());
            }
            // KaSubmitFlow.cpp:81 — the same ask as 「제출 꾸러미 만들기…」 in the review window.
            "layer.export" => self.begin_submit_package(),
            // removeLayersFromTree — 그 줄(묶음 머리면 그 묶음의 레이어 모두). 깨진 한글 바로잡기는 .shp 레이어에만 보인다.
            "layer.remove" => match (key, self.home_map.layer_menu_group) {
                (Some(k), _) => {
                    self.remove_layers(&[k.to_owned()]);
                }
                (None, Some(g)) => {
                    self.remove_group_layers(g);
                }
                (None, None) => {}
            },
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "gui_layer_panel_context_menu_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "layer_menu_actions_tests.rs"]
mod action_tests;

#[cfg(test)]
#[path = "layer_menu_fix1_tests.rs"]
mod fix1_tests;

#[cfg(test)]
#[path = "layer_menu_export5179_tests.rs"]
mod export5179_tests;

#[cfg(test)]
#[path = "layer_menu_export5179_tests_b.rs"]
mod export5179_tests_b;

#[cfg(test)]
#[path = "layer_menu_export5179_tests_c.rs"]
mod export5179_tests_c;
