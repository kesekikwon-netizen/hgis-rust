use crate::theme_display::{
    ButtonMetrics, DisplayOptions, SoundLevel, HGIS_FONT_LARGE_RATIO, HGIS_WCAG_AA_MIN_CONTRAST,
    HGIS_WCAG_AAA_MIN_CONTRAST,
};
use crate::theme_era::{ArchaeologicalFeatureStyleRule, EraPreset};
use crate::theme_splash::{calculate_clamped_popover_position, generate_procedural_strata_curves};
use crate::theme_tokens_base::{AppThemeKind, ColorTheme, ThemeTokens};

/// Single Ash-Gold (`STRATA_ASH_GOLD`) palette RGB values and WCAG 2.1 contrast bounds.
/// Bounds are derived from WCAG 2.1 sRGB relative luminance (`ThemeTokens::compute_wcag_contrast_ratio`):
/// ink/surface 16.59:1 (AAA), ink_muted/surface 6.66:1 (AA+), primary_text/primary 8.53:1 (AAA),
/// accent/surface 10.83:1 (AAA), ok/surface 7.30:1 (AAA), warn/surface 7.34:1 (AAA),
/// danger/surface 5.53:1 (AA).
#[test]
fn ash_gold_tokens_satisfy_wcag_contrast_and_exact_palette() {
    let t = ThemeTokens::ash_gold();
    assert_eq!(t.abyss, [11, 11, 15, 255]);
    assert_eq!(t.chrome, [17, 17, 20, 255]);
    assert_eq!(t.desk, [17, 17, 20, 255]);
    assert_eq!(t.surface, [19, 19, 23, 255]);
    assert_eq!(t.dialog_ground, [19, 19, 23, 255]);
    assert_eq!(t.alt_row, [22, 22, 27, 255]);
    assert_eq!(t.stripe, [22, 22, 27, 255]);
    assert_eq!(t.tile, [27, 27, 33, 255]);
    assert_eq!(t.hover, [35, 35, 43, 255]);
    assert_eq!(t.disabled_surface, [21, 21, 25, 255]);
    assert_eq!(t.border, [34, 34, 40, 255]);
    assert_eq!(t.border_strong, [46, 46, 55, 255]);
    assert_eq!(t.border_hover, [62, 62, 75, 255]);
    assert_eq!(t.ink, [242, 242, 245, 255]);
    assert_eq!(t.glyph, [242, 242, 245, 255]);
    assert_eq!(t.glyph_idle, [210, 211, 219, 255]);
    assert_eq!(t.ink_muted, [154, 154, 166, 255]);
    assert_eq!(t.ink_disabled, [102, 102, 114, 255]);
    assert_eq!(t.ok, [63, 185, 80, 255]);
    assert_eq!(t.success_surface, [19, 38, 24, 255]);
    assert_eq!(t.warn, [210, 153, 34, 255]);
    assert_eq!(t.warn_surface, [41, 33, 18, 255]);
    assert_eq!(t.danger, [248, 81, 73, 255]);
    assert_eq!(t.danger_surface, [45, 22, 24, 255]);
    assert_eq!(t.primary, [212, 168, 75, 255]);
    assert_eq!(t.tile_on, [212, 168, 75, 255]);
    assert_eq!(t.primary_text, [17, 17, 20, 255]);
    assert_eq!(t.glyph_on, [17, 17, 20, 255]);
    assert_eq!(t.accent, [232, 193, 106, 255]);
    assert_eq!(t.accent_hover, [223, 180, 86, 255]);
    assert_eq!(t.accent_deep, [194, 150, 59, 255]);
    assert_eq!(t.selected, [36, 31, 20, 255]);
    assert_eq!(t.chosen_fill, [36, 31, 20, 255]);
    assert_eq!(t.pressed, [36, 31, 20, 255]);
    assert_eq!(t.accent_wash, [36, 31, 20, 255]);

    assert!(t.contrast_ratio(t.ink, t.surface) >= 16.0);
    assert!(t.contrast_ratio(t.ink_muted, t.surface) >= 6.5);
    assert!(t.contrast_ratio(t.primary_text, t.primary) >= 8.0);
    assert!(t.contrast_ratio(t.accent, t.surface) >= 10.0);
    assert!(t.contrast_ratio(t.ok, t.surface) >= 7.0);
    assert!(t.contrast_ratio(t.warn, t.surface) >= 7.0);
    assert!(t.contrast_ratio(t.danger, t.surface) >= 5.0);
}

