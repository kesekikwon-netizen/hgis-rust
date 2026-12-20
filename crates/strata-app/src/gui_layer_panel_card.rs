//! 레이어 카드의 「표시 설정」 접이식 부분(`KaLayerInformationPanel.cpp`, `LayerLabelControls.cpp`)과 하단 파일함 카드.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Vec2};
use strata_types::schema::LegendGroup;

use crate::{
    app_state::StrataAppState,
    layer_menu_label::{describe_label, field_title, LabelSetting},
    layer_menu_model::MenuGeom,
    real_survey::{LabelCardState, LabelView, MAX_LABEL_SIZE_PT, MIN_LABEL_SIZE_PT},
    ref_vector::data::{LabelLook, Look},
    survey_area_setup::is_survey_area_key,
    survey_style::{label_ink, LabelRule, LABEL_HALO_MM, LABEL_HALO_RGBA, LABEL_SIZE_PT},
};

use super::gui_layer_panel_consts::{
    FILE_BTN_DESK_TIP, FILE_BTN_DOCS_TIP, FILE_BTN_DOWN_TIP, FILE_BTN_PC_TIP, FILE_BTN_PICK_TIP,
    FILE_BTN_UP_TIP, FILE_LIST_TIP, KA_LABEL_INKS, UX_FILE_DRAWER_HEIGHT,
};

const DISPLAY_OPEN_ID: &str = "ka_layer_display_settings_open";
const MUTED: Color32 = Color32::from_rgb(101, 109, 118);

pub(crate) fn is_display_settings_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::new(DISPLAY_OPEN_ID))).unwrap_or(false)
}
pub(crate) fn set_display_settings_open(ctx: &egui::Context, open: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(DISPLAY_OPEN_ID), open));
}

impl StrataAppState {
    fn mark_label_dirty(&mut self, changed: bool) -> bool {
        if changed { self.is_dirty = true; }
        changed
    }

    fn edit_ref_label(&mut self, key: &str, f: impl FnOnce(&mut LabelLook) -> bool) -> Option<bool> {
        let mut ll = self.ref_vectors.spec_of(key).and_then(|s| s.label)?;
        if !f(&mut ll) { return Some(false); }
        self.ref_vectors.set_label(key, Some(ll));
        Some(self.mark_label_dirty(true))
    }

    /// Computes the selected layer's `표시 설정` card state (`KaLayerInformationPanel.cpp:133-190`).
    pub(crate) fn layer_label_card_state(&self) -> LabelCardState {
        let default_pt = f64::from(LABEL_SIZE_PT);
        let sel = self.right_inspector.selected_layer_key.as_deref().filter(|v| !v.is_empty());
        let Some(entry) = sel.and_then(|v| self.left_layers.entries.iter().find(|e| e.label_ko == v).or_else(|| self.left_layers.entries.iter().find(|e| e.layer_key == v))) else { return LabelCardState::unselected(default_pt) };
        let (key, name) = (entry.layer_key.clone(), entry.label_ko.clone());
        let vis = self.home_map.real_survey.is_layer_visible(&name);
        if self.is_sheet_numbers_row(&key) {
            return LabelCardState::for_sheet_numbers(key, name, vis, self.sheet_numbers_on(&entry.label_ko), default_pt);
        }
        if let Some((spec, ll)) = self.ref_vectors.spec_of(&key).and_then(|sp| sp.label.map(|l| (sp, l))) {
            let cols = vec![ll.column.to_owned()];
            let info = describe_label(&LabelSetting::Field(ll.column.to_owned()), &cols, true, matches!(spec.look, Look::Polygons { .. }), &key, entry.group == LegendGroup::Cadastral);
            return LabelCardState::for_ref_label(key, name, vis, &info.caption, &ll);
        }
        let Some(input) = self.layer_menu_input(&key) else { return LabelCardState::unselected(default_pt) };
        let default_rgb = label_ink(&self.effective_label_rule(&key).unwrap_or(LabelRule::None));
        LabelCardState::from_menu_input(key, name, vis, input, self.home_map.real_survey.label_views.get(&entry.layer_key), default_pt, default_rgb)
    }

