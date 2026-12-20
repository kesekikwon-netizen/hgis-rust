//! Menu key ownership, target/cpp-ref/src/app/MainWindowContextMenus.cpp:192 and KaDrawingLayerSets.cpp:64-108.
use eframe::egui::{self, Event, InnerResponse, Key, Ui, UiKind, WidgetText};

pub(crate) fn menu_button<R>(ui: &mut Ui, title: impl Into<WidgetText>, contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<Option<R>> {
    let root = !ui.stack().contained_in(UiKind::Menu);
    let was_open = root && egui::Popup::is_any_open(ui.ctx());
    let response = ui.menu_button(title.into(), contents);
    // egui0.37.0 menu.rs/popup.rs closes on Escape; a child must leave Escape for that root.
    if root && (was_open || response.response.clicked() || response.inner.is_some()) {
        consume_canvas_keys(ui);
    }
    response
}

pub(crate) fn popup_below_widget<R>(
    ui: &Ui,
    popup_id: egui::Id,
    response: &egui::Response,
    close_behavior: egui::PopupCloseBehavior,
    contents: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let inner = egui::Popup::from_response(response)
        .id(popup_id)
        .open_memory(None)
        .close_behavior(close_behavior)
        .show(contents)
        .map(|r| r.inner);
    // target/cpp-ref/src/app/KaSnapSettingsWidget.cpp:24-28; keep Escape/Enter/Delete/Ctrl+Z off canvas.
    if inner.is_some() {
        consume_canvas_keys(ui);
    }
    inner
}

pub(crate) fn consume_canvas_keys(ui: &Ui) {
    ui.input_mut(|input| {
        input.events.retain(|event| {
            !matches!(event, Event::Key { key: Key::Escape | Key::Enter | Key::Delete | Key::Backspace, pressed: true, .. }) && !matches!(event, Event::Key { key: Key::Z | Key::Y, pressed: true, modifiers, .. } if modifiers.ctrl)
        })
    });
}
