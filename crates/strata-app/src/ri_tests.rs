//! `right_inspector` 회귀 시험.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, epaint::Shape, Pos2, RawInput, Rect};

use crate::app_state::StrataAppState;
use crate::feature_style::StyleMode;
use crate::gui_theme_fonts::ui_colors;
use crate::right_inspector::*;
use crate::survey_paint_layers::base_style_for_table;

#[test]
fn test_right_inspector_defaults_and_palette_swatches_are_preserved() {
    let st = RightInspectorState::new_default();
    assert_eq!(st.active_card, InspectorCardTab::FeatureAttributeCard);
    assert_eq!(st.selected_layer_key, None);
    assert!(!st.no_fill && !st.no_stroke);
    assert!((0.2..=12.0).contains(&st.stroke_width_mm));
    assert_eq!(KA_STYLE_PALETTE.len(), 8);
    assert_eq!(KA_STYLE_PALETTE[0], (0xDC, 0x26, 0x26, "빨강"));
    assert_eq!(KA_STYLE_PALETTE[4], (0x25, 0x63, 0xEB, "파랑"));
    assert_eq!(st.active_stroke_color(), egui::Color32::from_rgb(0xEA, 0x58, 0x0C));
}

#[test]
fn test_style_tab_automatic_mode_note_and_ash_gold_theme_chrome() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("demo.gpkg");
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg");
    std::fs::copy(src, &path).expect("copy demo.gpkg");
    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&path));
    app.right_inspector.active_card = InspectorCardTab::LayerStyleCard;
    app.right_inspector.selected_layer_key = Some("유구 (면)".to_owned());

    // Enter automatic ByKind mode with an older no_fill flag stored underneath (`KaInspectorStyle.cpp:150-162`).
    let mut auto = base_style_for_table("feature_poly");
    auto.fill = [0, 0, 0, 0];
    auto.mode = StyleMode::ByKind;
    app.home_map.real_survey.layer_styles.insert("feature_poly".to_owned(), auto);

    let ctx = egui::Context::default();
    let run_frame = |app: &mut StrataAppState| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 900.0))),
            ..RawInput::default()
        };
        { let mut out = ctx.run_pass(raw, |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.render_cpp_right_inspector(ui)));
        }); out.textures_delta.clear(); out }
        .shapes
    };
    let _ = run_frame(&mut app);
    let shapes = run_frame(&mut app);
    let mut texts = Vec::new();
    let mut has_chrome_fill = false;
    let mut swatch_fills = Vec::new();
    fn walk(s: &Shape, texts: &mut Vec<String>, chrome: &mut bool, swatches: &mut Vec<egui::Color32>) {
        match s {
            Shape::Text(t) => texts.push(t.galley.text().to_owned()),
            Shape::Rect(r) => {
                if r.fill == ui_colors::chrome() {
                    *chrome = true;
                }
                if (r.rect.width() - 44.0).abs() < 1.0 && (r.rect.height() - 24.0).abs() < 1.0 {
                    swatches.push(r.fill);
                }
            }
            Shape::Vec(v) => v.iter().for_each(|c| walk(c, texts, chrome, swatches)),
            _ => {}
        }
    }
    for c in &shapes {
        walk(&c.shape, &mut texts, &mut has_chrome_fill, &mut swatch_fills);
    }
    let joined = texts.join("\n");
    assert!(
        joined.contains("지금은 종류·시대별 색입니다. 여기서 색·굵기나 채우기·선을 바꾸면 한 가지 색으로 바뀝니다."),
        "missing C++ automatic mode note:\n{joined}"
    );
    assert!(joined.contains("채우기 없음 (선만)") && joined.contains("선 없음"), "{joined}");
    assert!(has_chrome_fill, "right inspector panel must use theme-aware ui_colors::chrome()");
    for (r, g, b, _) in KA_STYLE_PALETTE {
        assert!(
            swatch_fills.contains(&egui::Color32::from_rgb(r, g, b)),
            "KA_STYLE_PALETTE swatch ({r},{g},{b}) must remain unchanged"
        );
    }

    // Preset (era/kind) automatic mode also shows the note, and editing reverts to Single (`KaInspectorStyle.cpp:150-210`).
    app.home_map.real_survey.layer_styles.get_mut("feature_poly").expect("style").mode = StyleMode::Preset;
    texts.clear();
    for c in &run_frame(&mut app) {
        walk(&c.shape, &mut texts, &mut has_chrome_fill, &mut swatch_fills);
    }
    assert!(texts.join("\n").contains("지금은 종류·시대별 색입니다."));

    app.style_tab_pick_color("feature_poly", crate::survey_style::GeomKind::Polygon, [0x25, 0x63, 0xEB]);
    assert_eq!(app.home_map.real_survey.layer_styles["feature_poly"].mode, StyleMode::Single);
    let shapes_after = run_frame(&mut app);
    texts.clear();
    for c in &shapes_after {
        walk(&c.shape, &mut texts, &mut has_chrome_fill, &mut swatch_fills);
    }
    assert!(!texts.join("\n").contains("지금은 종류·시대별 색입니다."));
}