    /// Toggles a layer's labels (`LayerLabelControls::setVisible`, `LayerLabelControls.cpp:152-173`).
    pub(crate) fn layer_label_set_visible(&mut self, key: &str, name: &str, on: bool) -> bool {
        let Some(input) = self.layer_menu_input(key) else { return false };
        if !input.label.supported || input.labels_visible == on { return false; }
        if on && !input.has_labeling {
            let rule = if is_survey_area_key(key) && input.geom == Some(MenuGeom::Polygon) { LabelRule::Area2 } else if !input.label.field.is_empty() { LabelRule::Field(input.label.field) } else { return false };
            self.home_map.real_survey.label_views.entry(key.to_owned()).or_default().rule = Some(rule);
        }
        self.home_map.real_survey.label_visible.insert(name.to_owned(), on);
        self.mark_label_dirty(true)
    }

    /// Sets per-layer label font size in `1.0..=72.0` pt (`LayerOps::setLabelFontSize`, `LabelOps.cpp:130-150`).
    pub(crate) fn layer_label_set_size(&mut self, key: &str, pt: f64) -> bool {
        let Some(tenths) = LabelView::size_tenths_from_pt(pt) else { return false };
        if let Some(res) = self.edit_ref_label(key, |ll| if LabelView::size_tenths_from_pt(f64::from(ll.size_pt)) == Some(tenths) { false } else { ll.size_pt = f32::from(tenths) / 10.0; true }) { return res; }
        let changed = LabelView::set_size_pt(&mut self.home_map.real_survey.label_views, key, pt, f64::from(LABEL_SIZE_PT));
        self.mark_label_dirty(changed)
    }

    /// Sets per-layer label ink color (`LayerOps::setLabelColor`, `LabelOps.cpp:167-175`).
    pub(crate) fn layer_label_set_color(&mut self, key: &str, rgb: [u8; 3]) -> bool {
        if let Some(res) = self.edit_ref_label(key, |ll| if ll.ink == rgb { false } else { ll.ink = rgb; true }) { return res; }
        let default_rgb = label_ink(&self.effective_label_rule(key).unwrap_or(LabelRule::None));
        let changed = LabelView::set_color_rgb(&mut self.home_map.real_survey.label_views, key, rgb, default_rgb);
        self.mark_label_dirty(changed)
    }

    /// Sets per-layer white halo toggle (`LayerOps::setLabelHalo`, `LabelOps.cpp:181-190`).
    pub(crate) fn layer_label_set_halo(&mut self, key: &str, on: bool) -> bool {
        if let Some(res) = self.edit_ref_label(key, |ll| {
            if (ll.halo_mm > 0.0 && ll.halo[3] > 0) == on { return false; }
            ll.halo_mm = if !on { 0.0 } else if ll.halo_mm > 0.0 { ll.halo_mm } else { LABEL_HALO_MM };
            if on && ll.halo[3] == 0 { ll.halo = LABEL_HALO_RGBA; }
            true
        }) { return res; }
        let changed = LabelView::set_halo(&mut self.home_map.real_survey.label_views, key, on);
        self.mark_label_dirty(changed)
    }

