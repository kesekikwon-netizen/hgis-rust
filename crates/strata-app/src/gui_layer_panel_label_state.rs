//! State model and form rows for the left layer-panel `표시 설정` card
//! (`target/cpp-ref/src/app/KaLayerInformationPanel.cpp:70-190`, `src/core/LayerLabelControls.cpp:85-150`).

use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use strata_types::schema::LegendGroup;

use crate::app_state::picture_layers::PICTURE_PREFIX;
use crate::app_state::StrataAppState;
use crate::gui_layer_panel::KA_LABEL_INKS;
use crate::layer_menu_label::{describe_label, LabelSetting};
use crate::layer_menu_model::LayerMenuInput;
use crate::real_survey::{LabelView, MAX_LABEL_SIZE_PT, MIN_LABEL_SIZE_PT};
use crate::ref_vector::data::{LabelLook, Look};
use crate::survey_style::{label_ink, LabelRule, LABEL_SIZE_PT};

const SIZE_DRAFT_ID: &str = "ka_layer_label_size_draft";
const UNSELECTED_LABEL_TITLE: &str = "도면을 선택하면 표시 설정이 나옵니다.";
const HIDDEN_LABEL_REASON: &str = "도면 또는 상위 그룹이 꺼져 있습니다. 글자 설정은 기억합니다.";
const RASTER_LABEL_REASON: &str =
    "이미지에 포함된 글자는 따로 숨길 수 없습니다. 색상 범례는 도면에서 설정합니다.";
const REF_LABEL_TOGGLE_REASON: &str = "참조 지도의 글자 표시 여부는 도면에서 관리합니다.";
const DEFAULT_INK_RGB: [u8; 3] = [31, 35, 40];

/// Snapshot of the selected layer's `표시 설정` card (`KaLayerInformationPanel.cpp:133-190`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LabelCardState {
    pub(crate) key: Option<String>,
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) toggle_label: String,
    pub(crate) toggle_checked: bool,
    pub(crate) toggle_enabled: bool,
    pub(crate) reason: String,
    pub(crate) layer_visible: bool,
    pub(crate) is_ref_vector: bool,
    pub(crate) is_sheet_numbers: bool,
    pub(crate) needs_field: bool,
    pub(crate) field_editable: bool,
    pub(crate) area_editable: bool,
    pub(crate) show_area: bool,
    pub(crate) styled: bool,
    pub(crate) fields: Vec<String>,
    pub(crate) active_field: String,
    pub(crate) size_pt: f64,
    pub(crate) color_rgb: [u8; 3],
    pub(crate) halo: bool,
}

impl LabelCardState {
    fn unselected(default_pt: f64) -> Self {
        Self {
            title: UNSELECTED_LABEL_TITLE.to_owned(),
            toggle_label: "글자 표시".to_owned(),
            size_pt: default_pt,
            color_rgb: DEFAULT_INK_RGB,
            halo: true,
            ..Self::default()
        }
    }

    fn for_raster(key: String, name: String, vis: bool, default_pt: f64) -> Self {
        Self {
            key: Some(key),
            title: format!("{name} · 표시 설정"),
            name,
            toggle_label: "글자 표시".to_owned(),
            reason: if vis { RASTER_LABEL_REASON } else { HIDDEN_LABEL_REASON }.to_owned(),
            layer_visible: vis,
            size_pt: default_pt,
            color_rgb: DEFAULT_INK_RGB,
            halo: true,
            ..Self::default()
        }
    }

    fn for_sheet_numbers(key: String, name: String, vis: bool, checked: bool, default_pt: f64) -> Self {
        Self {
            key: Some(key),
            title: format!("{name} · 표시 설정"),
            name,
            toggle_label: "번호 표시".to_owned(),
            toggle_checked: checked,
            toggle_enabled: vis,
            reason: if vis { "번호만 켜고 끕니다. 도형은 유지됩니다." } else { HIDDEN_LABEL_REASON }.to_owned(),
            layer_visible: vis,
            is_sheet_numbers: true,
            size_pt: default_pt,
            color_rgb: DEFAULT_INK_RGB,
            halo: true,
            ..Self::default()
        }
    }

