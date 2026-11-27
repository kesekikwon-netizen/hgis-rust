//! Shared Korean IME composition guard for Enter-to-submit inputs and dialogs (`PERF-12`).
//!
//! Verified against `egui 0.31.1` (`widgets/text_edit/builder.rs:796-803, 920-1095`):
//! `TextEdit` processes `Event::Ime` before `Key::Enter`, and singleline `TextEdit` calls
//! `surrender_focus` on `Key::Enter`. Checking Enter before `TextEdit` or without checking
//! active IME `Preedit`/`Commit` prematurely closes dialogs and drops the last Korean syllable.

use eframe::egui::{self, Event, ImeEvent, Key};

#[derive(Debug, Clone, Copy, Default)]
struct ImeGuardState {
    last_pass: Option<u64>,
    focused_id: Option<egui::Id>,
    composing: bool,
    blocked_this_pass: bool,
}

fn state_id() -> egui::Id {
    egui::Id::new("ka_ime_guard_state")
}

/// Synchronizes per-pass IME composition tracking once per `ctx.cumulative_pass_nr()`.
pub(crate) fn sync(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    let existing = ctx.data(|d| d.get_temp::<ImeGuardState>(state_id())).unwrap_or_default();
    if existing.last_pass == Some(pass) {
        return;
    }
    let cur_focused = ctx.memory(|m| m.focused());
    let focus_changed = existing.focused_id != cur_focused;
    let mut prev_composing = if focus_changed { false } else { existing.composing };
    let (mut next_composing, had_preedit_or_commit, saw_any_ime, saw_plain_text) = ctx.input(|i| {
        let mut composing = prev_composing;
        let mut saw_ime_text = false;
        let mut saw_ime = false;
        let mut saw_text = false;
        for ev in &i.events {
            match ev {
                Event::Ime(ime) => {
                    saw_ime = true;
                    match ime {
                        ImeEvent::Preedit(text) => {
                            composing = !text.is_empty();
                            saw_ime_text = true;
                        }
                        ImeEvent::Commit(_) => {
                            composing = false;
                            saw_ime_text = true;
                        }
                        ImeEvent::Disabled => {
                            composing = false;
                        }
                        ImeEvent::Enabled => {}
                    }
                }
                Event::Text(_) => {
                    saw_text = true;
                }
                _ => {}
            }
        }
        (composing, saw_ime_text, saw_ime, saw_text)
    });
    // Clear stale composition state when focus is gone or plain text arrived without Event::Ime.
    if !saw_any_ime && (!ctx.wants_keyboard_input() || saw_plain_text) {
        prev_composing = false;
        next_composing = false;
    }
    let updated = ImeGuardState {
        last_pass: Some(pass),
        focused_id: cur_focused,
        composing: next_composing,
        blocked_this_pass: (prev_composing && (saw_any_ime || ctx.wants_keyboard_input()))
            || next_composing
            || had_preedit_or_commit,
    };
    ctx.data_mut(|d| d.insert_temp(state_id(), updated));
}

/// True when an IME composition is active or just committed/preedited in this pass.
#[must_use]
pub(crate) fn is_ime_blocking_enter(ctx: &egui::Context) -> bool {
    sync(ctx);
    ctx.data(|d| d.get_temp::<ImeGuardState>(state_id()))
        .is_some_and(|s| s.blocked_this_pass)
}

/// True when plain `Key::Enter` was pressed and no IME composition/commit owns this pass.
#[must_use]
pub(crate) fn enter_confirmed(ctx: &egui::Context) -> bool {
    sync(ctx);
    !is_ime_blocking_enter(ctx) && ctx.input(|i| i.key_pressed(Key::Enter))
}

/// Keeps keyboard focus in a singleline `TextEdit` when `Key::Enter` arrived during IME
/// composition/commit (`egui 0.31.1` singleline `TextEdit` surrenders focus on Enter).
pub(crate) fn refocus_if_ime_blocked(ctx: &egui::Context, resp: &egui::Response) {
    sync(ctx);
    if (resp.lost_focus() || resp.has_focus())
        && is_ime_blocking_enter(ctx)
        && ctx.input(|i| i.key_pressed(Key::Enter))
    {
        resp.request_focus();
    }
}
