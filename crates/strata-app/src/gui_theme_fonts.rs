use eframe::egui;
use strata_types::theme_tokens::ThemeTokens;

#[path = "ui_colors.rs"]
pub mod ui_colors;

pub fn configure_korean_fonts_and_theme(ctx: &egui::Context, tokens: &ThemeTokens) {
    // Follow OS DPI scaling while locking egui and the native title bar to the single
    // Ash-Gold dark theme (`Strata_잿빛_황금_단일테마_전환_계획서.md` §4 THEME-1).
    ctx.set_theme(egui::Theme::Dark);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
    ctx.set_fonts(font_definitions());
    apply_theme_tokens(ctx, tokens);
}

/// C++ `QFont("Malgun Gothic")` on the sheet (`LayoutService.cpp:394`).
pub const LAYOUT_FONT_FAMILY: &str = "Malgun Gothic";

/// The sheet's letters: Malgun Gothic when that face is registered, otherwise the proportional face.
pub fn layout_font(ctx: &egui::Context, size: f32) -> egui::FontId {
    let named = egui::FontFamily::Name(LAYOUT_FONT_FAMILY.into());
    let family = if ctx.fonts(|fonts| fonts.families().contains(&named)) {
        named
    } else {
        egui::FontFamily::Proportional
    };
    egui::FontId::new(size, family)
}

/// The fonts of the app: Malgun Gothic first, and its bold face for the letters on the map.
pub fn font_definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let candidate_paths = [
        r"C:\Windows\Fonts\malgun.ttf",
        r"C:\Windows\Fonts\NanumGothic.ttf",
        "data/fonts/NotoSansKR-Regular.ttf",
    ];
    for path in candidate_paths {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "korean_sys".to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.insert(0, "korean_sys".to_owned());
            }
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                fam.push("korean_sys".to_owned());
            }
            // Layout letters name the face, the same string C++ passes to QFont
            // (`LayoutService.cpp:394`). Proportional stays the fallback when the file is absent.
            fonts.families.insert(
                egui::FontFamily::Name(LAYOUT_FONT_FAMILY.into()),
                vec!["korean_sys".to_owned()],
            );
            break;
        }
    }
    // 지도 라벨: C++ LabelOps 는 맑은 고딕 굵게(`LabelOps.cpp:33-35`). 파일이 없으면 등록하지 않고
    // 그리는 쪽이 기본 글꼴을 쓴다.
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\malgunbd.ttf") {
        fonts.font_data.insert("korean_bold".to_owned(), egui::FontData::from_owned(bytes).into());
        let mut family = vec!["korean_bold".to_owned()];
        family.extend(fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
        fonts.families.insert(egui::FontFamily::Name(crate::gui_tab_map::LABEL_FONT_FAMILY.into()), family);
    }
    fonts
}

