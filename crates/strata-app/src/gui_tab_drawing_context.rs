//! Map-frame context menu, target/cpp-ref/src/app/KaDrawingStudio.cpp:318-350,1681-1685.
use crate::app_state::StrataAppState;
use crate::layer_menu_model::{MenuEntry, MenuRow};
use eframe::egui::{self, Rect};

fn row(id: &'static str, text: &str) -> MenuEntry {
    MenuEntry::Row(MenuRow {
        id,
        text: text.to_owned(),
        enabled: true,
        tooltip: String::new(),
        checked: None,
        value: String::new(),
        submenu: None,
    })
}

impl StrataAppState {
    pub(crate) fn open_sheet_context_menu(&mut self, ui: &egui::Ui, desk: Rect, map: Rect) {
        if !ui.is_enabled()
            || self.modal_window_open()
            || self.modals.active.is_some()
            || self.drawing.sheet_set_menu_open
        {
            self.drawing.context_menu_pos = None;
            return;
        }
        if self.drawing.rail_pointer_owns {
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
        if !ui.is_enabled()
            || self.modal_window_open()
            || self.modals.active.is_some()
            || self.drawing.sheet_set_menu_open
        {
            self.drawing.context_menu_pos = None;
            return;
        }
        let Some(at) = self.drawing.context_menu_pos else {
            return;
        };
        let mut entries = if self.drawing.coord_callout_mode {
            vec![
                row("drawing.undoPoint", "마지막 점 지우기"),
                row("drawing.finishPoints", "점찍기 끝"),
            ]
        } else {
            vec![
                row("drawing.adjust", "지도 조정"),
                row("drawing.center", "그린 것 가운데로"),
            ]
        };
        if !self.drawing.coord_callout_mode && self.drawing.map_adjust_active {
            entries.extend([
                MenuEntry::Separator,
                row("drawing.finishAdjust", "지도조정끝"),
            ]);
        }
        // Reuse the app's flat rows and four-pixel inset (target/cpp-ref/src/app/KaDrawingStudio.cpp:330-350).
        let (pick, rects) = crate::menu_popup::show_menu(
            ui.ctx(),
            egui::Id::unique("drawing_map_context_menu"),
            &entries,
            at,
            &mut Vec::new(),
            0,
        );
        let chosen = pick.map(|pick| pick.id);
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        // Dismiss on the next outside press, not the release that opened it (target/cpp-ref/src/app/KaDrawingStudio.cpp:330-349).
        let outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !rects.iter().any(|rect| rect.contains(p)))
        });
        // The menu owns these keys even in its closing frame (target/cpp-ref/src/app/KaDrawingStudio.cpp:330-349).
        crate::gui_shell::consume_canvas_keys(ui);
        if chosen.is_some() || escape || outside {
            self.drawing.context_menu_pos = None;
        }
        match chosen {
            Some("drawing.adjust") => self.begin_sheet_map_adjust(),
            Some("drawing.center") => self.center_layer_in_sheet(),
            Some("drawing.finishAdjust") => {
                self.end_sheet_map_adjust();
                self.use_sheet_select_tool();
            }
            Some("drawing.undoPoint") => self.undo_last_coord_callout(),
            Some("drawing.finishPoints") => {
                self.use_sheet_select_tool();
                self.show_status_message("좌표점 찍기를 끝냈습니다.");
            }
            _ => {}
        }
        if chosen.is_some() {
            self.sync_sheet_status();
        }
    }
}
