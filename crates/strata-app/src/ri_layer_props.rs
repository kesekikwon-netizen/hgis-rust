//! Selected-layer property inspector in the Right Inspector `속성` tab.
//! Designed as a compact, single-screen zero-scroll inspector with unified common cards
//! (metadata + inline rename, opacity/brightness/navigation, labels, style/tools, export/manage).

use eframe::egui::{self, RichText, Stroke, Vec2};
use strata_types::crs::CrsCode;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::gui_layer_panel::gui_layer_panel_paint::paint_symbol_swatch;
use crate::gui_layer_panel::gui_layer_panel_row_spec::swatch_for;
use crate::gui_tab_map::is_raster_image_layer;
use crate::gui_theme_fonts::ui_colors;
use crate::layer_menu_model::{LayerMenuInput, LayerMenuKind, MenuGeom};
use crate::left_layer_panel::LayerTreeEntry;

use super::ri_layer_props_actions::{ri_menu_action, ri_section_card, ri_trunc_btn};

const RI_RENAME_DRAFT_ID: &str = "ka_ri_layer_rename_draft";

fn group_label_ko(group: LegendGroup) -> &'static str {
    match group {
        LegendGroup::SurveyData => "조사 데이터",
        LegendGroup::Cadastral => "지적도",
        LegendGroup::ReferenceMap => "주변·참조",
        LegendGroup::Basemap => "배경 지도",
    }
}

fn geom_label_ko(input: &LayerMenuInput) -> &'static str {
    if !input.vector {
        return "영상·래스터";
    }
    match input.geom {
        Some(MenuGeom::Polygon) => "면 (Polygon)",
        Some(MenuGeom::Line) => "선 (Line)",
        Some(MenuGeom::Point) => "점 (Point)",
        None => "벡터",
    }
}

impl StrataAppState {
    /// Resolves `right_inspector.selected_layer_key` by Korean display title first, then `layer_key`.
    pub(crate) fn selected_layer_entry_cloned(&self) -> Option<LayerTreeEntry> {
        let sel = self.right_inspector.selected_layer_key.as_deref().filter(|s| !s.is_empty())?;
        self.left_layers
            .entries
            .iter()
            .find(|e| e.label_ko == sel)
            .or_else(|| self.left_layers.entries.iter().find(|e| e.layer_key == sel))
            .cloned()
    }

    fn layer_crs_label(&self, entry: &LayerTreeEntry, input: &LayerMenuInput) -> String {
        if input.export5179_missing_crs {
            return "좌표계 없음".to_owned();
        }
        if let Some(t) = self.survey_tables.iter().find(|t| t.table == entry.layer_key) {
            return format!("EPSG:{}", t.srs_id);
        }
        if entry.group == LegendGroup::Basemap || entry.layer_key == "vworld_cadastral_wms" {
            return "EPSG:3857".to_owned();
        }
        if let Some(spec) = self.ref_vectors.spec_of(&entry.layer_key) {
            return format!("EPSG:{}", spec.work_epsg);
        }
        format!("EPSG:{}", CrsCode::from(self.work_crs).epsg_number())
    }

    /// Renders full, organized layer properties & actions in the right inspector `속성` tab.
    pub(crate) fn render_ri_layer_properties(&mut self, ui: &mut egui::Ui, entry: &LayerTreeEntry) {
        let Some(input) = self.layer_menu_input(&entry.layer_key) else {
            return;
        };
        let modal_open = self.modal_window_open();
        ui.scope(|ui| {
            let sp = ui.spacing_mut();
            sp.item_spacing = Vec2::new(4.0, 2.5);
            sp.button_padding = Vec2::new(4.0, 1.5);
            sp.interact_size = Vec2::new(26.0, 19.0);
            sp.icon_width = 13.0;

            self.render_ri_layer_info_card(ui, entry, &input);
            self.render_ri_layer_display_card(ui, entry, &input, modal_open);
            ri_section_card(ui, "라벨 · 글자 설정", None, |ui| {
                self.render_ri_layer_label_card(ui, modal_open);
            });
            self.render_ri_layer_style_and_tools(ui, entry, &input);
        });
    }