pub fn apply_theme_tokens(ctx: &egui::Context, tokens: &ThemeTokens) {
    let c = ui_colors::token_color;
    let chrome = c(tokens.chrome);
    let surface = c(tokens.surface);
    let alt_row = c(tokens.alt_row);
    let tile = c(tokens.tile);
    let hover = c(tokens.hover);
    let border = c(tokens.border);
    let border_strong = c(tokens.border_strong);
    let border_hover = c(tokens.border_hover);
    let ink = c(tokens.ink);
    let gold_bright = c(tokens.accent);
    let gold_wash = c(tokens.chosen_fill);
    let selection_bg = egui::Color32::from_rgba_unmultiplied(
        tokens.primary[0],
        tokens.primary[1],
        tokens.primary[2],
        76,
    );
    let widget_radius = egui::CornerRadius::same(ui_colors::RADIUS_MARK as u8);
    let menu_radius = egui::CornerRadius::same(ui_colors::RADIUS_CTRL as u8);
    let modal_radius = egui::CornerRadius::same(ui_colors::RADIUS_MODAL as u8);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = chrome;
        visuals.window_fill = surface;
        visuals.extreme_bg_color = surface;
        visuals.faint_bg_color = alt_row;
        visuals.code_bg_color = tile;
        visuals.hyperlink_color = gold_bright;
        visuals.warn_fg_color = c(tokens.warn);
        visuals.error_fg_color = c(tokens.danger);
        // Calm resting window/popup/tooltip outline (§3); active modals use `ui_colors::active_window_frame`.
        visuals.window_stroke = egui::Stroke::new(1.0, border_strong);
        visuals.window_corner_radius = modal_radius;
        visuals.menu_corner_radius = menu_radius;
        visuals.selection.bg_fill = selection_bg;
        visuals.selection.stroke = egui::Stroke::new(1.5, gold_bright);
        visuals.text_cursor.stroke = egui::Stroke::new(2.0, gold_bright);

        let widgets = &mut visuals.widgets;
        // Keep `widgets.active.fg_stroke` on crisp `ink` because `Visuals::strong_text_color()`
        // resolves to `widgets.active.text_color()` (`egui-0.31.1/src/style.rs:990`).
        for (visual, fill, bg_w, stroke, fg_w, fg) in [
            (&mut widgets.noninteractive, chrome, 1.0, border, 1.0, ink),
            (&mut widgets.inactive, tile, 1.0, border_strong, 1.0, ink),
            (&mut widgets.hovered, hover, 1.0, border_hover, 1.5, ink),
            (&mut widgets.active, gold_wash, 1.5, gold_bright, 1.5, ink),
            (&mut widgets.open, gold_wash, 1.5, gold_bright, 1.5, gold_bright),
        ] {
            visual.bg_fill = fill;
            visual.weak_bg_fill = fill;
            visual.bg_stroke = egui::Stroke::new(bg_w, stroke);
            visual.fg_stroke = egui::Stroke::new(fg_w, fg);
            visual.corner_radius = widget_radius;
            visual.expansion = 0.0;
        }
        style.visuals = visuals;

        use egui::{FontId, TextStyle};
        style.text_styles.insert(TextStyle::Small, FontId::proportional(ui_colors::TYPE_CAPTION));
        style.text_styles.insert(TextStyle::Body, FontId::proportional(ui_colors::TYPE_BODY));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(ui_colors::TYPE_BODY));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(ui_colors::TYPE_LABEL));
        style.text_styles.insert(TextStyle::Heading, FontId::proportional(ui_colors::TYPE_HEADING));
        for (name, pt) in [
            ("key", ui_colors::TYPE_KEY),
            ("caption", ui_colors::TYPE_CAPTION),
            ("label", ui_colors::TYPE_LABEL),
            ("body", ui_colors::TYPE_BODY),
            ("lead", ui_colors::TYPE_LEAD),
            ("heading", ui_colors::TYPE_HEADING),
            ("title", ui_colors::TYPE_TITLE),
        ] {
            style.text_styles.insert(TextStyle::Name(name.into()), FontId::proportional(pt));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{configure_korean_fonts_and_theme, ui_colors};
    use eframe::egui::{self, CornerRadius, Stroke, TextStyle};
    use strata_types::theme_tokens::{ThemeTokens, HGIS_WCAG_AAA_MIN_CONTRAST};

    #[test]
    fn configure_and_apply_theme_tokens_lock_dark_ash_gold_visuals_and_type_scale() {
        let ctx = egui::Context::default();
        configure_korean_fonts_and_theme(&ctx, &ThemeTokens::ash_gold());

        assert_eq!(ctx.theme(), egui::Theme::Dark);
        let style = ctx.style();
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

        // Verify composited selection fill over surface keeps `ink` at WCAG AAA (>= 7.0:1).
        let t = ThemeTokens::ash_gold();
        let a = 76.0 / 255.0;
        let comp = [
            (f64::from(t.primary[0]) * a + f64::from(t.surface[0]) * (1.0 - a)).round() as u8,
            (f64::from(t.primary[1]) * a + f64::from(t.surface[1]) * (1.0 - a)).round() as u8,
            (f64::from(t.primary[2]) * a + f64::from(t.surface[2]) * (1.0 - a)).round() as u8,
            255,
        ];
        assert!(ThemeTokens::compute_wcag_contrast_ratio(t.ink, comp) >= HGIS_WCAG_AAA_MIN_CONTRAST);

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
    fn ui_colors_semantic_helpers_and_scale_match_ash_gold_tokens() {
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
}
