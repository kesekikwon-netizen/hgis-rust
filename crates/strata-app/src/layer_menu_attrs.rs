//! 「도형 속성」 layer context menu action (`layer.attributes`).
//! Mirrors `target/cpp-ref/src/app/MainWindowEditing.cpp:332-411` (`editCurrentLayerAttributes`):
//! validates the vector layer and feature count, opens `open_feature_record` directly for a single
//! feature, or shows a selectable attribute table modal when the layer has multiple features.

use eframe::egui::{self, Color32, RichText, Vec2};

use crate::app_state::StrataAppState;

use super::ui_state::{with_ui_state, AttrPickerRow, AttrPickerState};

const SUMMARY_FIELDS: [&str; 5] = ["feature_no", "kind", "survey_name", "point_id", "section_id"];

fn build_picker_row(fid: i64, attrs: &std::collections::BTreeMap<String, String>) -> AttrPickerRow {
    let mut parts = vec![format!("#{fid}")];
    for field in SUMMARY_FIELDS {
        if let Some(val) = attrs.get(field).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            parts.push(val.to_owned());
        }
    }
    let get = |k: &str| attrs.get(k).map(|s| s.trim().to_owned()).unwrap_or_default();
    AttrPickerRow {
        fid,
        summary: parts.join("  "),
        kind: get("kind"),
        period: get("period"),
        note: get("note"),
    }
}

/// Opens the feature record editor (1 feature) or attribute picker modal (>1 features).
pub(crate) fn open_layer_attributes(app: &mut StrataAppState, key: &str) {
    let Some(entry) = app.left_layers.entries.iter().find(|e| e.layer_key == key).cloned() else {
        app.show_status_message("벡터 레이어(조사구역·유구 등)를 선택한 뒤 다시 실행하세요.");
        return;
    };
    let Some(table) = app.survey_tables.iter().find(|t| t.table == key) else {
        app.show_status_message("벡터 레이어(조사구역·유구 등)를 선택한 뒤 다시 실행하세요.");
        return;
    };
    if table.layer.features.is_empty() {
        app.show_status_message(format!(
            "「{}」에 도형이 없습니다. 먼저 그리기로 도형을 만든 뒤 속성을 입력하세요.",
            entry.label_ko
        ));
        return;
    }
    if table.layer.features.len() == 1 {
        let fid = table.layer.features[0].fid;
        app.open_feature_record(key, fid);
        return;
    }
    let rows: Vec<AttrPickerRow> = table
        .layer
        .features
        .iter()
        .map(|f| build_picker_row(f.fid, &f.attributes))
        .collect();
    with_ui_state(app, |st| {
        st.attr_picker = Some(AttrPickerState {
            layer_key: key.to_owned(),
            layer_name: entry.label_ko,
            rows,
            selected_idx: 0,
        });
    });
}

/// Renders the attribute picker / feature list modal when open.
pub(crate) fn render_attr_picker(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(mut picker) = with_ui_state(app, |st| st.attr_picker.clone()) else {
        return;
    };
    let mut open_fid: Option<i64> = None;
    let mut close = false;
    let title = format!("도형 선택 — {}", picker.layer_name);
    egui::Window::new(title)
        .id(egui::Id::new("ka_layer_attr_picker"))
        .order(egui::Order::Foreground)
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(format!("속성을 편집할 도형 ({}개):", picker.rows.len()));
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .id_salt("ka_layer_attr_picker_scroll")
                .max_height(320.0)
                .show(ui, |ui| {
                    egui::Grid::new("ka_layer_attr_picker_grid")
                        .num_columns(4)
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("도형").strong());
                            ui.label(RichText::new("유구종류").strong());
                            ui.label(RichText::new("시대").strong());
                            ui.label(RichText::new("비고").strong());
                            ui.end_row();
                            for (i, row) in picker.rows.iter().enumerate() {
                                let selected = picker.selected_idx == i;
                                let resp = ui.selectable_label(selected, &row.summary);
                                if resp.clicked() {
                                    picker.selected_idx = i;
                                }
                                if resp.double_clicked() {
                                    open_fid = Some(row.fid);
                                }
                                ui.label(&row.kind);
                                ui.label(&row.period);
                                ui.label(&row.note);
                                ui.end_row();
                            }
                        });
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let edit_btn = egui::Button::new(
                    RichText::new("속성 편집").color(Color32::WHITE),
                )
                .fill(Color32::from_rgb(181, 87, 58));
                if ui.add(edit_btn).clicked() {
                    if let Some(row) = picker.rows.get(picker.selected_idx) {
                        open_fid = Some(row.fid);
                    }
                }
                if ui.button("취소").clicked() {
                    close = true;
                }
            });
        });
    close |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if let Some(fid) = open_fid {
        let key = picker.layer_key;
        with_ui_state(app, |st| st.attr_picker = None);
        app.open_feature_record(&key, fid);
    } else if close {
        with_ui_state(app, |st| st.attr_picker = None);
    } else {
        with_ui_state(app, |st| st.attr_picker = Some(picker));
    }
}

#[cfg(test)]
pub(crate) fn attr_picker_state_for_test(app: &StrataAppState) -> Option<AttrPickerState> {
    with_ui_state(app, |st| st.attr_picker.clone())
}
