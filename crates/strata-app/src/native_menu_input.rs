//! Menu key ownership, target/cpp-ref/src/app/MainWindowContextMenus.cpp:192 and KaDrawingLayerSets.cpp:64-108.
use eframe::egui::containers::menu::{is_in_menu, MenuButton, MenuConfig, SubMenuButton};
use eframe::egui::{self, Event, InnerResponse, Key, PopupCloseBehavior, Ui, UiKind, WidgetText};

pub(crate) fn menu_button<R>(ui: &mut Ui, title: impl Into<WidgetText>, contents: impl FnOnce(&mut Ui) -> R) -> InnerResponse<Option<R>> {
    let root = !ui.stack().contained_in(UiKind::Menu);
    // Match egui 0.31 menu semantics: clicks inside menus (search boxes, checkboxes, collapsing
    // headers) keep the menu open until an action calls `ui.close()`, clicks outside, or presses Esc.
    let cfg = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let (btn_resp, inner) = if is_in_menu(ui) {
        SubMenuButton::new(title.into()).config(cfg).ui(ui, contents)
    } else {
        MenuButton::new(title.into()).config(cfg).ui(ui, contents)
    };
    let response = InnerResponse::new(inner.map(|i| i.inner), btn_resp);
    // egui 0.37.0 `Popup::show` runs `contents` before closing on Escape (`popup.rs:693`), so
    // `response.inner.is_some()` is true while open and on the closing Escape frame; checking this
    // button's own open/clicked state avoids stealing Escape from later menus in the same frame.
    if root && (response.response.clicked() || response.inner.is_some()) {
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
