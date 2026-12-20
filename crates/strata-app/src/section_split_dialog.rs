//! Section split dialog UI (`target/cpp-ref/src/app/MainWindowEditing.cpp:1282-1365`).

use eframe::egui;

use super::{
    SECTION_SPLIT_INFO, SECTION_SPLIT_NEED_LAYERS, SECTION_SPLIT_TITLE,
};
use crate::app_state::StrataAppState;

#[derive(Debug, Clone)]
struct SectionSplitDialogState {
    all_keys: Vec<(String, String)>,
    poly_keys: Vec<(String, String)>,
    target_idx: usize,
    boundary_idx: usize,
}

fn dialog_id() -> egui::Id {
    egui::Id::new("ka_section_split_dialog")
}

impl StrataAppState {
    /// Open the section-split dialog (`MainWindowEditing.cpp:1282-1350`).
    pub(crate) fn open_section_split_dialog(&mut self, ctx: &egui::Context) {
        let all_keys: Vec<(String, String)> = self
            .survey_tables
            .iter()
            .map(|t| (t.table.clone(), self.layer_label_of(&t.table)))
            .collect();
        let poly_keys: Vec<(String, String)> = self
            .survey_tables
            .iter()
            .filter(|t| t.geometry_type.to_ascii_uppercase().contains("POLYGON"))
            .map(|t| (t.table.clone(), self.layer_label_of(&t.table)))
            .collect();
        if all_keys.len() < 2 || poly_keys.is_empty() {
            self.show_status_message(SECTION_SPLIT_NEED_LAYERS);
            return;
        }
        let current_key = self.current_legend_layer().map(|e| e.layer_key.clone());
        let target_idx = current_key
            .as_deref()
            .and_then(|ck| all_keys.iter().position(|(k, _)| k == ck))
            .unwrap_or(0);
        let boundary_idx = poly_keys
            .iter()
            .position(|(_, name)| {
                name.contains("바운더리") || name.contains("구역") || name.contains("허가")
            })
            .unwrap_or(0);
        ctx.data_mut(|d| {
            d.insert_temp(
                dialog_id(),
                SectionSplitDialogState {
                    all_keys,
                    poly_keys,
                    target_idx,
                    boundary_idx,
                },
            );
        });
    }

    /// Render the section-split modal dialog when open.
    pub(crate) fn render_section_split_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = ctx.data(|d| d.get_temp::<SectionSplitDialogState>(dialog_id()))
        else {
            return;
        };
        let (mut run, mut cancel) = (false, false);
        egui::Window::new(SECTION_SPLIT_TITLE)
            .id(egui::Id::new("ka_section_split_window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(SECTION_SPLIT_INFO);
                ui.add_space(6.0);
                egui::Grid::new("ka_section_split_grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("자를 대상 레이어:");
                        let t_label = state
                            .all_keys
                            .get(state.target_idx)
                            .map_or("", |(_, l)| l.as_str());
                        egui::ComboBox::from_id_salt("ka_section_split_target")
                            .selected_text(t_label)
                            .show_ui(ui, |ui| {
                                for (i, (_, label)) in state.all_keys.iter().enumerate() {
                                    ui.selectable_value(&mut state.target_idx, i, label);
                                }
                            });
                        ui.end_row();
                        ui.label("기준 바운더리:");
                        let b_label = state
                            .poly_keys
                            .get(state.boundary_idx)
                            .map_or("", |(_, l)| l.as_str());
                        egui::ComboBox::from_id_salt("ka_section_split_boundary")
                            .selected_text(b_label)
                            .show_ui(ui, |ui| {
                                for (i, (_, label)) in state.poly_keys.iter().enumerate() {
                                    ui.selectable_value(&mut state.boundary_idx, i, label);
                                }
                            });
                        ui.end_row();
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    run = ui.button("분리 실행").clicked();
                    cancel = ui.button("취소").clicked();
                });
                cancel |= ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        if run {
            let target = state.all_keys.get(state.target_idx).map(|(k, _)| k.clone());
            let boundary = state.poly_keys.get(state.boundary_idx).map(|(k, _)| k.clone());
            ctx.data_mut(|d| d.remove::<SectionSplitDialogState>(dialog_id()));
            if let (Some(t), Some(b)) = (target, boundary) {
                if let Err(err) = self.clip_layer_by_boundary(&t, &b) {
                    self.show_status_message(err);
                }
            }
        } else if cancel {
            ctx.data_mut(|d| d.remove::<SectionSplitDialogState>(dialog_id()));
        } else {
            ctx.data_mut(|d| d.insert_temp(dialog_id(), state));
        }
    }
}
