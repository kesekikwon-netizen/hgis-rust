//! Semantic Ash-Gold UI colors, typography scale, corner radii, and icon sizes.
//!
//! All colors derive from `strata_types::theme_tokens::ThemeTokens::ash_gold()`
//! (`Strata_잿빛_황금_단일테마_전환_계획서.md` §2–§3) so UI chrome modules share
//! one source of truth instead of raw `Color32::from_rgb(...)` literals.

use eframe::egui::{self, Color32};
use strata_types::theme_tokens::ThemeTokens;

const ASH: ThemeTokens = ThemeTokens::ash_gold();

const fn opaque(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgb(rgba[0], rgba[1], rgba[2])
}

/// Converts a `[r, g, b, a]` token array into an `egui::Color32` (unmultiplied alpha).
#[must_use]
pub fn token_color([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

#[must_use]
pub const fn abyss() -> Color32 { opaque(ASH.abyss) }
#[must_use]
pub const fn chrome() -> Color32 { opaque(ASH.chrome) }
#[must_use]
pub const fn surface() -> Color32 { opaque(ASH.surface) }
#[must_use]
pub const fn alt_row() -> Color32 { opaque(ASH.alt_row) }
#[must_use]
pub const fn tile() -> Color32 { opaque(ASH.tile) }
#[must_use]
pub const fn hover() -> Color32 { opaque(ASH.hover) }
#[must_use]
pub const fn disabled_surface() -> Color32 { opaque(ASH.disabled_surface) }
#[must_use]
pub const fn border() -> Color32 { opaque(ASH.border) }
#[must_use]
pub const fn border_strong() -> Color32 { opaque(ASH.border_strong) }
#[must_use]
pub const fn ink() -> Color32 { opaque(ASH.ink) }
#[must_use]
pub const fn ink_muted() -> Color32 { opaque(ASH.ink_muted) }
#[must_use]
pub const fn ink_disabled() -> Color32 { opaque(ASH.ink_disabled) }
/// Resting ribbon/drawing toolbar icon stroke (`#D2D3DB`, §3).
#[must_use]
pub const fn glyph_idle() -> Color32 { Color32::from_rgb(0xD2, 0xD3, 0xDB) }
#[must_use]
pub const fn gold_solid() -> Color32 { opaque(ASH.primary) }
#[must_use]
pub const fn gold_bright() -> Color32 { opaque(ASH.accent) }
#[must_use]
pub const fn gold_hover() -> Color32 { opaque(ASH.accent_hover) }
#[must_use]
pub const fn gold_deep() -> Color32 { opaque(ASH.accent_deep) }
#[must_use]
pub const fn gold_wash() -> Color32 { opaque(ASH.chosen_fill) }
#[must_use]
pub const fn gold_ink() -> Color32 { opaque(ASH.primary_text) }
#[must_use]
pub const fn ok() -> Color32 { opaque(ASH.ok) }
#[must_use]
pub const fn ok_bg() -> Color32 { opaque(ASH.success_surface) }
#[must_use]
pub const fn warn() -> Color32 { opaque(ASH.warn) }
#[must_use]
pub const fn warn_bg() -> Color32 { opaque(ASH.warn_surface) }
#[must_use]
pub const fn danger() -> Color32 { opaque(ASH.danger) }
#[must_use]
pub const fn danger_bg() -> Color32 { opaque(ASH.danger_surface) }

// Modular typography scale (logical pt at 1.0x zoom, Hangul baseline harmonized).
pub const TYPE_KEY: f32 = 10.0;
pub const TYPE_CAPTION: f32 = 11.0;
pub const TYPE_LABEL: f32 = 12.0;
pub const TYPE_BODY: f32 = 13.0;
pub const TYPE_LEAD: f32 = 15.0;
pub const TYPE_HEADING: f32 = 20.0;
pub const TYPE_TITLE: f32 = 28.0;

/// Large-text multiplier matching `gui_shell::update`'s `zoom_factor(1.15)` (§1.2).
pub const LARGE_TEXT_SCALE: f32 = 1.15;

/// Pure point scaling for large-text mode.
///
/// Inside normal egui frames where `gui_shell::update` already sets
/// `ctx.set_zoom_factor(1.15)`, prefer `egui::TextStyle` or `ui_font_pt`
/// to avoid double-scaling.
#[must_use]
pub const fn scaled(pt: f32, large_text: bool) -> f32 {
    if large_text { pt * LARGE_TEXT_SCALE } else { pt }
}

/// Logical egui font size in points that avoids double-scaling when
/// `ctx.zoom_factor()` is already elevated by large-font mode.
#[must_use]
pub fn ui_font_pt(ctx: &egui::Context, pt: f32, large_text: bool) -> f32 {
    let target = scaled(pt, large_text);
    let zoom = ctx.zoom_factor();
    if large_text && zoom > 1.001 {
        target / zoom
    } else {
        target
    }
}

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