    fn for_ref_label(key: String, name: String, vis: bool, caption: &str, ll: &LabelLook) -> Self {
        Self {
            key: Some(key),
            title: format!("{name} · 표시 설정"),
            name,
            toggle_label: format!("{caption} 표시"),
            toggle_checked: true,
            reason: if vis { REF_LABEL_TOGGLE_REASON } else { HIDDEN_LABEL_REASON }.to_owned(),
            layer_visible: vis,
            is_ref_vector: true,
            styled: true,
            size_pt: f64::from(ll.size_pt).clamp(MIN_LABEL_SIZE_PT, MAX_LABEL_SIZE_PT),
            color_rgb: ll.ink,
            halo: ll.halo_mm > 0.0 && ll.halo[3] > 0,
            ..Self::default()
        }
    }

    fn from_menu_input(
        key: String,
        name: String,
        vis: bool,
        input: LayerMenuInput,
        view: Option<&LabelView>,
        default_pt: f64,
        default_rgb: [u8; 3],
    ) -> Self {
        let supported = input.label.supported;
        let reason = if !vis {
            HIDDEN_LABEL_REASON.to_owned()
        } else if !input.label.reason.is_empty() {
            input.label.reason
        } else if supported {
            format!("{}만 켜고 끕니다. 도형은 유지됩니다.", input.label.caption)
        } else {
            String::new()
        };
        let toggle_label = if supported { format!("{} 표시", input.label.caption) } else { "글자 표시".to_owned() };
        Self {
            key: Some(key),
            title: format!("{name} · 표시 설정"),
            name,
            toggle_label,
            toggle_checked: input.labels_visible,
            toggle_enabled: vis && supported,
            reason,
            layer_visible: vis,
            is_ref_vector: false,
            is_sheet_numbers: false,
            needs_field: input.label.needs_field,
            field_editable: input.vector && input.label.field_editable && !input.fields.is_empty(),
            area_editable: input.vector && input.label.area_editable,
            show_area: input.show_area,
            styled: input.vector && input.has_labeling && supported,
            fields: input.fields,
            active_field: input.label.field,
            size_pt: view
                .map_or(input.label_size_pt, |v| v.size_pt(default_pt))
                .clamp(MIN_LABEL_SIZE_PT, MAX_LABEL_SIZE_PT),
            color_rgb: view.and_then(|v| v.color_rgb).unwrap_or(default_rgb),
            halo: view.and_then(|v| v.halo).unwrap_or(true),
        }
    }
}

/// Maps reference vector layers to C++ `LayerLabelControls::describe` captions (`:139, 146`).
fn ref_label_caption(key: &str, group: LegendGroup, look: &Look, column: &str) -> String {
    if key.starts_with(crate::heritage_run::KEY_PREFIX) {
        return "유적명".to_owned();
    }
    if key == "ref_soil" {
        return "지형명".to_owned();
    }
    if let Some(cap) = crate::ref_vector::map::soil_topics::label_caption_for_soil_or_dem_landform(key) {
        return cap.to_owned();
    }
    let cols = vec![column.to_owned()];
    describe_label(
        &LabelSetting::Field(column.to_owned()),
        &cols,
        true,
        matches!(look, Look::Polygons { .. }),
        key,
        group == LegendGroup::Cadastral,
    )
    .caption
}

impl StrataAppState {
    /// Computes the selected layer's `표시 설정` card state (`KaLayerInformationPanel.cpp:133-190`).
    pub(crate) fn layer_label_card_state(&self) -> LabelCardState {
        let default_pt = f64::from(LABEL_SIZE_PT);
        let sel = self.right_inspector.selected_layer_key.as_deref().filter(|v| !v.is_empty());
        let Some(entry) = sel.and_then(|v| {
            self.left_layers
                .entries
                .iter()
                .find(|e| e.label_ko == v)
                .or_else(|| self.left_layers.entries.iter().find(|e| e.layer_key == v))
        }) else {
            return LabelCardState::unselected(default_pt);
        };
        let (key, name) = (entry.layer_key.clone(), entry.label_ko.clone());
        let vis = self.home_map.real_survey.is_layer_visible(&name);
        if key.starts_with(PICTURE_PREFIX) {
            return LabelCardState::for_raster(key, name, vis, default_pt);
        }
        if self.is_sheet_numbers_row(&key) {
            let checked = self.sheet_numbers_on(&entry.label_ko);
            return LabelCardState::for_sheet_numbers(key, name, vis, checked, default_pt);
        }
        if let Some((spec, ll)) = self.ref_vectors.spec_of(&key).and_then(|sp| sp.label.map(|l| (sp, l))) {
            let caption = ref_label_caption(&key, entry.group, &spec.look, ll.column);
            return LabelCardState::for_ref_label(key, name, vis, &caption, &ll);
        }
        let Some(input) = self.layer_menu_input(&key) else {
            return LabelCardState::unselected(default_pt);
        };
        let default_rgb = label_ink(&self.effective_label_rule(&key).unwrap_or(LabelRule::None));
        let view = self.home_map.real_survey.label_views.get(&entry.layer_key);
        LabelCardState::from_menu_input(key, name, vis, input, view, default_pt, default_rgb)
    }

