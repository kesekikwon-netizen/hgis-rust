//! Expected behaviour from target/cpp-ref/tests/test_presets.cpp:149-208 and test_layer_styles.cpp:85-130.
use super::*;

#[test]
fn preset_matches_json_period_and_kind_spelling() {
    for (kind, pattern) in [
        ("주거지", Pattern::None),
        ("수혈", Pattern::Bdiagonal),
        ("구", Pattern::Horizontal),
        ("도랑", Pattern::Vertical),
        ("분묘", Pattern::Fdiagonal),
        ("가마", Pattern::Cross),
        ("유물", Pattern::Diagcross),
        ("기타", Pattern::Dots),
    ] {
        assert_eq!(classify(kind, "", None).pattern, pattern);
    }
    for (kind, period, color, pattern) in [
        ("主", "청동기", [0x7a, 0x57, 0x37], Pattern::None),
        (
            " 주거 지 ",
            "청동기 시대",
            [0x7a, 0x57, 0x37],
            Pattern::None,
        ),
        (
            "pit",
            "three_kingdoms",
            [0xab, 0xa5, 0x71],
            Pattern::Bdiagonal,
        ),
        ("분묘", "조선", [0xd3, 0xf8, 0xc4], Pattern::Fdiagonal),
        ("가마", "고려", [0xc7, 0xdc, 0xa6], Pattern::Cross),
    ] {
        let c = classify(kind, period, None);
        assert_eq!(c.period_color, Some(color), "period {period}");
        assert_eq!(c.pattern, pattern, "kind {kind}");
    }
}

#[test]
fn unknown_period_retains_kind_hatch_without_invented_fill() {
    let c = classify("수혈", "미정", None);
    assert_eq!(c.pattern, Pattern::Bdiagonal);
    assert_eq!(c.period_color, None);
    assert_eq!(classify("토기가마", "", None).pattern, Pattern::None);
    assert_eq!(classify("", "미상", None).period_color, None);
    let mut base = crate::survey_style::domain_style_for_key("feature_poly");
    base.mode = StyleMode::Preset;
    let (s, _) = c.resolve(base);
    assert_eq!(s.fill[3], 0);
    assert_eq!(
        s.stroke,
        [63, 63, 70, 255],
        "unknown periods stay visibly outlined"
    );
    base.mode = StyleMode::ByKind;
    base.dashed = true;
    assert!(
        !Classification::default().resolve(base).0.dashed,
        "unclassified kind category also uses a solid outline"
    );
}

#[test]
fn kind_colors_are_stable_distinct_sorted_and_empty_is_unclassified() {
    let a = kind_colors(
        ["주거지", "수혈", "", "  ", "가마"]
            .into_iter()
            .map(str::to_owned),
    );
    let b = kind_colors(
        ["가마", "수혈", "주거지", "주거지"]
            .into_iter()
            .map(str::to_owned),
    );
    assert_eq!(
        a.len(),
        3,
        "empty kinds use the layer fallback, not a colour category"
    );
    assert_eq!(a, b, "record order cannot recolour a kind");
    assert_ne!(a["주거지"], a["수혈"]);
    assert_ne!(a["가마"], a["수혈"]);
    let c = classify("주거지", "", a.get("주거지").copied());
    assert_eq!(c.kind_color, Some(a["주거지"]));
}
