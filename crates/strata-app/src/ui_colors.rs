//! Semantic UI colors, active-window frame helpers, typography scale, corner radii, and icon sizes.
//!
//! Colors derive dynamically from the thread-local active `AppThemeKind` palette
//! (`STRATA_ASH_GOLD`, `STRATA_WHITE_STUDIO`, `STRATA_GRAY_STUDIO`) with zero raw RGB literals.

use std::cell::Cell;

use eframe::egui::{self, Color32};
use strata_types::theme_tokens::{
    AppThemeKind, ThemeTokens, STRATA_ASH_GOLD, STRATA_GRAY_STUDIO, STRATA_WHITE_STUDIO,
};

thread_local! {
    static ACTIVE_THEME: Cell<AppThemeKind> = const { Cell::new(AppThemeKind::Dark) };
}

const PALETTES: [ThemeTokens; 3] = [STRATA_ASH_GOLD, STRATA_WHITE_STUDIO, STRATA_GRAY_STUDIO];

/// Sets the active UI color theme for the current thread.
pub fn set_active_theme(kind: AppThemeKind) {
    ACTIVE_THEME.with(|cell| cell.set(kind));
}

/// Returns the active UI color theme for the current thread.
#[must_use]
pub fn active_theme() -> AppThemeKind {
    ACTIVE_THEME.with(Cell::get)
}

/// Returns the active `ThemeTokens` palette for the current thread.
#[must_use]
pub fn active_tokens() -> &'static ThemeTokens {
    &PALETTES[active_theme() as usize]
}

/// RAII scope guard that temporarily sets the active thread-local theme and restores the previous one on drop.
#[cfg(test)]
pub(crate) struct ThemeScopeGuard {
    previous: AppThemeKind,
}

#[cfg(test)]
impl ThemeScopeGuard {
    pub(crate) fn new(kind: AppThemeKind) -> Self {
        let previous = active_theme();
        set_active_theme(kind);
        Self { previous }
    }
}

#[cfg(test)]
impl Drop for ThemeScopeGuard {
    fn drop(&mut self) {
        set_active_theme(self.previous);
    }
}

const fn opaque(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgb(rgba[0], rgba[1], rgba[2])
}

/// Converts a `[r, g, b, a]` token array into an `egui::Color32` (unmultiplied alpha).
#[must_use]
pub fn token_color([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

#[must_use]
pub fn abyss() -> Color32 { opaque(active_tokens().abyss) }
#[must_use]
pub fn chrome() -> Color32 { opaque(active_tokens().chrome) }
#[must_use]
pub fn surface() -> Color32 { opaque(active_tokens().surface) }
#[must_use]
pub fn desk() -> Color32 { opaque(active_tokens().desk) }
#[must_use]
pub fn alt_row() -> Color32 { opaque(active_tokens().alt_row) }
#[must_use]
pub fn tile() -> Color32 { opaque(active_tokens().tile) }
#[must_use]
pub fn hover() -> Color32 { opaque(active_tokens().hover) }
#[must_use]
pub fn disabled_surface() -> Color32 { opaque(active_tokens().disabled_surface) }
#[must_use]
pub fn border() -> Color32 { opaque(active_tokens().border) }
#[must_use]
pub fn border_strong() -> Color32 { opaque(active_tokens().border_strong) }
#[must_use]
pub fn border_hover() -> Color32 { opaque(active_tokens().border_hover) }
#[must_use]
pub fn ink() -> Color32 { opaque(active_tokens().ink) }
#[must_use]
pub fn ink_muted() -> Color32 { opaque(active_tokens().ink_muted) }
#[must_use]
pub fn ink_disabled() -> Color32 { opaque(active_tokens().ink_disabled) }
#[must_use]
pub fn glyph_idle() -> Color32 { opaque(active_tokens().glyph_idle) }
#[must_use]
pub fn gold_solid() -> Color32 { opaque(active_tokens().primary) }
#[must_use]
pub fn gold_bright() -> Color32 { opaque(active_tokens().accent) }
#[must_use]
pub fn gold_hover() -> Color32 { opaque(active_tokens().accent_hover) }
#[must_use]
pub fn gold_deep() -> Color32 { opaque(active_tokens().accent_deep) }
#[must_use]
pub fn gold_wash() -> Color32 { opaque(active_tokens().chosen_fill) }
#[must_use]
pub fn gold_ink() -> Color32 { opaque(active_tokens().primary_text) }
#[must_use]
pub fn ok() -> Color32 { opaque(active_tokens().ok) }
#[must_use]
pub fn ok_bg() -> Color32 { opaque(active_tokens().success_surface) }
#[must_use]
pub fn warn() -> Color32 { opaque(active_tokens().warn) }
#[must_use]
pub fn warn_bg() -> Color32 { opaque(active_tokens().warn_surface) }
#[must_use]
pub fn danger() -> Color32 { opaque(active_tokens().danger) }
#[must_use]
pub fn danger_bg() -> Color32 { opaque(active_tokens().danger_surface) }

/// Selection highlight fill derived directly from `tokens`.
/// Dark Ash-Gold preserves `primary.gamma_multiply_u8(76)` (`#4C3F26` over `surface`, 9.19:1 AAA);
/// Gray Studio uses opaque `chosen_fill` (`#554E3E`, 5.05:1 AA with `gold_bright`);
/// White Studio uses subtle `primary.gamma_multiply_u8(46)`.
#[must_use]
pub fn selection_fill_for(tokens: &ThemeTokens) -> Color32 {
    let primary = opaque(tokens.primary);
    if tokens.surface == strata_types::theme_tokens::STRATA_ASH_GOLD.surface {
        primary.gamma_multiply_u8(76)
    } else if tokens.is_dark() {
        opaque(tokens.chosen_fill)
    } else {
        primary.gamma_multiply_u8(46)
    }
}

/// Active theme's translucent selection highlight.
#[must_use]
pub fn selection_fill() -> Color32 {
    selection_fill_for(active_tokens())
}

/// Active/pressed modal, popup, and floating rail outline (`1.5px` accent).
#[must_use]
pub fn active_window_stroke() -> egui::Stroke {
    egui::Stroke::new(1.5, gold_bright())
}

/// Window frame with the `1.5px` active highlight for modals, active popups,
/// and pressed floating rails (`egui-0.31.1/src/containers/frame.rs:199`).
pub fn active_window_frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::window(style).stroke(active_window_stroke())
}

// Pure logical modular typography scale (pt at 1.0x zoom).
// Large-text magnification is applied globally via `gui_shell::update`'s
// `ctx.set_zoom_factor(1.15)` so callers never multiply points manually.
pub const TYPE_KEY: f32 = 10.0;
pub const TYPE_CAPTION: f32 = 11.0;
pub const TYPE_LABEL: f32 = 12.0;
pub const TYPE_BODY: f32 = 13.0;
pub const TYPE_LEAD: f32 = 15.0;
pub const TYPE_HEADING: f32 = 20.0;
pub const TYPE_TITLE: f32 = 28.0;

// Corner radius rhythm (logical px).
pub const RADIUS_PAPER: f32 = 0.0;
pub const RADIUS_MARK: f32 = 4.0;
pub const RADIUS_CTRL: f32 = 6.0;
pub const RADIUS_CARD: f32 = 8.0;
pub const RADIUS_MODAL: f32 = 10.0;

// Icon geometry sizes harmonized with Korean font cap height (logical px).
pub const ICON_SM: f32 = 14.0;
pub const ICON_MD: f32 = 16.0;
pub const ICON_LG: f32 = 20.0;
pub const ICON_TAB: f32 = 16.0;