    pub(super) fn paint_label_style_rows(
        &mut self, ui: &mut egui::Ui, key: &str, card: &LabelCardState, border_color: Color32, host: &str,
    ) {
        let draft_id = if host == "left" { egui::Id::unique(SIZE_DRAFT_ID) } else { egui::Id::unique((SIZE_DRAFT_ID, host)) };
        let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let stored_draft = ui.ctx().data(|d| d.get_temp::<(String, f64)>(draft_id));
        let mut pt = match stored_draft {
            Some((k, v)) if card.is_ref_vector && card.layer_visible && !escaped && k == key => v,
            Some(_) => { ui.ctx().data_mut(|d| d.remove::<(String, f64)>(draft_id)); card.size_pt }
            None => card.size_pt,
        };
        let mut picked_rgb = None;
        let preset_name = KA_LABEL_INKS.iter().find(|(_, (r, g, b))| [*r, *g, *b] == card.color_rgb).map(|(n, _)| *n);
        ui.add_enabled_ui(card.layer_visible, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("크기").size(11.0));
                if host == "ri" && self.modal_window_open() {
                    ui.label(RichText::new(format!("{pt:.1} pt")).size(11.0));
                } else {
                    let drag = egui::DragValue::new(&mut pt)
                        .range(MIN_LABEL_SIZE_PT..=MAX_LABEL_SIZE_PT)
                        .speed(0.1).fixed_decimals(1).suffix(" pt").update_while_editing(false);
                    let resp = ui.add(drag);
                    if card.is_ref_vector {
                        if resp.dragged() && !escaped {
                            ui.ctx().data_mut(|d| d.insert_temp(draft_id, (key.to_owned(), pt)));
                        } else {
                            ui.ctx().data_mut(|d| d.remove::<(String, f64)>(draft_id));
                            if !escaped && (resp.drag_stopped() || resp.lost_focus() || resp.changed()) {
                                self.layer_label_set_size(key, pt);
                            }
                        }
                    } else if resp.changed() {
                        self.layer_label_set_size(key, pt);
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("글자 색").size(11.0));
                let color_salt = if host == "left" { egui::IdSalt::new("ka_layer_label_color") } else { egui::IdSalt::new(("ka_layer_label_color", host)) };
                let color_w = (ui.available_width() - 68.0).clamp(72.0, 120.0);
                egui::ComboBox::from_id_salt(color_salt)
                    .width(color_w)
                    .selected_text(RichText::new(preset_name.unwrap_or("현재 색")).size(11.0))
                    .show_ui(ui, |ui| {
                        if preset_name.is_none() { let _ = ui.selectable_label(true, "현재 색"); }
                        for &(label, (r, g, b)) in &KA_LABEL_INKS {
                            if ui.selectable_label([r, g, b] == card.color_rgb, label).clicked() {
                                picked_rgb = Some([r, g, b]);
                            }
                        }
                    });
                let (sw, _) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), egui::Sense::hover());
                let fill = Color32::from_rgb(card.color_rgb[0], card.color_rgb[1], card.color_rgb[2]);
                ui.painter().rect(sw, 2.0, fill, Stroke::new(1.0, border_color), egui::StrokeKind::Inside);
            });
        });
        if let Some(rgb) = picked_rgb { self.layer_label_set_color(key, rgb); }
        let mut halo = card.halo;
        let cb = egui::Checkbox::new(&mut halo, RichText::new("흰 테두리 (위성·지적 위에서 읽기)").size(11.0));
        if ui.add_enabled(card.layer_visible, cb).changed() { self.layer_label_set_halo(key, halo); }
    }
}