    /// `KaLayerInformationPanel.cpp:42-190` — 「표시 설정」 접이식 머리글과 내용.
    pub(crate) fn paint_layer_display_settings(&mut self, ui: &mut egui::Ui) {
        ui.add_space(2.0);
        let open = is_display_settings_open(ui.ctx());
        let header = if open { "▼ 표시 설정" } else { "▶ 표시 설정" };
        if ui.add(egui::Label::new(RichText::new(header).size(11.5).color(Color32::from_rgb(80, 79, 74))).sense(egui::Sense::click())).clicked() {
            set_display_settings_open(ui.ctx(), !open);
        }
        if !is_display_settings_open(ui.ctx()) { return; }
        let card = self.layer_label_card_state();
        egui::ScrollArea::vertical().id_salt("ka_layer_display_settings_scroll").max_height(170.0).show(ui, |ui| {
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(&card.title).size(11.0).strong()).wrap());
            let mut on = card.toggle_checked;
            if ui.add_enabled(card.toggle_enabled, egui::Checkbox::new(&mut on, RichText::new(&card.toggle_label).size(11.0)).indeterminate(card.tristate)).changed() {
                if let Some(key) = card.key.as_deref() {
                    if card.is_sheet_numbers { self.toggle_sheet_numbers(&card.name); self.is_dirty = true; } else { self.layer_label_set_visible(key, &card.name, on); }
                }
            }
            if !card.reason.is_empty() { ui.add(egui::Label::new(RichText::new(&card.reason).size(10.5).color(MUTED)).wrap()); }
            let Some(key) = card.key.as_deref() else { return };
            if card.field_editable {
                let placeholder = if card.needs_field { "표시할 내용 선택…" } else { "현재 설정 유지" };
                let shown = if card.active_field.is_empty() { placeholder.to_owned() } else { field_title(&card.active_field) };
                let mut picked = None;
                ui.add_enabled_ui(card.layer_visible, |ui| ui.horizontal(|ui| {
                    ui.label(RichText::new("내용").size(11.0));
                    egui::ComboBox::from_id_salt("ka_layer_label_field").width(150.0).selected_text(RichText::new(shown).size(11.0)).show_ui(ui, |ui| {
                        let _ = ui.selectable_label(card.active_field.is_empty(), placeholder);
                        for f in &card.fields { if ui.selectable_label(*f == card.active_field, field_title(f)).clicked() { picked = Some(f.clone()); } }
                    });
                }));
                if let Some(field) = picked { self.layer_label_field(key, &field); }
            }
            if card.area_editable {
                let mut area = card.show_area;
                if ui.add_enabled(card.layer_visible, egui::Checkbox::new(&mut area, RichText::new("면적(㎡) 함께 표시").size(11.0))).changed() { self.layer_label_area(key); }
            }
            if card.styled {
                let (mut pt, mut picked_rgb) = (card.size_pt, None);
                let preset_name = KA_LABEL_INKS.iter().find(|(_, (r, g, b))| [*r, *g, *b] == card.color_rgb).map(|(n, _)| *n);
                ui.add_enabled_ui(card.layer_visible, |ui| ui.horizontal(|ui| {
                    ui.label(RichText::new("크기").size(11.0));
                    let resp = ui.add(egui::DragValue::new(&mut pt).range(MIN_LABEL_SIZE_PT..=MAX_LABEL_SIZE_PT).speed(0.1).fixed_decimals(1).suffix(" pt").update_while_editing(false));
                    if if card.is_ref_vector { resp.drag_stopped() || resp.lost_focus() || (!resp.dragged() && resp.changed()) } else { resp.changed() } { self.layer_label_set_size(key, pt); }
                    ui.label(RichText::new("글자 색").size(11.0));
                    egui::ComboBox::from_id_salt("ka_layer_label_color").width(104.0).selected_text(RichText::new(preset_name.unwrap_or("현재 색")).size(11.0)).show_ui(ui, |ui| {
                        if preset_name.is_none() { let _ = ui.selectable_label(true, "현재 색"); }
                        for &(label, (r, g, b)) in &KA_LABEL_INKS { if ui.selectable_label([r, g, b] == card.color_rgb, label).clicked() { picked_rgb = Some([r, g, b]); } }
                    });
                    let (sw, _) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), egui::Sense::hover());
                    ui.painter().rect_filled(sw, 2.0, Color32::from_rgb(card.color_rgb[0], card.color_rgb[1], card.color_rgb[2]));
                }));
                if let Some(rgb) = picked_rgb { self.layer_label_set_color(key, rgb); }
                let mut halo = card.halo;
                if ui.add_enabled(card.layer_visible, egui::Checkbox::new(&mut halo, RichText::new("흰 테두리 (위성·지적 위에서 읽기)").size(11.0))).changed() { self.layer_label_set_halo(key, halo); }
            }
        });
    }

    /// KaFileBrowserPanel.cpp:92-136 - 하단 파일함 카드(폴더 단추·목록 칸).
    pub(crate) fn paint_file_drawer(&mut self, ui: &mut egui::Ui, panel_w: f32) {
        // 2. 왼쪽 하단 파일함 카드 (w=351, h=168)
        let file_card_h = UX_FILE_DRAWER_HEIGHT.min(ui.available_height().max(140.0));
        let (file_card_rect, _) = ui.allocate_exact_size(
            Vec2::new(panel_w, file_card_h),
            egui::Sense::hover(),
        );
        let mut f_ui = ui.new_child(egui::UiBuilder::new().max_rect(file_card_rect));
        f_ui.vertical(|ui| {
            ui.label(egui::RichText::new("파일함").size(13.0).strong());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                // KaFileBrowserPanel.cpp:92-111 — 여섯 폴더 단추의 안내말과 갈 곳(눌렀을 때만 찾는다).
                // 「내 PC」는 C++ 이 드라이브 목록을 보이지만 파일함이 아직 드라이브 목록을 못 그려 홈 폴더로 간다.
                for (t, tip) in [("내 PC", FILE_BTN_PC_TIP), ("바탕화면", FILE_BTN_DESK_TIP), ("문서", FILE_BTN_DOCS_TIP)] {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(t).size(11.5))
                                .frame(false),
                        )
                        .on_hover_text(tip)
                        .clicked()
                    {
                        let target = match t {
                            "내 PC" => Some(crate::user_settings::home_path()),
                            "바탕화면" => Some(crate::user_settings::resolved_desktop_path()),
                            _ => crate::user_settings::documents_path(),
                        };
                        if let Some(dir) = target {
                            self.home_map.real_survey.file_browser_dir = dir;
                            self.home_map.real_survey.refresh_file_browser();
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for (t, tip) in [("내려받기", FILE_BTN_DOWN_TIP), ("폴더 직접 찾기", FILE_BTN_PICK_TIP)] {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(t).size(11.5))
                                .frame(false),
                        )
                        .on_hover_text(tip)
                        .clicked()
                    {
                        let target = if t == "내려받기" {
                            Some(crate::user_settings::downloads_path())
                        } else {
                            // :280-287 pickFolder — 지금 폴더에서 「조사 데이터 폴더 선택」.
                            rfd::FileDialog::new()
                                .set_title("조사 데이터 폴더 선택")
                                .set_directory(&self.home_map.real_survey.file_browser_dir)
                                .pick_folder()
                        };
                        if let Some(dir) = target {
                            self.home_map.real_survey.file_browser_dir = dir;
                            self.home_map.real_survey.refresh_file_browser();
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let up_b = egui::Button::new(egui::RichText::new("상위").size(11.5))
                        .fill(Color32::from_rgb(229, 224, 212))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(185, 182, 172)))
                        .corner_radius(5.0)
                        .min_size(Vec2::new(42.0, 22.0));
                    if ui.add(up_b).on_hover_text(FILE_BTN_UP_TIP).clicked() {
                        if let Some(parent) = self
                            .home_map
                            .real_survey
                            .file_browser_dir
                            .parent()
                            .map(PathBuf::from)
                        {
                            self.home_map.real_survey.file_browser_dir = parent;
                            self.home_map.real_survey.refresh_file_browser();
                        }
                    }
                });
            });
            let box_w = ui.available_width();
            let box_h = (file_card_rect.bottom() - ui.cursor().top() - 2.0).max(86.0);
            let (box_r, box_resp) =
                ui.allocate_exact_size(Vec2::new(box_w, box_h), egui::Sense::hover());
            // KaFileBrowserPanel.cpp:136 — 목록 칸에 끌어 넣으면 레이어가 된다
            box_resp.on_hover_text(FILE_LIST_TIP);
            let bp = ui.painter_at(box_r);
            bp.rect_filled(box_r, 4.0, Color32::WHITE);
            bp.rect_stroke(
                box_r,
                4.0,
                Stroke::new(1.0, Color32::from_rgb(185, 182, 172)),
                egui::StrokeKind::Middle,
            );
            for (fi, (fname, fpath, is_dir)) in self
                .home_map
                .real_survey
                .file_browser_entries
                .clone()
                .iter()
                .take(5)
                .enumerate()
            {
                let row_r = Rect::from_min_size(
                    Pos2::new(box_r.left() + 4.0, box_r.top() + 3.0 + fi as f32 * 18.0),
                    Vec2::new(box_w - 8.0, 17.0),
                );
                let prefix = if *is_dir { "📁 " } else { "📄 " };
                bp.text(
                    Pos2::new(row_r.left() + 4.0, row_r.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!("{prefix}{fname}"),
                    egui::FontId::proportional(11.0),
                    Color32::from_rgb(45, 44, 41),
                );
                let row = ui.interact(row_r, ui.id().with(("fb_entry", fi)), egui::Sense::click());
                if *is_dir && row.clicked() {
                    self.home_map.real_survey.file_browser_dir = fpath.clone();
                    self.home_map.real_survey.refresh_file_browser();
                } else if !*is_dir && row.double_clicked() {
                    // KaFileBrowserPanel `fileActivated` (a double click): the file on the map (user_files.rs).
                    self.activate_drawer_file(fpath);
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "gui_layer_panel_card_tests.rs"]
mod tests;
