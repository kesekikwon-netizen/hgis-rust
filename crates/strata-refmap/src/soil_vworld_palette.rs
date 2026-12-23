//! Metadata, authoritative Korean legend labels, and deterministic cartographic palettes for the
//! 5 VWorld Data API 2.0 soil topic datasets (`LT_C_ASITSOILDRA`, `LT_C_ASITSOILDEP`,
//! `LT_C_ASITDEEPSOIL`, `LT_C_ASITSURSTON`, `LT_C_FSDIFRSTS`).
//!
//! VWorld's own `label` / `name` attribute is always preserved verbatim as the authoritative Korean
//! category name — numeric codes are never guessed into invented Korean strings. For the 4
//! agricultural soil property layers whose raw labels are adjectival (`양호`, `불량`, `10미만`),
//! `ka_legend` prefixes the topic name (e.g. `배수등급: 양호`) so multi-layer print legends stay
//! unambiguous. Every identical `ka_legend` maps deterministically to the same `#RRGGBB` fill.

use serde_json::{Map, Value};

use crate::geojson::strip_tags;

/// Stored CRS of all VWorld soil topic GeoPackages (`EPSG:5186`).
pub const STORED_EPSG: u32 = 5186;
/// Standard columns appended to every prepared VWorld soil topic GeoPackage.
pub const COLOUR_COLUMN: &str = "ka_color";
pub const LABEL_COLUMN: &str = "ka_label";
pub const LEGEND_COLUMN: &str = "ka_legend";
pub const RANK_COLUMN: &str = "ka_rank";

/// Five VWorld official soil topic datasets offered alongside 흙토람 분포지형.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoilTopic {
    /// 배수등급 (`LT_C_ASITSOILDRA`) — alluvial/wetland/well-drained differentiation.
    Dra,
    /// 유효토심 (`LT_C_ASITSOILDEP`) — soil depth to bedrock/restricting layer.
    Dep,
    /// 심토토성 (`LT_C_ASITDEEPSOIL`) — subsoil sand/silt/clay texture.
    Tex,
    /// 자갈함량 (`LT_C_ASITSURSTON`) — surface stone/gravel content (alluvial fan cue).
    Stn,
    /// 산림입지토양도 (`LT_C_FSDIFRSTS`) — mountain/forest soil classification.
    Forest,
}

impl SoilTopic {
    #[must_use]
    pub const fn dataset_id(self) -> &'static str {
        match self {
            Self::Dra => "LT_C_ASITSOILDRA",
            Self::Dep => "LT_C_ASITSOILDEP",
            Self::Tex => "LT_C_ASITDEEPSOIL",
            Self::Stn => "LT_C_ASITSURSTON",
            Self::Forest => "LT_C_FSDIFRSTS",
        }
    }

    #[must_use]
    pub const fn table(self) -> &'static str {
        match self {
            Self::Dra => "soil_dra_map",
            Self::Dep => "soil_dep_map",
            Self::Tex => "soil_tex_map",
            Self::Stn => "soil_stn_map",
            Self::Forest => "soil_forest_map",
        }
    }

    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Dra => "배수등급_VWorld.gpkg",
            Self::Dep => "유효토심_VWorld.gpkg",
            Self::Tex => "심토토성_VWorld.gpkg",
            Self::Stn => "자갈함량_VWorld.gpkg",
            Self::Forest => "산림입지토양도_VWorld.gpkg",
        }
    }

    #[must_use]
    pub const fn topic_name(self) -> &'static str {
        match self {
            Self::Dra => "배수등급",
            Self::Dep => "유효토심",
            Self::Tex => "심토토성",
            Self::Stn => "자갈함량",
            Self::Forest => "산림토양",
        }
    }

    #[must_use]
    pub const fn code_field(self) -> &'static str {
        match self {
            Self::Dra => "code_dc",
            Self::Dep => "code_ad",
            Self::Tex => "code_st",
            Self::Stn => "code_sg",
            Self::Forest => "toyanghyun",
        }
    }

    #[must_use]
    pub const fn label_field(self) -> &'static str {
        match self {
            Self::Forest => "name",
            Self::Dra | Self::Dep | Self::Tex | Self::Stn => "label",
        }
    }

    #[must_use]
    pub const fn no_data_message(self) -> &'static str {
        match self {
            Self::Dra => "이 범위에는 VWorld 배수등급 데이터가 없습니다.",
            Self::Dep => "이 범위에는 VWorld 유효토심 데이터가 없습니다.",
            Self::Tex => "이 범위에는 VWorld 심토토성 데이터가 없습니다.",
            Self::Stn => "이 범위에는 VWorld 자갈함량 데이터가 없습니다.",
            Self::Forest => "이 범위에는 VWorld 산림입지토양도 데이터가 없습니다. (산림 외 지역일 수 있습니다)",
        }
    }
}

