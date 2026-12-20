//! Semantic Ash-Gold UI colors, active-window frame helpers, typography scale,
//! corner radii, and icon sizes.
//!
//! All colors derive strictly from `strata_types::theme_tokens::ThemeTokens::ash_gold()`
//! (`Strata_잿빛_황금_단일테마_전환_계획서.md` §2–§3) with zero hardcoded raw RGB literals.

use eframe::egui::{self, Color32};
use strata_types::theme_tokens::STRATA_ASH_GOLD;

const fn opaque(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgb(rgba[0], rgba[1], rgba[2])
}

/// Converts a `[r, g, b, a]` token array into an `egui::Color32` (unmultiplied alpha).
#[must_use]
pub fn token_color([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

#[must_use]
pub const fn abyss() -> Color32 { opaque(STRATA_ASH_GOLD.abyss) }
#[must_use]
pub const fn chrome() -> Color32 { opaque(STRATA_ASH_GOLD.chrome) }
#[must_use]
pub const fn surface() -> Color32 { opaque(STRATA_ASH_GOLD.surface) }
#[must_use]
pub const fn alt_row() -> Color32 { opaque(STRATA_ASH_GOLD.alt_row) }
#[must_use]
pub const fn tile() -> Color32 { opaque(STRATA_ASH_GOLD.tile) }
#[must_use]
pub const fn hover() -> Color32 { opaque(STRATA_ASH_GOLD.hover) }
#[must_use]
pub const fn disabled_surface() -> Color32 { opaque(STRATA_ASH_GOLD.disabled_surface) }
#[must_use]
pub const fn border() -> Color32 { opaque(STRATA_ASH_GOLD.border) }
#[must_use]
pub const fn border_strong() -> Color32 { opaque(STRATA_ASH_GOLD.border_strong) }
#[must_use]
pub const fn border_hover() -> Color32 { opaque(STRATA_ASH_GOLD.border_hover) }
#[must_use]
pub const fn ink() -> Color32 { opaque(STRATA_ASH_GOLD.ink) }
#[must_use]
pub const fn ink_muted() -> Color32 { opaque(STRATA_ASH_GOLD.ink_muted) }
#[must_use]
pub const fn ink_disabled() -> Color32 { opaque(STRATA_ASH_GOLD.ink_disabled) }
#[must_use]
pub const fn glyph_idle() -> Color32 { opaque(STRATA_ASH_GOLD.glyph_idle) }
#[must_use]
pub const fn gold_solid() -> Color32 { opaque(STRATA_ASH_GOLD.primary) }
#[must_use]
pub const fn gold_bright() -> Color32 { opaque(STRATA_ASH_GOLD.accent) }
#[must_use]
pub const fn gold_hover() -> Color32 { opaque(STRATA_ASH_GOLD.accent_hover) }
#[must_use]
pub const fn gold_deep() -> Color32 { opaque(STRATA_ASH_GOLD.accent_deep) }
#[must_use]
pub const fn gold_wash() -> Color32 { opaque(STRATA_ASH_GOLD.chosen_fill) }
#[must_use]
pub const fn gold_ink() -> Color32 { opaque(STRATA_ASH_GOLD.primary_text) }
#[must_use]
pub const fn ok() -> Color32 { opaque(STRATA_ASH_GOLD.ok) }
#[must_use]
pub const fn ok_bg() -> Color32 { opaque(STRATA_ASH_GOLD.success_surface) }
#[must_use]
pub const fn warn() -> Color32 { opaque(STRATA_ASH_GOLD.warn) }
#[must_use]
pub const fn warn_bg() -> Color32 { opaque(STRATA_ASH_GOLD.warn_surface) }
#[must_use]
pub const fn danger() -> Color32 { opaque(STRATA_ASH_GOLD.danger) }
#[must_use]
pub const fn danger_bg() -> Color32 { opaque(STRATA_ASH_GOLD.danger_surface) }

/// Translucent sRGB-premultiplied gold highlight for text/widget selection over `surface` (`#131317`).
/// Composites to `#4C3F26` via `egui_glow` / `Color32::blend` (1.81:1 over `surface`, 9.19:1 WCAG AAA with `ink`).
#[must_use]
pub fn selection_fill() -> Color32 {
    gold_solid().gamma_multiply_u8(76)
}

/// Active/pressed modal, popup, and floating rail outline (`1.5px #E8C16A`, §3).
#[must_use]
pub fn active_window_stroke() -> egui::Stroke {
    egui::Stroke::new(1.5, gold_bright())
}

/// Window frame with the `1.5px` gold active highlight for modals, active popups,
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