#[test]
fn for_options_and_legacy_palettes_lock_to_ash_gold() {
    let ash = ThemeTokens::ash_gold();
    assert_eq!(ThemeTokens::default(), ash);
    for hc in [false, true] {
        assert_eq!(ThemeTokens::stock_tokens(hc), ash);
        assert_eq!(ThemeTokens::paper_tokens(hc), ash);
        assert_eq!(ThemeTokens::sky_snow_tokens(hc), ash);
        assert_eq!(ThemeTokens::bolt_yellow_tokens(hc), ash);
        assert_eq!(ThemeTokens::blossom_pastel_tokens(hc), ash);
    }
    for color_theme in ColorTheme::ALL {
        for high_contrast in [false, true] {
            for paper_look in [false, true] {
                let opts = DisplayOptions {
                    color_theme,
                    high_contrast,
                    paper_look,
                    ..DisplayOptions::default()
                };
                assert_eq!(ThemeTokens::for_options(&opts), ash);
            }
        }
    }
    // Legacy ColorTheme keys and serde strings still deserialize cleanly.
    for ct in ColorTheme::ALL {
        let json = serde_json::to_string(&ct).expect("serialize ColorTheme");
        let back: ColorTheme = serde_json::from_str(&json).expect("deserialize ColorTheme");
        assert_eq!(back, ct);
        assert_eq!(ColorTheme::from_key(ct.key()), ct);
    }
}

#[test]
fn display_options_default_keeps_paper_look_true_and_sound_quiet() {
    let opts = DisplayOptions::default();
    assert!(opts.paper_look);
    assert!(!opts.large_text);
    assert!(!opts.high_contrast);
    assert_eq!(opts.sound_level, SoundLevel::Quiet);
}

#[test]
fn legacy_32_field_theme_tokens_and_partial_display_options_deserialize_with_ash_gold_defaults() {
    // Legacy 32-field JSON missing newly added `abyss`, `border_hover`, and `glyph_idle`.
    let legacy_json = r#"{
        "accent": [181, 87, 58, 255],
        "accent_hover": [164, 77, 50, 255],
        "accent_deep": [143, 66, 41, 255],
        "accent_wash": [244, 227, 218, 255],
        "ink": [20, 20, 19, 255],
        "ink_muted": [94, 93, 89, 255],
        "ink_disabled": [105, 104, 98, 255],
        "surface": [255, 255, 255, 255],
        "desk": [245, 244, 237, 255],
        "alt_row": [250, 249, 245, 255],
        "stripe": [247, 246, 240, 255],
        "hover": [245, 244, 237, 255],
        "selected": [227, 218, 204, 255],
        "pressed": [221, 216, 203, 255],
        "disabled_surface": [240, 238, 230, 255],
        "dialog_ground": [250, 249, 245, 255],
        "chrome": [250, 249, 245, 255],
        "chosen_fill": [227, 218, 204, 255],
        "border": [222, 220, 209, 255],
        "border_strong": [194, 192, 182, 255],
        "danger": [163, 59, 59, 255],
        "danger_surface": [243, 222, 218, 255],
        "ok": [63, 107, 49, 255],
        "success_surface": [230, 238, 221, 255],
        "warn": [122, 90, 0, 255],
        "warn_surface": [246, 236, 200, 255],
        "primary": [181, 87, 58, 255],
        "primary_text": [255, 255, 255, 255],
        "tile": [240, 238, 230, 255],
        "tile_on": [48, 48, 46, 255],
        "glyph": [48, 48, 46, 255],
        "glyph_on": [250, 249, 245, 255]
    }"#;
    let parsed: ThemeTokens =
        serde_json::from_str(legacy_json).expect("legacy 32-field ThemeTokens must deserialize");
    let ash = ThemeTokens::ash_gold();
    assert_eq!(parsed.abyss, ash.abyss);
    assert_eq!(parsed.border_hover, ash.border_hover);
    assert_eq!(parsed.glyph_idle, ash.glyph_idle);
    assert_eq!(parsed.accent, [181, 87, 58, 255]);

    // Partial DisplayOptions JSON missing `paper_look` and `sound_level`.
    let partial_opts: DisplayOptions =
        serde_json::from_str(r#"{"large_text": true}"#).expect("partial DisplayOptions must deserialize");
    assert!(partial_opts.large_text);
    assert!(partial_opts.paper_look);
    assert!(!partial_opts.high_contrast);
    assert_eq!(partial_opts.color_theme, ColorTheme::Default);
    assert_eq!(partial_opts.sound_level, SoundLevel::Quiet);
}