/// Resolved styling and legend metadata for one VWorld soil feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicStyle {
    pub ka_color: String,
    pub ka_label: String,
    pub ka_legend: String,
    pub ka_rank: i64,
}

fn prop_text(props: Option<&Map<String, Value>>, field: &str) -> String {
    let Some(map) = props else { return String::new() };
    let val = map
        .get(field)
        .or_else(|| map.iter().find(|(k, _)| k.eq_ignore_ascii_case(field)).map(|(_, v)| v));
    match val {
        Some(Value::String(s)) => strip_tags(s).trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn hash_fallback_color(key: &str) -> &'static str {
    const FALLBACK: [&str; 12] = [
        "#8DA77A", "#C4A46B", "#7FA69E", "#B88463", "#9C92B3", "#6F94B2",
        "#C8B872", "#9D7D6A", "#77A87B", "#C48A78", "#8C9CA8", "#B5A684",
    ];
    let mut h: u32 = 2_166_136_261;
    for b in key.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16_777_619);
    }
    FALLBACK[(h as usize) % FALLBACK.len()]
}

fn dra_color_rank(label: &str) -> (&'static str, i64) {
    let n: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    if n.contains("해당없음") || n.contains("미분류") || n.is_empty() { ("#C8C8C8", 99) }
    else if n.contains("매우양호") { ("#D97757", 1) }
    else if n.contains("약간양호") { ("#C5D68A", 3) }
    else if n.contains("양호") { ("#E9B872", 2) }
    else if n.contains("약간불량") { ("#7EB89E", 4) }
    else if n.contains("매우불량") { ("#2B5C8F", 6) }
    else if n.contains("불량") { ("#4A90B8", 5) }
    else { (hash_fallback_color(&n), 50) }
}

fn dep_color_rank(label: &str) -> (&'static str, i64) {
    let n: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    if n.contains("해당없음") || n.contains("미분류") || n.is_empty() { ("#C8C8C8", 99) }
    else if n.contains("20미만") || n.starts_with("0~20") || n.starts_with("0-20") { ("#D4956A", 1) }
    else if n.contains("20~50") || n.contains("20-50") { ("#E3C17A", 2) }
    else if n.contains("50~100") || n.contains("50-100") { ("#9DC183", 3) }
    else if n.contains("100초과") || n.contains("100이상") { ("#3D8B6E", 4) }
    else { (hash_fallback_color(&n), 50) }
}

fn tex_color_rank(label: &str) -> (&'static str, i64) {
    let n: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    if n.contains("해당없음") || n.contains("미분류") || n.is_empty() { ("#C8C8C8", 99) }
    else if n.contains("미사식양질") { ("#7FA886", 5) }
    else if n.contains("미사식질") { ("#6F8E9B", 6) }
    else if n.contains("미사질") { ("#8FB89E", 4) }
    else if n.contains("사질") { ("#EBD48B", 1) }
    else if n.contains("사양질") { ("#D8B46C", 2) }
    else if n.contains("조립질") { ("#C9A462", 3) }
    else if n.contains("식양질") { ("#A9B872", 4) }
    else if n.contains("식질") { ("#B56E5B", 7) }
    else if n.contains("역질") || n.contains("자갈") { ("#B39B84", 8) }
    else { (hash_fallback_color(&n), 50) }
}