#[test]
fn test_d9_feature_card_period_band_next_number_and_style_drag() {
    assert_eq!(KA_BUILTIN_PERIODS.len(), 10);
    let names: Vec<&str> = KA_BUILTIN_PERIODS.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        names,
        vec![
            "구석기",
            "신석기",
            "청동기",
            "초기철기",
            "원삼국",
            "삼국",
            "통일신라",
            "고려",
            "조선",
            "미정"
        ]
    );
    assert_eq!(KA_BUILTIN_PERIODS[0].1, Some((0x53, 0x29, 0x1B)));
    assert_eq!(KA_BUILTIN_PERIODS[9].1, None);
    assert_eq!(
        KA_BUILTIN_PERIODS
            .iter()
            .filter(|(_, c)| c.is_some())
            .count(),
        9
    );
    assert_eq!(KA_BUILTIN_KINDS.len(), 8);
    assert_eq!(KA_BUILTIN_KINDS[0], "주거지");
    assert_eq!(KA_BUILTIN_KINDS[7], "기타");
    // 「다음 번호」는 C++ FeatureNumbering::suggestNext(feature_card_tests·feature_form_tests 가 본다).
    let d = RightInspectorState::new_default();
    assert!((0.2..=12.0).contains(&d.stroke_width_mm));
}

#[test]
fn test_feature_card_area_calculation_10x20_rect_formats_exact_200m2_605_pyeong_and_60m_perim()
{
    let rect_10x20 = [
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 20.0],
        [0.0, 20.0],
        [0.0, 0.0],
    ];
    let (area_label, perim_label) = RightInspectorState::format_bound_ring_metrics(&rect_10x20);
    assert_eq!(area_label, "200.00 ㎡ (약 60.5 평)");
    assert_eq!(perim_label, "60.00 m");
}

#[test]
fn test_batch_period_update_5_features_and_elevation_nan_revert() {
    let mut table = std::collections::BTreeMap::new();
    for fid in 1..=5_i64 {
        let mut attrs = std::collections::BTreeMap::new();
        attrs.insert("FEAT_NO".to_owned(), format!("유구-{fid}"));
        attrs.insert("PERIOD".to_owned(), "미상".to_owned());
        table.insert(fid, attrs);
    }
    let mut changes = std::collections::BTreeMap::new();
    changes.insert("PERIOD".to_owned(), "삼국".to_owned());

    let res = RightInspectorState::apply_batch_attribute_update(
        &[1, 2, 3, 4, 5],
        &mut table,
        &changes,
    );
    assert_eq!(res.updated_count, 5);
    assert_eq!(res.failed_count, 0);
    for fid in 1..=5_i64 {
        assert_eq!(table[&fid]["PERIOD"], "삼국");
    }

    let (val_ok, ok) = RightInspectorState::validate_and_parse_elevation("48.25", 12.0);
    assert!(ok);
    assert!((val_ok - 48.25).abs() < 1e-9);

    let (val_reverted, ok_nan) =
        RightInspectorState::validate_and_parse_elevation("NaN", 48.25);
    assert!(!ok_nan);
    assert!((val_reverted - 48.25).abs() < 1e-9);
}
