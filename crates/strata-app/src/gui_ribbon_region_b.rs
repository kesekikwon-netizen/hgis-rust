//! Right pane of the unified `지역` popup:
//! Block 1: Instant-filterable current-level region list (2-way synced with map hover).
//! Block 2: Exact jibun search box (`산` toggle + lot input + inline error/candidates + 1 primary button).

use eframe::egui::{self, RichText, Stroke, Vec2};
use strata_net::address_search::KoreaRegionCatalog;

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::ribbon::RegionMapLevel;

use super::gui_ribbon_consts::{REGION_LOT_HINT, REGION_LOT_PLACEHOLDER};
use super::gui_ribbon_region_modals::add_primary_gold_button;
use super::region_map_paint::{action_for_item, AdminListItem, RegionMapAction};

pub(super) struct RightFormOutcome {
    pub(super) action: Option<RegionMapAction>,
    pub(super) hovered_name: Option<String>,
    pub(super) run_search: bool,
    pub(super) close_popup: bool,
}

impl StrataAppState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_region_address_form(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        form_w: f32,
        map_h: f32,
        items: &[AdminListItem],
        map_hovered: Option<&str>,
        ri_empty: bool,
    ) -> RightFormOutcome {
        let mut out = RightFormOutcome { action: None, hovered_name: None, run_search: false, close_popup: false };
        let level = self.ribbon.app_bar.region_map_level;
        let selected_region_text = KoreaRegionCatalog::compose_address(
            &self.ribbon.app_bar.selected_sido,
            &self.ribbon.app_bar.city_input,
            &self.ribbon.app_bar.dong_input,
            "",
        );

        ui.horizontal(|ui| {
            let heading = if selected_region_text.is_empty() { "지역 · 지번 검색".to_owned() } else { selected_region_text };
            ui.add(egui::Label::new(RichText::new(heading).size(ui_colors::TYPE_BODY).strong().color(ui_colors::gold_bright())).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("×").on_hover_text("닫기 (Esc)").clicked() {
                    out.close_popup = true;
                }
            });
        });
        ui.add_space(4.0);

        let step_label = match level {
            RegionMapLevel::Nation => "시·도 선택",
            RegionMapLevel::Sido => "시·군·구 선택",
            RegionMapLevel::Sigungu => "법정동·읍·면 선택",
            RegionMapLevel::Emd => "리(里) 선택",
        };
        ui.label(RichText::new(step_label).size(10.5).color(ui_colors::ink_muted()));
        let filter_resp = ui.add(
            egui::TextEdit::singleline(&mut self.ribbon.app_bar.region_filter)
                .id_salt("ka_region_list_filter")
                .hint_text("목록 빠른 찾기…")
                .desired_width((form_w - 6.0).max(120.0)),
        );
        crate::ime_guard::refocus_if_ime_blocked(ctx, &filter_resp);
        let q_filter = self.ribbon.app_bar.region_filter.trim().to_lowercase();
        let filtered: Vec<&AdminListItem> = items
            .iter()
            .filter(|it| q_filter.is_empty() || it.display_name.to_lowercase().contains(&q_filter) || it.short_name.to_lowercase().contains(&q_filter))
            .collect();
        if filter_resp.lost_focus()
            && crate::ime_guard::enter_confirmed(ctx)
            && let Some(first) = filtered.first()
        {
            let lot_empty = self.ribbon.app_bar.effective_lot_string().is_empty();
            let terminal = !first.drills_deeper;
            out.action = Some(action_for_item(level, first, terminal && lot_empty));
            if terminal && !lot_empty {
                out.run_search = true;
            }
        }
        ui.add_space(4.0);

        let has_manual_dong = matches!(level, RegionMapLevel::Sigungu | RegionMapLevel::Emd) && items.is_empty();
        let has_inline_hits = !self.ribbon.app_bar.region_inline_hits.is_empty();
        let has_status = self.ribbon.app_bar.region_search_status.is_some();
        // Reserve full top chrome (heading + step + filter ~76 px) and bottom jibun/buttons (~152 px);
        // allow list_h to compress down to 28 px on tiny 480x320 viewports so action buttons stay on screen.
        let total_reserve = 228.0
            + if has_manual_dong { 30.0 } else { 0.0 }
            + if has_inline_hits { 96.0 } else { 0.0 }
            + if has_status { 38.0 } else { 0.0 };
        let list_h = (map_h + 44.0 - total_reserve).max(28.0);
        let current_sel = match level {
            RegionMapLevel::Nation => self.ribbon.app_bar.selected_sido.as_str(),
            RegionMapLevel::Sido => self.ribbon.app_bar.city_input.as_str(),
            RegionMapLevel::Sigungu => self.ribbon.app_bar.dong_input.as_str(),
            RegionMapLevel::Emd => self.ribbon.app_bar.dong_input.split_whitespace().last().unwrap_or(""),
        };

        egui::Frame::NONE
            .fill(ui_colors::desk())
            .stroke(Stroke::new(1.0, ui_colors::border()))
            .corner_radius(ui_colors::RADIUS_CTRL)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.set_min_size(Vec2::new((form_w - 10.0).max(120.0), list_h));
                if filtered.is_empty() {
                    let msg = if !q_filter.is_empty() {
                        "일치하는 지역이 없습니다."
                    } else if level == RegionMapLevel::Emd && ri_empty {
                        "아래 입력칸에 리 이름을 직접 입력하세요."
                    } else {
                        "목록을 불러오는 중입니다…"
                    };
                    ui.label(RichText::new(msg).size(10.5).color(ui_colors::ink_muted()));
                    return;
                }
                egui::ScrollArea::vertical().id_salt("ka_region_synced_list").max_height(list_h - 4.0).show(ui, |ui| {
                    let row_w = (form_w - 22.0).max(110.0);
                    for item in &filtered {
                        let is_sel = !current_sel.is_empty() && (item.match_name == current_sel || item.short_name == current_sel);
                        let is_map_hov = map_hovered.is_some_and(|h| h == item.match_name || h == item.short_name);
                        let label = if item.drills_deeper && level == RegionMapLevel::Sigungu {
                            format!("{}  ›", item.display_name)
                        } else {
                            item.display_name.clone()
                        };
                        let mut btn = egui::Button::new(
                            RichText::new(label).size(11.0).color(if is_sel { ui_colors::gold_bright() } else { ui_colors::ink() }),
                        )
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .min_size(Vec2::new(row_w, 23.0))
                        .corner_radius(ui_colors::RADIUS_MARK);
                        btn = if is_sel {
                            btn.fill(ui_colors::gold_wash()).stroke(Stroke::new(1.0, ui_colors::gold_solid()))
                        } else if is_map_hov {
                            btn.fill(ui_colors::hover()).stroke(Stroke::new(1.0, ui_colors::gold_solid()))
                        } else {
                            btn.fill(egui::Color32::TRANSPARENT).stroke(Stroke::NONE)
                        };
                        let resp = ui.add(btn);
                        if resp.hovered() { out.hovered_name = Some(item.match_name.clone()); }
                        if resp.clicked() {
                            let lot_empty = self.ribbon.app_bar.effective_lot_string().is_empty();
                            let terminal = !item.drills_deeper;
                            out.action = Some(action_for_item(level, item, terminal && lot_empty));
                            if terminal && !lot_empty { out.run_search = true; }
                        }
                    }
                });
            });

        if matches!(level, RegionMapLevel::Sigungu | RegionMapLevel::Emd) && items.is_empty() {
            ui.add_space(4.0);
            let manual_hint = if level == RegionMapLevel::Emd {
                "리 이름 직접 입력 (예: 임하면 신덕리)"
            } else {
                "동·읍·면·리 직접 입력 (예: 방촌동)"
            };
            let dong_resp = ui.add(
                egui::TextEdit::singleline(&mut self.ribbon.app_bar.dong_input)
                    .id_salt("ka_region_manual_dong")
                    .hint_text(manual_hint)
                    .desired_width((form_w - 6.0).max(120.0)),
            );
            if dong_resp.changed() {
                self.ribbon.app_bar.clear_bjd_binding();
                self.cancel_popup_location_search();
            }
            crate::ime_guard::refocus_if_ime_blocked(ctx, &dong_resp);
        }

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        self.paint_region_jibun_box(ctx, ui, form_w, &mut out);
        out
    }

    fn paint_region_jibun_box(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        form_w: f32,
        out: &mut RightFormOutcome,
    ) {
        ui.label(RichText::new("지번 (선택)").size(10.5).color(ui_colors::ink_muted()));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut cancel_search = false;
            if ui.checkbox(&mut self.ribbon.app_bar.lot_mountain, "산").changed() {
                cancel_search = true;
            }
            let lot_resp = ui
                .add(
                    egui::TextEdit::singleline(&mut self.ribbon.app_bar.lot_input)
                        .id_salt("ka_region_lot_edit")
                        .hint_text(REGION_LOT_PLACEHOLDER)
                        .desired_width((form_w - 58.0).max(100.0)),
                )
                .on_hover_text(REGION_LOT_HINT);
            if lot_resp.changed() {
                cancel_search = true;
            }
            if cancel_search {
                self.cancel_popup_location_search();
            }
            if std::mem::take(&mut self.ribbon.app_bar.focus_lot_input) {
                lot_resp.request_focus();
            }
            crate::ime_guard::refocus_if_ime_blocked(ctx, &lot_resp);
            if lot_resp.lost_focus() && crate::ime_guard::enter_confirmed(ctx) {
                out.run_search = true;
            }
        });

        if let Some(status) = self.ribbon.app_bar.region_search_status.clone() {
            ui.add_space(4.0);
            let (bg, border, ink, msg) = match status {
                Ok(m) => (ui_colors::gold_wash(), ui_colors::gold_solid(), ui_colors::gold_bright(), m),
                Err(e) => (ui_colors::danger_bg(), ui_colors::danger(), ui_colors::danger(), e),
            };
            egui::Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(ui_colors::RADIUS_MARK)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_width((form_w - 22.0).max(100.0));
                    ui.add(egui::Label::new(RichText::new(msg).size(10.5).color(ink)).wrap());
                });
        }

        if !self.ribbon.app_bar.region_inline_hits.is_empty() {
            ui.add_space(4.0);
            let hits = self.ribbon.app_bar.region_inline_hits.clone();
            let mut chosen = None;
            egui::Frame::NONE
                .fill(ui_colors::desk())
                .stroke(Stroke::new(1.0, ui_colors::gold_solid()))
                .corner_radius(ui_colors::RADIUS_MARK)
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("검색 후보 {}건 — 클릭해 이동", hits.len())).size(10.0).color(ui_colors::gold_bright()));
                    egui::ScrollArea::vertical().id_salt("ka_region_inline_hits").max_height(74.0).show(ui, |ui| {
                        for (idx, h) in hits.iter().enumerate() {
                            if ui.selectable_label(false, RichText::new(&h.title).size(10.5)).clicked() {
                                chosen = Some(idx);
                            }
                        }
                    });
                });
            if let Some(hit) = chosen.and_then(|idx| hits.get(idx)) {
                self.zoom_to_location_hit(hit);
                self.ribbon.app_bar.region_inline_hits.clear();
                self.ribbon.app_bar.region_search_status = None;
                out.close_popup = true;
            }
        }

        ui.add_space(8.0);
        let has_sido = !self.ribbon.app_bar.selected_sido.trim().is_empty();
        let has_lot = !self.ribbon.app_bar.effective_lot_string().is_empty();
        let searching = matches!(self.ribbon.app_bar.region_search_status, Some(Ok(_)));
        let primary_label = if searching {
            "검색 중…"
        } else if has_lot {
            "지번 찾기"
        } else {
            "선택 지역으로 이동"
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let search_w = ((form_w - 10.0) * 0.68).max(110.0);
            let close_w = ((form_w - 10.0) * 0.32).max(56.0);
            let btn_resp = ui
                .add_enabled_ui(has_sido && !searching, |ui| {
                    add_primary_gold_button(ui, primary_label, 12.0, Vec2::new(search_w, 30.0))
                })
                .inner;
            if !has_sido {
                btn_resp.clone().on_disabled_hover_text("먼저 지도나 목록에서 지역을 선택하세요");
            }
            if btn_resp.clicked() {
                out.run_search = true;
            }
            let close_btn = egui::Button::new(RichText::new("닫기").size(12.0))
                .corner_radius(ui_colors::RADIUS_CTRL)
                .min_size(Vec2::new(close_w, 30.0));
            if ui.add(close_btn).clicked() {
                out.close_popup = true;
            }
        });
    }
}