    fn render_ri_layer_info_card(
        &mut self,
        ui: &mut egui::Ui,
        entry: &LayerTreeEntry,
        input: &LayerMenuInput,
    ) {
        let key = entry.layer_key.clone();
        let label_ko = entry.label_ko.clone();
        let mut vis = self.home_map.real_survey.is_layer_visible(&label_ko);
        let swatch = swatch_for(entry);
        let crs_text = self.layer_crs_label(entry, input);
        let count_text = if !input.vector {
            "래스터".to_owned()
        } else if input.export5179_count_deferred {
            "읽기 대기".to_owned()
        } else {
            format!("{}개", input.feature_count)
        };
        let is_trench = input.kind == LayerMenuKind::Trench;
        let area_text = (input.vector && input.geom == Some(MenuGeom::Polygon))
            .then(|| self.layer_area_summary(&label_ko, is_trench))
            .flatten()
            .map(|s| s.replace('\n', " · "));

        let draft_id = egui::Id::unique(RI_RENAME_DRAFT_ID);
        let mut draft = ui
            .ctx()
            .data(|d| d.get_temp::<(String, String)>(draft_id))
            .filter(|(k, _)| *k == key)
            .map_or_else(|| label_ko.clone(), |(_, v)| v);
        let mut commit_rename = false;
        ri_section_card(ui, "레이어 정보", Some("속성창 어디서나 우클릭하면 전체 레이어 메뉴가 열립니다."), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if ui.checkbox(&mut vis, "").on_hover_text("레이어 표시 켜기/끄기").changed() {
                    self.home_map.real_survey.layer_visible.insert(label_ko.clone(), vis);
                    if let Some(e) = self.left_layers.entries.iter_mut().find(|e| e.layer_key == key) { e.visible = vis; }
                    self.is_dirty = true;
                }
                let (sw_r, _) = ui.allocate_exact_size(Vec2::new(18.0, 14.0), egui::Sense::hover());
                paint_symbol_swatch(ui.painter(), sw_r.center(), swatch);
                let btn_w = 42.0_f32;
                let edit_w = (ui.available_width() - btn_w - 6.0).max(64.0);
                let resp = ui
                    .add(egui::TextEdit::singleline(&mut draft).id_salt(("ka_ri_rename_box", &key)).desired_width(edit_w))
                    .on_hover_text("레이어 이름 (수정 후 Enter 또는 변경 클릭)");
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { commit_rename = true; }
                if ri_trunc_btn(ui, "변경", btn_w, 20.0, true, "레이어 이름 변경") { commit_rename = true; }
            });
            if commit_rename {
                let trimmed = draft.trim().to_owned();
                if !trimmed.is_empty() && trimmed != label_ko && self.rename_layer_to(&key, &trimmed) {
                    self.show_status_message(format!("이름 변경: {label_ko} → {trimmed}"));
                }
                ui.ctx().data_mut(|d| d.remove::<(String, String)>(draft_id));
            } else {
                ui.ctx().data_mut(|d| d.insert_temp(draft_id, (key.clone(), draft)));
            }
            let val_w = ((ui.available_width() - 86.0) * 0.5).max(46.0);
            egui::Grid::new(("ri_layer_meta", &key)).num_columns(4).spacing([6.0, 2.0]).show(ui, |ui| {
                let pair = |ui: &mut egui::Ui, k: &str, v: &str| {
                    ui.label(RichText::new(k).size(10.5).color(ui_colors::ink_muted()));
                    ui.add_sized([val_w, 15.0], egui::Label::new(RichText::new(v).size(10.5).color(ui_colors::ink())).truncate()).on_hover_text(v);
                };
                pair(ui, "구분", group_label_ko(entry.group));
                pair(ui, "형식", geom_label_ko(input));
                ui.end_row();
                pair(ui, "좌표계", &crs_text);
                pair(ui, "도형", &count_text);
                ui.end_row();
            });
            if let Some(area) = area_text {
                ui.add(egui::Label::new(RichText::new(&area).size(10.5).color(ui_colors::gold_bright())).truncate()).on_hover_text(&area);
            }
        });
    }

    fn render_ri_layer_display_card(
        &mut self,
        ui: &mut egui::Ui,
        entry: &LayerTreeEntry,
        input: &LayerMenuInput,
        modal_open: bool,
    ) {
        let key = entry.layer_key.clone();
        let label_ko = entry.label_ko.clone();
        let is_raster = !input.vector
            || entry.group == LegendGroup::Basemap
            || is_raster_image_layer(&label_ko);

        ri_section_card(ui, "표시 · 투명도 · 이동", None, |ui| {
            let mut opacity_pct = (self.rail_opacity(&label_ko) * 100.0).round().clamp(0.0, 100.0);
            let transp_pct = (100.0 - opacity_pct).round() as u8;
            // Single compact row: label + slider + value (never uses literal `"투명도"` to preserve map rail tests).
            ui.horizontal(|ui| {
                ui.label(RichText::new("레이어 투명도").size(10.5).color(ui_colors::ink()));
                if !modal_open {
                    let slider_w = (ui.available_width() - 36.0).max(60.0);
                    let op_slider = egui::Slider::new(&mut opacity_pct, 0.0..=100.0)
                        .show_value(false)
                        .trailing_fill(true);
                    if ui.add_sized([slider_w, 18.0], op_slider).changed() {
                        let op = (opacity_pct / 100.0).clamp(0.0, 1.0);
                        self.apply_rail_opacity(&label_ko, op);
                        self.home_map.real_survey.layer_opacity = op;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{transp_pct}%")).size(10.5).color(ui_colors::ink_muted()));
                });
            });

            // Equal-width 5-button transparency preset row.
            ui.horizontal(|ui| {
                let gap = 3.0_f32;
                ui.spacing_mut().item_spacing.x = gap;
                let cell_w = ((ui.available_width() - gap * 4.0) / 5.0).max(28.0);
                for t in [0_u8, 20, 40, 60, 80] {
                    let active = transp_pct.abs_diff(t) <= 1;
                    let mut btn = egui::Button::new(RichText::new(format!("{t}%")).size(10.0))
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .corner_radius(ui_colors::RADIUS_MARK)
                        .min_size(Vec2::new(cell_w, 19.0));
                    if active {
                        btn = btn
                            .fill(ui_colors::gold_wash())
                            .stroke(Stroke::new(1.0, ui_colors::gold_solid()));
                    }
                    if ui.add(btn).on_hover_text(format!("{t}% 투명하게")).clicked() {
                        self.layer_set_transparency(&key, t);
                        self.home_map.real_survey.layer_opacity = (1.0 - f32::from(t) / 100.0).clamp(0.0, 1.0);
                    }
                }
            });

            if is_raster {
                let mut bright_unit = self.rail_brightness(&label_ko).clamp(0.0, 1.0);
                let bright_i = ((bright_unit - 0.5) * 2.0 * 255.0).round() as i32;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("밝기").size(10.5).color(ui_colors::ink()));
                    if !modal_open {
                        let slider_w = (ui.available_width() - 62.0).max(60.0);
                        let br_slider = egui::Slider::new(&mut bright_unit, 0.0..=1.0).show_value(false);
                        if ui.add_sized([slider_w, 18.0], br_slider).changed() {
                            self.apply_rail_brightness(&label_ko, bright_unit);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_sized([22.0, 18.0], egui::Button::new(RichText::new("0").size(10.0)))
                            .on_hover_text("밝기 기본값(0)으로 되돌리기")
                            .clicked()
                        {
                            self.apply_rail_brightness(&label_ko, 0.5);
                        }
                        let b_txt = if bright_i == 0 { "0".to_owned() } else { format!("{bright_i:+}") };
                        ui.label(RichText::new(b_txt).size(10.5).color(ui_colors::ink_muted()));
                    });
                });
            }

            // Equal-width 3-button navigation/z-order row.
            let zoom_ok = input.valid && (!input.vector || input.feature_count > 0 || input.export5179_count_deferred);
            ui.horizontal(|ui| {
                let gap = 4.0_f32;
                ui.spacing_mut().item_spacing.x = gap;
                let w = ((ui.available_width() - gap * 2.0) / 3.0).max(46.0);
                if ri_trunc_btn(ui, "이 레이어로 이동", w, 20.0, zoom_ok, "이 레이어 영역으로 이동") {
                    ri_menu_action(self, &key, "layer.zoom", "");
                }
                if ri_trunc_btn(ui, "전체 보기", w, 20.0, true, "조사 전체 범위 보기") {
                    ri_menu_action(self, &key, "layer.fullExtent", "");
                }
                let bot_tip = if input.at_group_bottom {
                    "이 묶음에서 이미 맨 아래에 있습니다."
                } else {
                    "같은 묶음 맨 아래로 내리기"
                };
                if ri_trunc_btn(ui, "맨 아래로", w, 20.0, !input.at_group_bottom, bot_tip) {
                    ri_menu_action(self, &key, "layer.bottom", "");
                }
            });
        });
    }
}

#[cfg(test)]
#[path = "ri_layer_props_tests.rs"]
mod tests;
