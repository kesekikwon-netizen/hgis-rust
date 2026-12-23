//! Compact groups retain C++ action routing, target/cpp-ref/src/app/MainWindowRibbon.cpp:248-711.
use super::gui_ribbon_consts::UX_RIBBON_GROUPS;
use crate::app_state::{MainTab, StrataAppState};
use crate::gui_theme_fonts::ui_colors;
use eframe::egui::{self, Vec2};

impl StrataAppState {
    pub(super) fn paint_compact_ribbon(&mut self, ui: &mut egui::Ui) {
        egui::Frame::NONE.fill(ui_colors::chrome()).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.spacing_mut().button_padding = Vec2::new(8.0, 6.0);
            ui.spacing_mut().interact_size.y = 30.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                // Consume canvas keys once after this compact ribbon bar only when one of its own
                // menus was open or clicked, never stealing Escape/Enter from later panels.
                let cfg = egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                let mut any_open_or_clicked = false;
                for (group, items) in UX_RIBBON_GROUPS {
                    let mut paper_opened = false;
                    let (btn_resp, inner) = egui::containers::menu::MenuButton::new(group).config(cfg.clone()).ui(ui, |ui| {
                        ui.set_min_width(190.0);
                        for &label in items {
                            let disabled_tip = super::gui_ribbon_draw::deferred_ribbon_tooltip(label)
                                .or_else(|| super::gui_ribbon_draw::map_tab_only_ribbon_tooltip(label, self.active_tab));
                            let enabled = disabled_tip.is_none() && !(self.active_tab == MainTab::Home && group == "기록");
                            let response = ui.add_enabled(enabled, egui::Button::new(label).min_size(Vec2::new(190.0, 30.0)));
                            if response.clicked() {
                                if label == "옛 지도" || label == "더보기" {
                                    self.open_ribbon_context_menu(label, response.rect);
                                } else {
                                    self.handle_ribbon_click(label);
                                }
                                paper_opened = label == "도면" && self.modals.active == Some(crate::dialogs_modal::ActiveModalDialog::PaperSetup);
                                ui.close();
                            } else if response.secondary_clicked() {
                                self.open_ribbon_context_menu(label, response.rect);
                                ui.close();
                            }
                            if let Some(tip) = disabled_tip {
                                response.on_disabled_hover_text(tip);
                            }
                        }
                        if group == "기타" {
                            ui.separator();
                            let region = ui.add_sized([190.0, 30.0], egui::Button::new("지역"));
                            if region.clicked() {
                                let rect = region.rect;
                                self.ribbon.app_bar.region_button_rect = Some([rect.left(), rect.top(), rect.right(), rect.bottom()]);
                                self.ribbon.app_bar.region_popup_open = true;
                                self.ribbon.app_bar.address_popup_open = false;
                                self.ribbon.app_bar.region_filter.clear();
                                self.ribbon.app_bar.region_search_status = None;
                                self.ribbon.app_bar.region_inline_hits.clear();
                                if self.ribbon.app_bar.selected_sido.is_empty() {
                                    self.ribbon.app_bar.region_map_level = crate::ribbon::RegionMapLevel::Nation;
                                }
                                self.ensure_active_region_level_loaded();
                                ui.close();
                            }
                            let search = ui.add_sized([190.0, 30.0], egui::TextEdit::singleline(&mut self.ribbon.app_bar.query).hint_text("주소·지번 찾기"));
                            crate::ime_guard::refocus_if_ime_blocked(ui.ctx(), &search);
                            if search.lost_focus() && crate::ime_guard::enter_confirmed(ui.ctx()) {
                                self.run_app_bar_search();
                                ui.close();
                            }
                        }
                    });
                    any_open_or_clicked |= btn_resp.clicked() || inner.is_some();
                    if items.contains(&"도면") {
                        crate::modal_paper_account::note_paper_trigger(ui.ctx(), crate::modal_paper_account::PaperTrigger::Ribbon, btn_resp.rect, paper_opened);
                    }
                    if self.ribbon.sub_tool_label().is_some_and(|label| items.contains(&label)) {
                        self.ribbon.sub_toolbar_origin = Some(btn_resp.rect);
                    }
                }
                if any_open_or_clicked {
                    crate::gui_shell::consume_canvas_keys(ui);
                }
            });
        });
    }
}
