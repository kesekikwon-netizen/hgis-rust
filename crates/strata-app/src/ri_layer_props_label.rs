//! Compact 3-row label control card for the Map Right Inspector (`속성` tab).
//! Consumes `layer_label_card_state()` directly so the left panel stays untouched while the right
//! inspector fits cleanly on a single screen without vertical scrolling.

use eframe::egui::{self, Color32, RichText, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_layer_panel::KA_LABEL_INKS;
use crate::gui_theme_fonts::ui_colors;
use crate::layer_menu_label::field_title;
use crate::real_survey::{MAX_LABEL_SIZE_PT, MIN_LABEL_SIZE_PT};

const RI_LABEL_SIZE_DRAFT_ID: &str = "ka_layer_label_size_draft";

impl StrataAppState {
    /// Renders compact label controls inside the Right Inspector `라벨 · 글자 설정` card.
    pub(super) fn render_ri_layer_label_card(&mut self, ui: &mut egui::Ui, modal_open: bool) {
        let card = self.layer_label_card_state();
        let weak_color = ui_colors::ink_muted();
        let border_color = ui_colors::border_strong();
        let Some(key) = card.key.clone() else {
            ui.label(RichText::new(&card.title).size(10.5).color(weak_color));
            return;
        };

        ui.push_id(("ri", &key), |ui| {
            // Row 1: Visibility toggle + optional area checkbox on one compact row.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let mut on = card.toggle_checked;
                let mut cb = ui.add_enabled(
                    card.toggle_enabled,
                    egui::Checkbox::new(&mut on, RichText::new(&card.toggle_label).size(10.5)),
                );
                if !card.reason.is_empty() {
                    cb = cb.on_hover_text(&card.reason).on_disabled_hover_text(&card.reason);
                }
                if cb.changed() {
                    if card.is_sheet_numbers {
                        self.toggle_sheet_numbers(&card.name);
                        self.is_dirty = true;
                    } else {
                        self.layer_label_set_visible(&key, &card.name, on);
                    }
                }
                if card.area_editable {
                    let mut area = card.show_area;
                    let area_cb = egui::Checkbox::new(&mut area, RichText::new("면적(㎡)").size(10.5));
                    if ui
                        .add_enabled(card.layer_visible, area_cb)
                        .on_hover_text("면적(㎡) 함께 표시")
                        .changed()
                    {
                        self.layer_label_area(&key);
                    }
                }
            });

            if !card.toggle_enabled && !card.reason.is_empty() {
                ui.add(egui::Label::new(RichText::new(&card.reason).size(10.0).color(weak_color)).wrap());
            }

            // Row 2: Field selector (when applicable).
            if card.field_editable {
                let placeholder = if card.needs_field { "표시할 내용 선택…" } else { "현재 설정 유지" };
                let shown = if card.active_field.is_empty() {
                    placeholder.to_owned()
                } else {
                    field_title(&card.active_field)
                };
                let mut picked = None;
                ui.add_enabled_ui(card.layer_visible, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("내용").size(10.5).color(weak_color));
                        let w = (ui.available_width() - 4.0).clamp(96.0, 220.0);
                        egui::ComboBox::from_id_salt(("ka_layer_label_field", "ri"))
                            .width(w)
                            .selected_text(RichText::new(shown).size(10.5))
                            .show_ui(ui, |ui| {
                                let _ = ui.selectable_label(card.active_field.is_empty(), placeholder);
                                for f in &card.fields {
                                    if ui.selectable_label(*f == card.active_field, field_title(f)).clicked() {
                                        picked = Some(f.clone());
                                    }
                                }
                            });
                    });
                });
                if let Some(field) = picked {
                    self.layer_label_field(&key, &field);
                }
            }

            // Row 3: Size + Color preset + Swatch + Halo checkbox on one single compact row.
            if card.styled {
                let draft_id = egui::Id::unique((RI_LABEL_SIZE_DRAFT_ID, "ri"));
                let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                let stored = ui.ctx().data(|d| d.get_temp::<(String, f64)>(draft_id));
                let mut pt = match stored {
                    Some((k, v)) if card.is_ref_vector && card.layer_visible && !escaped && k == key => v,
                    Some(_) => {
                        ui.ctx().data_mut(|d| d.remove::<(String, f64)>(draft_id));
                        card.size_pt
                    }
                    None => card.size_pt,
                };
                let mut picked_rgb = None;
                let preset_name = KA_LABEL_INKS
                    .iter()
                    .find(|(_, (r, g, b))| [*r, *g, *b] == card.color_rgb)
                    .map(|(n, _)| *n);
                let mut halo = card.halo;

                ui.add_enabled_ui(card.layer_visible, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if modal_open {
                            ui.label(RichText::new(format!("{pt:.1} pt")).size(10.5));
                        } else {
                            let drag = egui::DragValue::new(&mut pt)
                                .range(MIN_LABEL_SIZE_PT..=MAX_LABEL_SIZE_PT)
                                .speed(0.1)
                                .fixed_decimals(1)
                                .suffix(" pt")
                                .update_while_editing(false);
                            let resp = ui.add_sized([46.0, 20.0], drag).on_hover_text("라벨 글자 크기 (pt)");
                            if card.is_ref_vector {
                                if resp.dragged() && !escaped {
                                    ui.ctx().data_mut(|d| d.insert_temp(draft_id, (key.clone(), pt)));
                                } else {
                                    ui.ctx().data_mut(|d| d.remove::<(String, f64)>(draft_id));
                                    if !escaped && (resp.drag_stopped() || resp.lost_focus() || resp.changed()) {
                                        self.layer_label_set_size(&key, pt);
                                    }
                                }
                            } else if resp.changed() {
                                self.layer_label_set_size(&key, pt);
                            }
                        }

                        let combo_w = (ui.available_width() - 78.0).clamp(46.0, 92.0);
                        egui::ComboBox::from_id_salt(("ka_layer_label_color", "ri"))
                            .width(combo_w)
                            .selected_text(RichText::new(preset_name.unwrap_or("현재 색")).size(10.5))
                            .show_ui(ui, |ui| {
                                if preset_name.is_none() {
                                    let _ = ui.selectable_label(true, "현재 색");
                                }
                                for &(label, (r, g, b)) in &KA_LABEL_INKS {
                                    if ui.selectable_label([r, g, b] == card.color_rgb, label).clicked() {
                                        picked_rgb = Some([r, g, b]);
                                    }
                                }
                            });

                        let (sw, _) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
                        let fill = Color32::from_rgb(card.color_rgb[0], card.color_rgb[1], card.color_rgb[2]);
                        ui.painter().rect(sw, 2.0, fill, Stroke::new(1.0, border_color), egui::StrokeKind::Inside);

                        let halo_cb = egui::Checkbox::new(&mut halo, RichText::new("테두리").size(10.5));
                        if ui.add(halo_cb).on_hover_text("흰 테두리 (위성·지적 위에서 읽기)").changed() {
                            self.layer_label_set_halo(&key, halo);
                        }
                    });
                });
                if let Some(rgb) = picked_rgb {
                    self.layer_label_set_color(&key, rgb);
                }
            }
        });
    }
}
