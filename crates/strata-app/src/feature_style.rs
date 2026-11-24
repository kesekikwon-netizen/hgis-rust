//! Automatic polygon looks, target/cpp-ref/src/core/FeatureRecordStyle.cpp:119-137.
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StyleMode {
    #[default]
    Single,
    ByKind,
    Preset,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Pattern {
    #[default]
    None,
    Bdiagonal,
    Fdiagonal,
    Horizontal,
    Vertical,
    Cross,
    Diagcross,
    Dots,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Classification {
    pub(crate) kind_color: Option<[u8; 3]>,
    pub(crate) period_color: Option<[u8; 3]>,
    pub(crate) pattern: Pattern,
}

impl Classification {
    // target/cpp-ref/src/core/LayerStyleKinds.cpp:96-111, FeatureRecordStyle.cpp:119-137.
    pub(crate) fn resolve(
        self,
        mut base: crate::survey_style::DomainStyle,
    ) -> (crate::survey_style::DomainStyle, Pattern) {
        match base.mode {
            StyleMode::Single => (base, Pattern::None),
            StyleMode::ByKind => {
                base.dashed = false;
                if let Some([r, g, b]) = self.kind_color {
                    base.fill = [r, g, b, 150];
                    let d = |v: u8| ((u16::from(v) * 100 + 80) / 160) as u8;
                    base.stroke = [d(r), d(g), d(b), 255];
                }
                (base, Pattern::None)
            }
            StyleMode::Preset => {
                base.fill = self.period_color.map_or([0; 4], |[r, g, b]| [r, g, b, 190]);
                base.stroke = [63, 63, 70, 255];
                base.stroke_width_mm = 0.6;
                base.casing = None;
                base.dashed = false;
                (base, self.pattern)
            }
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct KindPreset {
    id: String,
    label: String,
    pattern: Pattern,
}

#[derive(Debug, serde::Deserialize)]
struct PeriodPreset {
    id: String,
    label: String,
    color: String,
}

#[derive(Debug, serde::Deserialize)]
struct Presets {
    kinds: Vec<KindPreset>,
    periods: Vec<PeriodPreset>,
}

fn presets() -> &'static Presets {
    static PRESETS: std::sync::OnceLock<Presets> = std::sync::OnceLock::new();
    PRESETS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/styles/feature_presets.json"))
            .expect("tracked feature presets")
    })
}

// Raw categories sorted as QString, target/cpp-ref/src/core/LayerStyleKinds.cpp:66-98.
// O(n log n), with at most 48 fixed-palette probes per kind, once per changed table.
pub(crate) fn kind_colors(values: impl Iterator<Item = String>) -> BTreeMap<String, [u8; 3]> {
    let mut kinds: Vec<_> = values.filter(|k| !k.trim().is_empty()).collect();
    kinds.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    kinds.dedup();
    let mut out = BTreeMap::new();
    let mut taken = std::collections::BTreeSet::new();
    for kind in kinds {
        let color = colors::color_for_kind(&kind, &taken);
        taken.insert(color);
        out.insert(kind, color);
    }
    out
}

pub(crate) fn classify(kind: &str, period: &str, color: Option<[u8; 3]>) -> Classification {
    let presets = presets();
    let k = crate::feature_form::kind_key(kind);
    let p = crate::feature_form::period_key(period);
    let pattern = presets
        .kinds
        .iter()
        .find(|v| v.label == k || v.id.eq_ignore_ascii_case(&k))
        .map_or(Pattern::None, |v| v.pattern);
    let period_color = presets
        .periods
        .iter()
        .find(|v| v.label == p || v.id.eq_ignore_ascii_case(&p))
        .and_then(|v| v.color.strip_prefix('#'))
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]);
    Classification {
        kind_color: color,
        period_color,
        pattern,
    }
}

#[path = "feature_style_colors.rs"]
mod colors;

#[cfg(test)]
#[path = "feature_style_tests.rs"]
mod tests;
