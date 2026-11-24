//! Map-frame context menu, target/cpp-ref/src/app/KaDrawingStudio.cpp:318-350,1681-1685.
use crate::app_state::StrataAppState;
use eframe::egui::{self, Rect};

enum Action {
    Adjust,
    Center,
    FinishAdjust,
    UndoPoint,
    FinishPoints,
}

impl StrataAppState {
    pub(crate) fn open_sheet_context_menu(&mut self, ui: &egui::Ui, desk: Rect, map: Rect) {
        if !ui.is_enabled()
            || self.modal_window_open()
            || self.modals.active.is_some()
            || self.drawing.rail_pointer_owns
        {
            return;
        }
        if ui.rect_contains_pointer(desk) && ui.input(|i| i.pointer.any_pressed()) {
            self.home_map.legend_focus = false;
        }
        if ui.rect_contains_pointer(map) && ui.input(|i| i.pointer.secondary_clicked()) {
            self.drawing.context_menu_pos = ui.input(|i| i.pointer.interact_pos());
        }
    }

    pub(crate) fn paint_sheet_context_menu(&mut self, ui: &egui::Ui) {
        if !ui.is_enabled() || self.modal_window_open() || self.modals.active.is_some() {
            self.drawing.context_menu_pos = None;
            return;
        }
        let Some(at) = self.drawing.context_menu_pos else {
            return;
        };
        let mut chosen = None;
        let shown = egui::Area::new(egui::Id::new("drawing_map_context_menu"))
            .fixed_pos(at)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    if self.drawing.coord_callout_mode {
                        if ui.button("마지막 점 지우기").clicked() {
                            chosen = Some(Action::UndoPoint);
                        }
                        if ui.button("점찍기 끝").clicked() {
                            chosen = Some(Action::FinishPoints);
                        }
                    } else {
                        if ui.button("지도 조정").clicked() {
                            chosen = Some(Action::Adjust);
                        }
                        if ui.button("그린 것 가운데로").clicked() {
                            chosen = Some(Action::Center);
                        }
                        if self.drawing.map_adjust_active {
                            ui.separator();
                            if ui.button("지도조정끝").clicked() {
                                chosen = Some(Action::FinishAdjust);
                            }
                        }
                    }
                });
            });
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        // Dismiss on the next outside press, not the release that opened it (target/cpp-ref/src/app/KaDrawingStudio.cpp:330-349).
        let outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !shown.response.rect.contains(p))
        });
        // The menu owns these keys even in its closing frame (target/cpp-ref/src/app/KaDrawingStudio.cpp:330-349).
        crate::gui_shell::consume_canvas_keys(ui);
        if chosen.is_some() || escape || outside {
            self.drawing.context_menu_pos = None;
        }
        match chosen {
            Some(Action::Adjust) => self.begin_sheet_map_adjust(),
            Some(Action::Center) => self.center_layer_in_sheet(),
            Some(Action::FinishAdjust) => {
                self.end_sheet_map_adjust();
                self.use_sheet_select_tool();
            }
            Some(Action::UndoPoint) => self.undo_last_coord_callout(),
            Some(Action::FinishPoints) => {
                self.use_sheet_select_tool();
                self.show_status_message("좌표점 찍기를 끝냈습니다.");
            }
            None => {}
        }
    }
}