#[test]
fn test_large_font_mode_12pt_to_15pt_and_paper_bg_f5f3ed_fg_222222_wcag_13_72() {
    let base_opts = DisplayOptions::default();
    assert_eq!(base_opts.font_point_size(), 12);
    let large_opts = DisplayOptions {
        large_text: true,
        ..Default::default()
    };
    assert_eq!(large_opts.font_point_size(), 15);
    assert!(
        ((f64::from(base_opts.font_point_size()) * HGIS_FONT_LARGE_RATIO) - 15.0).abs() < 1e-9
    );

    let ratio = ThemeTokens::compute_wcag_contrast_ratio(
        [0x22, 0x22, 0x22, 0xFF],
        [0xF5, 0xF3, 0xED, 0xFF],
    );
    assert!(
        ratio >= 13.7,
        "expected >= 13.7 contrast ratio, got {ratio}"
    );
    assert!(ratio >= HGIS_WCAG_AA_MIN_CONTRAST);
    assert!(ratio >= HGIS_WCAG_AAA_MIN_CONTRAST);
}

#[test]
fn test_three_kingdoms_color_mapping_and_era_presets() {        // TestKaArchaeologicalThemePreset::testThreeKingdomsColorMapping:
    // EraPreset::ThreeKingdoms -> #2C3E50 (RGB: 44, 62, 80)
    assert_eq!(EraPreset::ThreeKingdoms.standard_rgb(), [44, 62, 80]);
    assert_eq!(EraPreset::ThreeKingdoms.hex_color(), "#2C3E50");
    assert_eq!(EraPreset::Paleolithic.standard_rgb(), [110, 44, 0]);
    assert_eq!(EraPreset::BronzeAge.standard_rgb(), [211, 84, 0]);
    assert_eq!(EraPreset::Goryeo.standard_rgb(), [17, 120, 100]);

    let dwelling =
        ArchaeologicalFeatureStyleRule::for_feature_type("Dwelling", EraPreset::ThreeKingdoms);
    assert_eq!(dwelling.stroke_rgb, [44, 62, 80]);
    assert!((dwelling.outline_width_mm - 0.35).abs() < 1e-6);

    let kiln =
        ArchaeologicalFeatureStyleRule::for_feature_type("Kiln", EraPreset::ThreeKingdoms);
    assert_eq!(kiln.fill_rgb, [0xE7, 0x4C, 0x3C]);
    assert!((kiln.fill_opacity - 0.70).abs() < 1e-6);

    // TestKaSplashStrata::testProceduralStrataCurveGeneration (600x400 -> 4 curves in 150..=400 Y)
    let curves = generate_procedural_strata_curves(600.0, 400.0);
    assert_eq!(curves.len(), 4);
    for c in &curves {
        assert!((150.0..=400.0).contains(&c.control_pt1[1]));
        assert!((150.0..=400.0).contains(&c.control_pt2[1]));
    }

    // TestKaPopover::testClampingToScreenBoundary:
    // screen 1920x1080, target (1850, 500, 60, 30), popover width 200 -> clamped X = 1712
    let pos =
        calculate_clamped_popover_position([1850, 500, 60, 30], [200, 120], [0, 0, 1920, 1080]);
    assert_eq!(pos[0], 1712);
}

