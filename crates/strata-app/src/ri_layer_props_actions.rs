//! Style, editing, encoding, offline, export, and management actions inside the
//! Right Inspector selected-layer panel (compact zero-scroll equal-width button grids).

use eframe::egui::{self, RichText, Stroke, Vec2};
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::layer_menu_model::{layer_menu_entries, LayerMenuInput, LayerMenuKind, MenuEntry, MenuGeom, MenuRow};
use crate::left_layer_panel::LayerTreeEntry;
use crate::menu_popup::MenuPick;
use crate::right_inspector::InspectorCardTab;

/// Framed card container for grouped inspector sections.
pub(super) fn ri_section_card(
    ui: &mut egui::Ui,
    title: &str,
    tip: Option<&str>,
    body: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::NONE
        .fill(ui_colors::surface())
        .stroke(Stroke::new(1.0, ui_colors::border()))
        .corner_radius(ui_colors::RADIUS_CTRL)
        .inner_margin(egui::Margin::symmetric(7, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let hdr = ui.label(RichText::new(title).size(11.0).strong().color(ui_colors::gold_bright()));
            if let Some(t) = tip {
                let _ = hdr.on_hover_text(t);
            }
            ui.add_space(1.0);
            body(ui);
        });
}

/// Dispatches an existing right-click menu action for `key`.
pub(super) fn ri_menu_action(app: &mut StrataAppState, key: &str, id: &'static str, value: &str) {
    app.run_layer_menu_action(Some(key), &MenuPick { id, value: value.to_owned() });
}

/// Single-line truncated compact button (prevents ugly Korean 2-char wrapping like `"변\n경"`).
pub(super) fn ri_trunc_btn(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    height: f32,
    enabled: bool,
    tip: &str,
) -> bool {
    let btn = egui::Button::new(RichText::new(label).size(10.5))
        .wrap_mode(egui::TextWrapMode::Truncate)
        .corner_radius(ui_colors::RADIUS_MARK)
        .min_size(Vec2::new(width, height));
    let mut resp = ui.add_enabled(enabled, btn);
    if !tip.is_empty() {
        resp = resp.on_hover_text(tip).on_disabled_hover_text(tip);
    }
    resp.clicked()
}

