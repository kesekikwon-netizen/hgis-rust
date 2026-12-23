//! Legacy theme selectors locked to the single `ThemeTokens::ash_gold()` palette.
//!
//! Preserves existing entry points (`sky_snow_tokens`, `bolt_yellow_tokens`,
//! `blossom_pastel_tokens`, `for_options`) so legacy settings and callers compile
//! cleanly while every combination maps to `STRATA_ASH_GOLD`.

use super::theme_display::DisplayOptions;
use super::theme_tokens_base::ThemeTokens;

impl ThemeTokens {
    #[must_use]
    pub const fn sky_snow_tokens(_high_contrast: bool) -> Self {
        Self::ash_gold()
    }

    #[must_use]
    pub const fn bolt_yellow_tokens(_high_contrast: bool) -> Self {
        Self::ash_gold()
    }

    #[must_use]
    pub const fn blossom_pastel_tokens(_high_contrast: bool) -> Self {
        Self::ash_gold()
    }

    #[must_use]
    pub const fn for_options(opts: &DisplayOptions) -> Self {
        Self::for_app_theme(opts.app_theme)
    }
}