/// Default ribbon chip width and minimum width are 40 px
/// (target/cpp-ref/src/app/KaTheme.h:97-98, target/cpp-ref/tests/test_theme.cpp:301-302,
/// target/cpp-ref/tests/test_theme_options.cpp:152).
#[test]
fn ribbon_chip_and_min_width_are_40() {
    let m = ButtonMetrics::default();
    assert_eq!(m.ribbon_chip_width, 40);
    assert_eq!(m.ribbon_min_width, 40);
    assert_eq!(m.ribbon_icon_size, 32);
    assert_eq!(m.ribbon_label_padding, 8);
    assert_eq!(m.ribbon_max_label_width, 64);
}

/// C++ `KaBeginnerRibbon.cpp:31-36` `chipWidth` 규칙 1:1.
///
/// 라벨이 보이는 칩(tile 32)은 `max(ribbon_chip_width, tile + 8, min(label_px, 64) + 8)` 이다.
/// `tile + 8 = 40` 이므로 좁은 라벨에서는 36 이 아니라 40 이 하한이다 — C++ 도 같다.
#[test]
fn test_ribbon_chip_width_rule_matches_cpp() {
    let m = ButtonMetrics::default();
    // tile + 8 = 40 이 세 항 중 가장 크다.
    assert_eq!(m.ribbon_chip_width_for_label(6.0), 40);
    assert_eq!(m.ribbon_chip_width_for_label(14.0), 40);
    assert_eq!(m.ribbon_chip_width_for_label(30.0), 40);
    // 64 + 8 = 72 이 가장 크다 (`ribbon_max_label_width` 절단).
    assert_eq!(m.ribbon_chip_width_for_label(100.0), 72);
    // 라벨 폭이 커지는 경계: min(label,64)+8 > 40 이려면 label > 32.
    assert_eq!(m.ribbon_chip_width_for_label(33.0), 41);
}

#[test]
fn white_and_gray_studio_themes_satisfy_wcag_and_round_trip() {
    let w = ThemeTokens::white_studio();
    assert!(!w.is_dark());
    assert!(w.contrast_ratio(w.ink, w.surface) >= 15.0);
    assert!(w.contrast_ratio(w.ink_muted, w.surface) >= 7.0);
    assert!(w.contrast_ratio(w.primary_text, w.primary) >= 4.5);
    assert!(w.contrast_ratio(w.accent, w.surface) >= 7.0);
    assert!(w.contrast_ratio(w.ok, w.surface) >= 4.5);
    assert!(w.contrast_ratio(w.warn, w.surface) >= 4.5);
    assert!(w.contrast_ratio(w.danger, w.surface) >= 4.5);

    let g = ThemeTokens::gray_studio();
    assert!(g.is_dark());
    assert!(g.contrast_ratio(g.ink, g.surface) >= 8.0);
    assert!(g.contrast_ratio(g.ink_muted, g.surface) >= 5.0);
    assert!(g.contrast_ratio(g.primary_text, g.primary) >= 8.0);
    assert!(g.contrast_ratio(g.accent, g.surface) >= 5.5);
    assert!(g.contrast_ratio(g.ok, g.surface) >= 4.5);
    assert!(g.contrast_ratio(g.warn, g.surface) >= 4.5);
    assert!(g.contrast_ratio(g.danger, g.surface) >= 4.5);

    for kind in AppThemeKind::ALL {
        assert_eq!(AppThemeKind::from_key(kind.key()), kind);
        let opts = DisplayOptions { app_theme: kind, ..DisplayOptions::default() };
        assert_eq!(ThemeTokens::for_options(&opts), ThemeTokens::for_app_theme(kind));
    }
    assert_eq!(AppThemeKind::from_key("unknown"), AppThemeKind::Dark);
    assert_ne!(w.surface, g.surface);
    assert_ne!(g.surface, ThemeTokens::ash_gold().surface);
}