fn find_menu_row<'a>(entries: &'a [MenuEntry], id: &str) -> Option<&'a MenuRow> {
    for e in entries {
        if let MenuEntry::Row(r) = e {
            if r.id == id {
                return Some(r);
            }
            if let Some(sub) = &r.submenu {
                if let Some(found) = find_menu_row(sub, id) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn ri_action_cell(
    ui: &mut egui::Ui,
    label: &str,
    row: Option<&MenuRow>,
    width: f32,
    fallback_tip: &str,
) -> bool {
    let enabled = row.is_none_or(|r| r.enabled);
    let tip = row.map(|r| r.tooltip.as_str()).filter(|s| !s.is_empty()).unwrap_or(fallback_tip);
    ri_trunc_btn(ui, label, width, 21.0, enabled, tip)
}

fn render_btn_grid(
    ui: &mut egui::Ui,
    cols: usize,
    items: &[(&str, &'static str, &str)],
    menu: &[MenuEntry],
) -> Option<&'static str> {
    if items.is_empty() {
        return None;
    }
    let gap = 4.0_f32;
    let mut picked = None;
    for chunk in items.chunks(cols.max(1)) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let n = chunk.len() as f32;
            let w = ((ui.available_width() - gap * (n - 1.0)) / n).max(40.0);
            for &(lbl, id, tip) in chunk {
                if ri_action_cell(ui, lbl, find_menu_row(menu, id), w, tip) {
                    picked = Some(id);
                }
            }
        });
    }
    picked
}

impl StrataAppState {
    pub(super) fn render_ri_layer_style_and_tools(
        &mut self,
        ui: &mut egui::Ui,
        entry: &LayerTreeEntry,
        input: &LayerMenuInput,
    ) {
        let key = entry.layer_key.clone();
        let menu = layer_menu_entries(input);
        let polygon = input.vector && input.geom == Some(MenuGeom::Polygon);
        let editable = input.vector && input.kind != LayerMenuKind::Reference && !input.reference_or_cadastral;
        let has_tools = editable || polygon || input.kind == LayerMenuKind::Area || input.shp || input.xyz;

        // Unified card: Style & Color + Editing & Tools (preserves clear section sub-headers).
        if input.vector || has_tools {
            egui::Frame::NONE
                .fill(ui_colors::surface())
                .stroke(Stroke::new(1.0, ui_colors::border()))
                .corner_radius(ui_colors::RADIUS_CTRL)
                .inner_margin(egui::Margin::symmetric(7, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if input.vector {
                        ui.label(RichText::new("스타일 · 색").size(11.0).strong().color(ui_colors::gold_bright()));
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            let gap = 4.0_f32;
                            ui.spacing_mut().item_spacing.x = gap;
                            let show_tab_btn = entry.group == LegendGroup::SurveyData;
                            let w = if show_tab_btn {
                                ((ui.available_width() - gap) * 0.5).max(60.0)
                            } else {
                                ui.available_width()
                            };
                            if ri_action_cell(ui, "면·외곽선 색…", find_menu_row(&menu, "layer.style"), w, "면·외곽선 색 설정") {
                                ri_menu_action(self, &key, "layer.style", "");
                            }
                            if show_tab_btn
                                && ri_trunc_btn(ui, "스타일 탭 열기", w, 21.0, true, "스타일 탭에서 바로 바꾸기")
                            {
                                self.right_inspector.active_card = InspectorCardTab::LayerStyleCard;
                            }
                        });
                    }

                    if has_tools {
                        if input.vector {
                            ui.add_space(3.0);
                        }
                        ui.label(RichText::new("편집 · 도구").size(11.0).strong().color(ui_colors::gold_bright()));
                        ui.add_space(2.0);

                        let mut actions: Vec<(&str, &'static str, &str)> = Vec::new();
                        if editable {
                            actions.push(("그리기·편집", "layer.draw", "그리기·편집 시작"));
                            if input.geom != Some(MenuGeom::Point) {
                                actions.push(("꼭짓점 수정", "layer.vertices", "꼭짓점 수정"));
                            }
                            actions.push(("도형 속성", "layer.attributes", "도형 속성 보기·편집"));
                        }
                        if editable && polygon {
                            actions.push(("폴리곤 묶기", "layer.merge", "선택 폴리곤 하나로 묶기"));
                        }
                        if polygon {
                            let lbl = if input.kind == LayerMenuKind::Trench { "면적·비율" } else { "면적 확인" };
                            actions.push((lbl, "layer.area", "레이어 면적 확인"));
                        }
                        let cols = if actions.len() >= 3 { 3 } else { actions.len().max(1) };
                        if let Some(id) = render_btn_grid(ui, cols, &actions, &menu) {
                            ri_menu_action(self, &key, id, "");
                        }

                        if input.kind == LayerMenuKind::Area {
                            let trench_btns = [
                                ("시굴 10%", "layer.trench10", "시굴격자 10% 자동 생성"),
                                ("표본 2%", "layer.trench2", "표본격자 2% 자동 생성"),
                                ("규격 지정…", "layer.trenchCustom", "시굴격자 규격 직접 지정"),
                            ];
                            if let Some(id) = render_btn_grid(ui, 3, &trench_btns, &menu) {
                                ri_menu_action(self, &key, id, "");
                            }
                        }

                        if input.vector && input.shp {
                            ui.horizontal(|ui| {
                                let gap = 3.0_f32;
                                ui.spacing_mut().item_spacing.x = gap;
                                ui.label(RichText::new("인코딩").size(10.0).color(ui_colors::ink_muted()));
                                let w = ((ui.available_width() - gap * 3.0) / 4.0).max(34.0);
                                for (enc, lbl) in [("CP949", "CP949"), ("EUC-KR", "EUC-KR"), ("UTF-8", "UTF-8"), ("System", "시스템")] {
                                    if ri_trunc_btn(ui, lbl, w, 19.0, input.valid, "깨진 한글 바로잡기 (SHP)") {
                                        ri_menu_action(self, &key, "layer.encodingValue", enc);
                                    }
                                }
                            });
                        }

                        if input.xyz
                            && ri_action_cell(
                                ui,
                                "오프라인 저장 (현재 화면)",
                                find_menu_row(&menu, "layer.offline"),
                                ui.available_width(),
                                "현재 화면 오프라인 저장",
                            )
                        {
                            ri_menu_action(self, &key, "layer.offline", "");
                        }
                    }
                });
        }

        // Export & Manage card.
        let domain = matches!(
            input.kind,
            LayerMenuKind::Area
                | LayerMenuKind::Feature
                | LayerMenuKind::Control
                | LayerMenuKind::Section
                | LayerMenuKind::Trench
        );
        ri_section_card(
            ui,
            "내보내기 · 관리",
            Some("속성창 어디서나 우클릭해도 전체 레이어 메뉴가 열립니다."),
            |ui| {
                if input.kind == LayerMenuKind::Area {
                    let merge_btn = egui::Button::new(
                        RichText::new("조사구역 병합 5179 내보내기…")
                            .size(11.0)
                            .strong()
                            .color(ui_colors::gold_bright()),
                    )
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .fill(ui_colors::gold_wash())
                    .stroke(Stroke::new(1.0, ui_colors::gold_solid()))
                    .corner_radius(ui_colors::RADIUS_MARK)
                    .min_size(Vec2::new(ui.available_width(), 23.0));
                    if ui
                        .add(merge_btn)
                        .on_hover_text("현재 조사구역 폴리곤을 하나로 자동 병합해 EPSG:5179 SHP로 내보냅니다.")
                        .clicked()
                    {
                        let _ = self.request_export_merged_survey_5179();
                    }
                }
                let mut mgmt: Vec<(&str, &'static str, &str)> = vec![
                    ("5179 SHP…", "layer.export5179", "EPSG:5179로 내보내기 (SHP)…"),
                ];
                if domain {
                    mgmt.push(("제출 꾸러미…", "layer.export", "제출 꾸러미 만들기…"));
                    mgmt.push(("도형 비우기…", "layer.clear", "그린 도형 모두 지우기…"));
                }
                mgmt.push(("레이어 삭제", "layer.remove", "레이어 목록에서 삭제"));
                let cols = if mgmt.len() >= 4 { 2 } else { mgmt.len() };
                if let Some(id) = render_btn_grid(ui, cols, &mgmt, &menu) {
                    ri_menu_action(self, &key, id, "");
                }
            },
        );
    }
}
