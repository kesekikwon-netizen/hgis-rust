//! Theme application, visual token parity, and WCAG selection-blend tests across Dark, White, and Gray themes.

use eframe::egui::{self, CornerRadius, Stroke, TextStyle};
use strata_types::theme_tokens::{AppThemeKind, ThemeTokens, HGIS_WCAG_AAA_MIN_CONTRAST};

use super::{apply_theme_tokens, configure_korean_fonts_and_theme, ui_colors};

#[test]
fn configure_and_apply_theme_tokens_lock_dark_ash_gold_visuals_and_type_scale() {
    let _guard = ui_colors::ThemeScopeGuard::new(AppThemeKind::Dark);
    let ctx = egui::Context::default();
    configure_korean_fonts_and_theme(&ctx, &ThemeTokens::ash_gold());

    assert_eq!(ctx.theme(), egui::Theme::Dark);
    let style = ctx.global_style();
    let v = &style.visuals;
    assert!(v.dark_mode);
    assert_eq!(v.panel_fill, ui_colors::chrome());
    assert_eq!(v.window_fill, ui_colors::surface());
    assert_eq!(v.extreme_bg_color, ui_colors::surface());
    assert_eq!(v.faint_bg_color, ui_colors::alt_row());
    assert_eq!(v.override_text_color, None);
    assert_eq!(v.text_color(), ui_colors::ink());
    assert_eq!(v.strong_text_color(), ui_colors::ink());
    assert_eq!(v.window_stroke, Stroke::new(1.0, ui_colors::border_strong()));
    assert_eq!(
        ui_colors::active_window_frame(&style).stroke,
        Stroke::new(1.5, ui_colors::gold_bright())
    );
    assert_eq!(v.selection.bg_fill, ui_colors::selection_fill());
    assert_eq!(v.selection.stroke, Stroke::new(1.5, ui_colors::gold_bright()));

    // Verify actual egui premultiplied sRGB compositing (`Color32::blend`) over `surface`
    // yields `#4C3F26` and keeps `ink` at WCAG AAA (>= 7.0:1, measured 9.19:1).
    let t = ThemeTokens::ash_gold();
    let blended = ui_colors::surface().blend(v.selection.bg_fill);
    assert_eq!(blended, egui::Color32::from_rgb(0x4C, 0x3F, 0x26));
    let ratio = ThemeTokens::compute_wcag_contrast_ratio(t.ink, blended.to_array());
    assert!(
        ratio >= HGIS_WCAG_AAA_MIN_CONTRAST,
        "selection blend {blended:?} contrast {ratio:.2} < {HGIS_WCAG_AAA_MIN_CONTRAST}"
    );

    let w = &v.widgets;
    let mark_r = CornerRadius::same(ui_colors::RADIUS_MARK as u8);
    assert_eq!(w.noninteractive.bg_fill, ui_colors::chrome());
    assert_eq!(w.noninteractive.bg_stroke, Stroke::new(1.0, ui_colors::border()));
    assert_eq!(w.noninteractive.fg_stroke, Stroke::new(1.0, ui_colors::ink()));
    assert_eq!(w.noninteractive.corner_radius, mark_r);
    assert_eq!(w.inactive.bg_fill, ui_colors::tile());
    assert_eq!(w.inactive.bg_stroke, Stroke::new(1.0, ui_colors::border_strong()));
    assert_eq!(w.inactive.fg_stroke, Stroke::new(1.0, ui_colors::ink()));
    assert_eq!(w.inactive.corner_radius, mark_r);
    assert_eq!(w.hovered.bg_fill, ui_colors::hover());
    assert_eq!(w.hovered.bg_stroke, Stroke::new(1.0, ui_colors::border_hover()));
    assert_eq!(w.hovered.fg_stroke, Stroke::new(1.5, ui_colors::ink()));
    assert_eq!(w.hovered.corner_radius, mark_r);
    assert_eq!(w.active.bg_fill, ui_colors::gold_wash());
    assert_eq!(w.active.bg_stroke, Stroke::new(1.5, ui_colors::gold_bright()));
    assert_eq!(w.active.fg_stroke, Stroke::new(1.5, ui_colors::ink()));
    assert_eq!(w.active.corner_radius, mark_r);
    assert_eq!(w.open.bg_fill, ui_colors::gold_wash());
    assert_eq!(w.open.bg_stroke, Stroke::new(1.5, ui_colors::gold_bright()));
    assert_eq!(w.open.fg_stroke, Stroke::new(1.5, ui_colors::gold_bright()));
    assert_eq!(w.open.corner_radius, mark_r);

    let body_pt = style.text_styles[&TextStyle::Body].size;
    let button_pt = style.text_styles[&TextStyle::Button].size;
    assert!(button_pt >= body_pt);
    assert_eq!(style.text_styles[&TextStyle::Small].size, ui_colors::TYPE_CAPTION);
    assert_eq!(style.text_styles[&TextStyle::Monospace].size, ui_colors::TYPE_LABEL);
    assert_eq!(body_pt, ui_colors::TYPE_BODY);
    assert_eq!(style.text_styles[&TextStyle::Heading].size, ui_colors::TYPE_HEADING);
    assert_eq!(style.text_styles[&TextStyle::Name("key".into())].size, ui_colors::TYPE_KEY);
    assert_eq!(style.text_styles[&TextStyle::Name("lead".into())].size, ui_colors::TYPE_LEAD);
    assert_eq!(style.text_styles[&TextStyle::Name("title".into())].size, ui_colors::TYPE_TITLE);
}

