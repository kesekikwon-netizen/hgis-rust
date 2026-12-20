//! Single locked Ash-Gold palette (`STRATA_ASH_GOLD`).
//!
//! Replaces the former light stock/paper palettes per the owner's 2026-12-20
//! single Ash-Gray + Gold theme transition plan (§2). Legacy `stock_tokens` and
//! `paper_tokens` entry points remain for caller compatibility and always return
//! `ThemeTokens::ash_gold()`.

use super::theme_tokens_base::{rgb, ThemeTokens};

impl ThemeTokens {
    /// Single Ash-Gray (`#131317`) + Gold (`#D4A84B`/`#E8C16A`) UI palette.
    #[must_use]
    pub const fn ash_gold() -> Self {
        Self {
            abyss: rgb(0x0B, 0x0B, 0x0F),
            accent: rgb(0xE8, 0xC1, 0x6A),
            accent_hover: rgb(0xDF, 0xB4, 0x56),
            accent_deep: rgb(0xC2, 0x96, 0x3B),
            accent_wash: rgb(0x24, 0x1F, 0x14),
            ink: rgb(0xF2, 0xF2, 0xF5),
            ink_muted: rgb(0x9A, 0x9A, 0xA6),
            ink_disabled: rgb(0x66, 0x66, 0x72),
            surface: rgb(0x13, 0x13, 0x17),
            desk: rgb(0x11, 0x11, 0x14),
            alt_row: rgb(0x16, 0x16, 0x1B),
            stripe: rgb(0x16, 0x16, 0x1B),
            hover: rgb(0x23, 0x23, 0x2B),
            selected: rgb(0x24, 0x1F, 0x14),
            pressed: rgb(0x24, 0x1F, 0x14),
            disabled_surface: rgb(0x15, 0x15, 0x19),
            dialog_ground: rgb(0x13, 0x13, 0x17),
            chrome: rgb(0x11, 0x11, 0x14),
            chosen_fill: rgb(0x24, 0x1F, 0x14),
            border: rgb(0x22, 0x22, 0x28),
            border_strong: rgb(0x2E, 0x2E, 0x37),
            border_hover: rgb(0x3E, 0x3E, 0x4B),
            danger: rgb(0xF8, 0x51, 0x49),
            danger_surface: rgb(0x2D, 0x16, 0x18),
            ok: rgb(0x3F, 0xB9, 0x50),
            success_surface: rgb(0x13, 0x26, 0x18),
            warn: rgb(0xD2, 0x99, 0x22),
            warn_surface: rgb(0x29, 0x21, 0x12),
            primary: rgb(0xD4, 0xA8, 0x4B),
            primary_text: rgb(0x11, 0x11, 0x14),
            tile: rgb(0x1B, 0x1B, 0x21),
            tile_on: rgb(0xD4, 0xA8, 0x4B),
            glyph: rgb(0xF2, 0xF2, 0xF5),
            glyph_idle: rgb(0xD2, 0xD3, 0xDB),
            glyph_on: rgb(0x11, 0x11, 0x14),
        }
    }

    #[must_use]
    pub const fn stock_tokens(_high_contrast: bool) -> Self {
        Self::ash_gold()
    }

    #[must_use]
    pub const fn paper_tokens(_high_contrast: bool) -> Self {
        Self::ash_gold()
    }
}