fn stn_color_rank(label: &str) -> (&'static str, i64) {
    let n: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    if n.contains("해당없음") || n.contains("미분류") || n.is_empty() { ("#C8C8C8", 99) }
    else if n.contains("없음") || n.contains("10미만") { ("#E8DFB8", 1) }
    else if n.contains("10~35") || n.contains("10-35") || n.contains("약간있음") { ("#C9A56C", 2) }
    else if n.contains("35초과") || n.contains("35이상") || n.contains("많음") { ("#9B6F4B", 3) }
    else if n.contains("암석") { ("#7A726B", 4) }
    else { (hash_fallback_color(&n), 50) }
}

/// Computes forest soil `(color, rank)` strictly from finalized `legend` so identical `ka_legend`
/// strings always produce identical map fill and legend swatch colors.
fn forest_color_rank(legend: &str) -> (&'static str, i64) {
    let trimmed = legend.trim();
    if trimmed.is_empty() || trimmed.contains("미분류") || trimmed.contains("해당없음") {
        return ("#C8C8C8", 99);
    }
    let code = trimmed
        .rsplit_once('(')
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_uppercase();
    if code.starts_with("B1") || code.starts_with("B₁") { ("#BFA06A", 1) }
    else if code.starts_with("B2") || code.starts_with("B₂") { ("#A8B872", 2) }
    else if code.starts_with("B3") || code.starts_with("B₃") { ("#7FA878", 3) }
    else if code.starts_with("B4") || code.starts_with("B₄") { ("#5E947A", 4) }
    else if code.starts_with('B') || trimmed.contains("갈색") { ("#96A66E", 5) }
    else if code.starts_with('R') || trimmed.contains("적색") || trimmed.contains("적황") { ("#C97A57", 6) }
    else if code.starts_with("ER") || trimmed.contains("침식") { ("#D4B475", 7) }
    else if code.starts_with("IM") || code.starts_with('L') || trimmed.contains("미숙") || trimmed.contains("암쇄") { ("#9C9488", 8) }
    else if code.starts_with('G') || code.starts_with('W') || trimmed.contains("습") { ("#5E92A8", 9) }
    else if code.starts_with('V') || trimmed.contains("화산") { ("#7D6E83", 10) }
    else { (hash_fallback_color(trimmed), 50) }
}

/// Computes authoritative `ka_legend`, `ka_label`, deterministic `ka_color`, and `ka_rank`.
/// Guarantees that identical `ka_legend` strings always receive identical `ka_color`.
#[must_use]
pub fn classify_feature(topic: SoilTopic, props: Option<&Map<String, Value>>) -> TopicStyle {
    let raw_code = prop_text(props, topic.code_field());
    let raw_label = prop_text(props, topic.label_field());
    if topic == SoilTopic::Forest {
        let legend = match (raw_label.is_empty(), raw_code.is_empty()) {
            (false, false) if raw_label.contains(&raw_code) => raw_label.clone(),
            (false, false) => format!("{raw_label} ({raw_code})"),
            (false, true) => raw_label.clone(),
            (true, false) => format!("산림토양 ({raw_code})"),
            (true, true) => "산림토양: 미분류".to_owned(),
        };
        let short = if !raw_code.is_empty() { raw_code.clone() } else if !raw_label.is_empty() { raw_label.clone() } else { String::new() };
        let (color, rank) = forest_color_rank(&legend);
        return TopicStyle { ka_color: color.to_owned(), ka_label: short, ka_legend: legend, ka_rank: rank };
    }
    let display = if !raw_label.is_empty() {
        raw_label
    } else if !raw_code.is_empty() {
        format!("코드 {raw_code}")
    } else {
        "미분류".to_owned()
    };
    let legend = format!("{}: {display}", topic.topic_name());
    let (color, rank) = match topic {
        SoilTopic::Dra => dra_color_rank(&display),
        SoilTopic::Dep => dep_color_rank(&display),
        SoilTopic::Tex => tex_color_rank(&display),
        SoilTopic::Stn => stn_color_rank(&display),
        SoilTopic::Forest => unreachable!(),
    };
    let short = if display == "미분류" { String::new() } else { display };
    TopicStyle { ka_color: color.to_owned(), ka_label: short, ka_legend: legend, ka_rank: rank }
}
