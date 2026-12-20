//! Keyboard routing for cadastral parcel copy/paste (`Ctrl+C` / `Ctrl+V`) in 도형선택 mode
//! (`target/cpp-ref/src/app/KaParcelCopyKeys.cpp:18-63`, `egui-winit-0.31.1/src/lib.rs:764-789`).

use eframe::egui::{self, Event, Key, Modifiers};
use strata_canvas2d::map_tools::MapToolKind;

use crate::app_state::{MainTab, StrataAppState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParcelKeyAction {
    Copy,
    Paste,
}

/// Inspect one frame's egui events and return at most one Copy/Paste action.
/// - Ignores `Event::Key` with `repeat: true` (`KaParcelCopyKeys.cpp:23`).
/// - Deduplicates same-frame `Event::Copy`/`Paste` + `Event::Key` pairs.
/// - Guards real-window `Event::Paste` auto-repeats via `paste_held`, reset on `Key::V` release or modifier release.
pub(crate) fn detect_parcel_copy_action(
    events: &[Event],
    modifiers: Modifiers,
    copy_held: &mut bool,
    paste_held: &mut bool,
) -> Option<ParcelKeyAction> {
    let ctrl_now = modifiers.ctrl || modifiers.command;
    let no_extra_mod = !modifiers.alt && !modifiers.shift;
    let mut picked: Option<ParcelKeyAction> = None;
    let mut saw_copy = false;
    let mut saw_paste = false;
    for ev in events {
        match ev {
            Event::Key { key: Key::C, pressed: false, .. } => *copy_held = false,
            Event::Key { key: Key::V, pressed: false, .. } => *paste_held = false,
            Event::Copy => {
                if no_extra_mod {
                    saw_copy = true;
                    if !*copy_held && picked.is_none() {
                        picked = Some(ParcelKeyAction::Copy);
                    }
                    *copy_held = true;
                }
            }
            Event::Paste(_) => {
                if no_extra_mod {
                    saw_paste = true;
                    if !*paste_held && picked.is_none() {
                        picked = Some(ParcelKeyAction::Paste);
                    }
                    *paste_held = true;
                }
            }
            Event::Key { key: Key::C, pressed: true, repeat, modifiers: m, .. } => {
                let chord = (m.ctrl || m.command || ctrl_now) && !m.alt && !m.shift;
                if chord {
                    saw_copy = true;
                    if !*repeat && !*copy_held && picked.is_none() {
                        picked = Some(ParcelKeyAction::Copy);
                    }
                    *copy_held = true;
                }
            }
            Event::Key { key: Key::V, pressed: true, repeat, modifiers: m, .. } => {
                let chord = (m.ctrl || m.command || ctrl_now) && !m.alt && !m.shift;
                if chord {
                    saw_paste = true;
                    if !*repeat && !*paste_held && picked.is_none() {
                        picked = Some(ParcelKeyAction::Paste);
                    }
                    *paste_held = true;
                }
            }
            _ => {}
        }
    }
    if !ctrl_now {
        if !saw_copy {
            *copy_held = false;
        }
        if !saw_paste {
            *paste_held = false;
        }
    }
    picked
}

impl StrataAppState {
    pub(crate) fn parcel_copy_keys_allowed(&self, ctx: &egui::Context) -> bool {
        self.active_tab == MainTab::Map
            && self.active_tool == MapToolKind::Select
            && self.map_rendering_enabled
            && !ctx.wants_keyboard_input()
            && !self.modal_window_open()
            && self.modals.active.is_none()
            && !self.app_popup_menu_open()
            && !self.ribbon.app_bar.address_popup_open
            && !ctx.memory(|m| m.any_popup_open())
            && !self.home_map.legend_focus
            && !self.home_map.select_menu_open
            && !self.home_map.section_split_open
            && self.home_map.held_vertex.is_none()
            && self.home_map.select_box.is_none()
    }

    pub(crate) fn poll_parcel_copy_key(&mut self, ctx: &egui::Context) -> Option<ParcelKeyAction> {
        let (events, modifiers) = ctx.input(|i| (i.events.clone(), i.modifiers));
        let action = detect_parcel_copy_action(
            &events,
            modifiers,
            &mut self.home_map.parcel_copy_held,
            &mut self.home_map.parcel_paste_held,
        );
        self.parcel_copy_keys_allowed(ctx).then_some(action).flatten()
    }

    pub(crate) fn execute_parcel_key_action(&mut self, ctx: &egui::Context, action: ParcelKeyAction) -> bool {
        if !self.parcel_copy_keys_allowed(ctx) {
            return false;
        }
        match action {
            ParcelKeyAction::Copy => {
                let n = self.copy_selected_parcels();
                if n > 0 {
                    // egui-winit 0.31.1 drops Ctrl+V when the OS text clipboard is empty (lib.rs:773-780);
                    // writing a short summary ensures subsequent desktop Ctrl+V always delivers Event::Paste.
                    let summary = self
                        .home_map
                        .parcel_clipboard
                        .first()
                        .and_then(|p| p.attributes.get("JIBUN"))
                        .filter(|s| !s.trim().is_empty())
                        .cloned()
                        .unwrap_or_else(|| format!("지적 필지 {n}개"));
                    ctx.copy_text(summary);
                }
            }
            ParcelKeyAction::Paste => {
                let _ = self.paste_copied_parcels();
            }
        }
        true
    }
}
