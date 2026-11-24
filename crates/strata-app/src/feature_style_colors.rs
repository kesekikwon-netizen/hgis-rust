//! Stable FNV-1a palette, target/cpp-ref/src/core/LayerStyleKinds.cpp:18-54.
use std::sync::OnceLock;

pub(super) fn color_for_kind(kind: &str, taken: &std::collections::BTreeSet<[u8; 3]>) -> [u8; 3] {
    let hash = kind.trim().bytes().fold(2166136261_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16777619)
    });
    let start = hash as usize % 48;
    static PALETTE: OnceLock<[Option<[u8; 3]>; 48]> = OnceLock::new();
    let palette = PALETTE.get_or_init(|| {
        std::array::from_fn(|i| {
            let c = candidate(i);
            (!near_reserved(c, i)).then_some(c)
        })
    });
    let mut first = None;
    for step in 0..48 {
        if let Some(c) = palette[(start + step * 7) % 48] {
            first.get_or_insert(c);
            if !taken.contains(&c) {
                return c;
            }
        }
    }
    first.unwrap_or_else(|| candidate(start))
}

// QColor::fromHsv(h, 170, v), target/cpp-ref/src/core/LayerStyleKinds.cpp:34-36.
fn candidate(i: usize) -> [u8; 3] {
    let h = (i % 24) as f64 / 4.0;
    let v = if i < 24 { 215.0 } else { 150.0 };
    let c = v * (170.0 / 255.0);
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let rgb = match h as usize {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    rgb.map(|n| (n + v - c).round() as u8)
}

// CIE76/D65 and reserved colours, target/cpp-ref/src/core/LayerStyleDefaults.cpp:17-36,151-177.
fn lab(rgb: [u8; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(|v| {
        let c = f64::from(v) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let pivot = |t: f64| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (24389.0 / 27.0 * t + 16.0) / 116.0
        }
    };
    let x = pivot((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
    let y = pivot(0.2126 * r + 0.7152 * g + 0.0722 * b);
    let z = pivot((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn near_reserved(rgb: [u8; 3], index: usize) -> bool {
    // Candidate saturation=170 and value>=150; only hue 0 meets HeritageStyle.cpp:122-130's red rule.
    if index.is_multiple_of(24) {
        return true;
    }
    let mut reserved = Vec::new();
    for key in [
        "survey_area",
        "feature_poly",
        "feature_line",
        "section_line",
        "control_points",
        "artifact_point",
        "trial_trench",
    ] {
        let s = crate::survey_style::domain_style_for_key(key);
        reserved.push([s.stroke[0], s.stroke[1], s.stroke[2]]);
        if s.fill[3] >= 60 {
            reserved.push([s.fill[0], s.fill[1], s.fill[2]]);
        }
    }
    reserved.extend(strata_refmap::heritage::DATASETS.iter().map(|d| d.colour));
    let a = lab(rgb);
    reserved.into_iter().map(lab).any(|b| {
        a.into_iter()
            .zip(b)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            < 400.0
    })
}
