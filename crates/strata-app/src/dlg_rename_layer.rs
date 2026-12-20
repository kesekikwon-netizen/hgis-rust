//! 「이름 바꾸기」 창 — C++ `renameSelectedLayer` 의 `QInputDialog::getText(this, "이름 바꾸기", "새 이름:", Normal, 지금 이름)`
//! (MainWindow.cpp:1653-1656). 단추는 Qt 기본 OK·Cancel → qtbase_ko 「확인」「취소」. Enter 확인, Esc 취소.

use eframe::egui::{self, RichText, Vec2};

use crate::app_state::StrataAppState;
use crate::dialogs_modal::{primary_cta_button, secondary_modal_button};
use crate::gui_theme_fonts::ui_colors;

impl StrataAppState {
    pub(crate) fn render_rename_layer(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.home_map.rename_layer.clone() else { return };
        let was_armed = r.keys_armed;
        let first = !r.keys_armed;
        r.keys_armed = true;
        let (mut ok, mut cancel) = (false, false);
        egui::Window::new("이름 바꾸기")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .min_width(300.0)
            .frame(ui_colors::active_window_frame(&ctx.global_style()))
            .show(ctx, |ui| {
            ui.label(RichText::new("새 이름:").size(12.0));
            let edit = ui.add(egui::TextEdit::singleline(&mut r.text).desired_width(280.0));
            if first {
                edit.request_focus();
            }
            crate::ime_guard::refocus_if_ime_blocked(ctx, &edit);
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(Vec2::new(280.0, 28.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel |= ui.add_sized([72.0, 26.0], secondary_modal_button(RichText::new("취소"))).clicked();
                ok |= ui.add_sized([72.0, 26.0], primary_cta_button(RichText::new("확인"))).clicked();
            });
        });
        if was_armed {
            ok |= crate::ime_guard::enter_confirmed(ctx);
            cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
        }
        self.home_map.rename_layer = Some(r);
        if cancel {
            self.home_map.rename_layer = None;
        } else if ok {
            self.apply_rename_layer();
        }
    }
}