#[test]
fn white_and_gray_themes_apply_distinct_visuals_and_dynamic_ui_colors() {
    let ctx = egui::Context::default();
    {
        let _guard = ui_colors::ThemeScopeGuard::new(AppThemeKind::White);
        let white = ThemeTokens::white_studio();
        apply_theme_tokens(&ctx, &white);
        assert_eq!(ctx.theme(), egui::Theme::Light);
        let style = ctx.global_style();
        assert!(!style.visuals.dark_mode);
        assert_eq!(style.visuals.window_fill, ui_colors::surface());
        assert_eq!(style.visuals.text_color(), ui_colors::ink());
        assert_eq!(ui_colors::surface(), ui_colors::token_color(white.surface));
    }
    assert_eq!(ui_colors::active_theme(), AppThemeKind::Dark);

    {
        let _guard = ui_colors::ThemeScopeGuard::new(AppThemeKind::Gray);
        let gray = ThemeTokens::gray_studio();
        apply_theme_tokens(&ctx, &gray);
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        let style = ctx.global_style();
        assert!(style.visuals.dark_mode);
        assert_eq!(style.visuals.window_fill, ui_colors::surface());
        assert_eq!(style.visuals.panel_fill, ui_colors::chrome());
        assert_eq!(ui_colors::surface(), ui_colors::token_color(gray.surface));
        assert_ne!(ui_colors::surface(), ui_colors::token_color(ThemeTokens::ash_gold().surface));
    }

    for kind in AppThemeKind::ALL {
        let _guard = ui_colors::ThemeScopeGuard::new(kind);
        let t = ThemeTokens::for_app_theme(kind);
        apply_theme_tokens(&ctx, &t);
        let v = &ctx.global_style().visuals;
        let blended = ui_colors::surface().blend(v.selection.bg_fill);
        let accent_ratio = ThemeTokens::compute_wcag_contrast_ratio(t.accent, blended.to_array());
        let ink_ratio = ThemeTokens::compute_wcag_contrast_ratio(t.ink, blended.to_array());
        assert!(accent_ratio >= 4.5, "{kind:?}: selection accent contrast {accent_ratio:.2} < 4.5");
        assert!(ink_ratio >= 4.5, "{kind:?}: selection ink contrast {ink_ratio:.2} < 4.5");
    }
}

#[test]
fn ui_colors_semantic_helpers_and_scale_match_ash_gold_tokens() {
    let _guard = ui_colors::ThemeScopeGuard::new(AppThemeKind::Dark);
    let t = ThemeTokens::ash_gold();
    let c = ui_colors::token_color;
    assert_eq!(ui_colors::abyss(), c(t.abyss));
    assert_eq!(ui_colors::chrome(), c(t.chrome));
    assert_eq!(ui_colors::surface(), c(t.surface));
    assert_eq!(ui_colors::alt_row(), c(t.alt_row));
    assert_eq!(ui_colors::tile(), c(t.tile));
    assert_eq!(ui_colors::hover(), c(t.hover));
    assert_eq!(ui_colors::disabled_surface(), c(t.disabled_surface));
    assert_eq!(ui_colors::border(), c(t.border));
    assert_eq!(ui_colors::border_strong(), c(t.border_strong));
    assert_eq!(ui_colors::border_hover(), c(t.border_hover));
    assert_eq!(ui_colors::ink(), c(t.ink));
    assert_eq!(ui_colors::ink_muted(), c(t.ink_muted));
    assert_eq!(ui_colors::ink_disabled(), c(t.ink_disabled));
    assert_eq!(ui_colors::glyph_idle(), c(t.glyph_idle));
    assert_eq!(ui_colors::gold_solid(), c(t.primary));
    assert_eq!(ui_colors::gold_bright(), c(t.accent));
    assert_eq!(ui_colors::gold_hover(), c(t.accent_hover));
    assert_eq!(ui_colors::gold_deep(), c(t.accent_deep));
    assert_eq!(ui_colors::gold_wash(), c(t.chosen_fill));
    assert_eq!(ui_colors::gold_ink(), c(t.primary_text));
    assert_eq!(ui_colors::ok(), c(t.ok));
    assert_eq!(ui_colors::ok_bg(), c(t.success_surface));
    assert_eq!(ui_colors::warn(), c(t.warn));
    assert_eq!(ui_colors::warn_bg(), c(t.warn_surface));
    assert_eq!(ui_colors::danger(), c(t.danger));
    assert_eq!(ui_colors::danger_bg(), c(t.danger_surface));
    assert_eq!(
        [ui_colors::RADIUS_PAPER, ui_colors::RADIUS_MARK, ui_colors::RADIUS_CTRL, ui_colors::RADIUS_CARD, ui_colors::RADIUS_MODAL],
        [0.0, 4.0, 6.0, 8.0, 10.0]
    );
    assert_eq!(
        [ui_colors::ICON_SM, ui_colors::ICON_MD, ui_colors::ICON_LG, ui_colors::ICON_TAB],
        [14.0, 16.0, 20.0, 16.0]
    );
}
