//! The terrain classes of the NAAS (흙토람) soil map: code, legend name, official colour and the short name
//! written over a unit (C++ `SoilMapService.cpp:48-66` `kTerrain`, `:140-150`, `:173-198`).

#[cfg(test)]
#[path = "soil_terrain_tests.rs"]
mod tests;

/// One terrain class (`TerrainClass`, `:49-53`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Terrain {
    pub code: &'static str,
    /// Its name in the legend.
    pub name: &'static str,
    /// The official palette of the 흙토람 legend (`:48`).
    pub rgb: [u8; 3],
    /// Its name over a unit on the map (`terrainLabelExpression`, `:173-198`).
    pub label: &'static str,
}

/// `kTerrain`, `:54-66`, with the label of each code (`:181-195`).
pub const TERRAIN: [Terrain; 11] = [
    Terrain { code: "01", name: "산악지", rgb: [1, 178, 0], label: "산악지" },
    Terrain { code: "02", name: "구릉지", rgb: [177, 210, 93], label: "구릉지" },
    Terrain { code: "03", name: "산록경사지", rgb: [139, 68, 108], label: "산록경사" },
    Terrain { code: "04", name: "곡간지/선상지", rgb: [254, 244, 182], label: "곡간·선상" },
    Terrain { code: "05", name: "해성평탄지", rgb: [132, 186, 230], label: "해성평탄" },
    Terrain { code: "06", name: "하성평탄지", rgb: [192, 239, 245], label: "하성평탄" },
    Terrain { code: "07", name: "고원지", rgb: [78, 78, 78], label: "고원지" },
    Terrain { code: "08", name: "홍적대지", rgb: [254, 160, 0], label: "홍적대지" },
    Terrain { code: "09", name: "용암류대지", rgb: [192, 151, 155], label: "용암대지" },
    Terrain { code: "10", name: "용암류평탄", rgb: [194, 179, 182], label: "용암평탄" },
    Terrain { code: "99", name: "기타", rgb: [255, 255, 255], label: "기타" },
];

/// Name and colour of a code that is none of the eleven (`:143`, `:149`).
pub const UNCLASSED: &str = "미분류";
pub const UNCLASSED_RGB: [u8; 3] = [200, 200, 200];

fn class(code: &str) -> Option<&'static Terrain> {
    TERRAIN.iter().find(|terrain| terrain.code == code)
}

/// `SoilMapService::terrainName`, `:140-144`.
#[must_use]
pub fn terrain_name(code: &str) -> &'static str {
    class(code).map_or(UNCLASSED, |terrain| terrain.name)
}

/// `SoilMapService::terrainColor`, `:146-150`.
#[must_use]
pub fn terrain_colour(code: &str) -> [u8; 3] {
    class(code).map_or(UNCLASSED_RGB, |terrain| terrain.rgb)
}

/// What is written over a unit of this code; nothing for a code that is none of the eleven (`:196`).
#[must_use]
pub fn label_text(code: &str) -> &'static str {
    class(code).map_or("", |terrain| terrain.label)
}

/// Normalizes a raw local SHP/GPKG landform value (2-digit NAAS code, 1-digit integer/decimal string, or
/// official Korean landform name/label) to one of the eleven official NAAS `soil_type_geo` codes
/// (`"01"`..`"10"`, `"99"`). Returns `None` for empty, unrecognised, or non-landform values.
#[must_use]
pub fn normalize_terrain_code(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(t) = class(trimmed) {
        return Some(t.code);
    }
    if trimmed.len() == 1 && trimmed.as_bytes()[0].is_ascii_digit() {
        let padded = format!("0{trimmed}");
        if let Some(t) = class(&padded) {
            return Some(t.code);
        }
    }
    if let Ok(v) = trimmed.parse::<f64>() {
        if v.is_finite() && (1.0..=99.0).contains(&v) && (v - v.round()).abs() < 1e-6 {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = v.round() as u32;
            if let Some(t) = class(&format!("{n:02}")) {
                return Some(t.code);
            }
        }
    }
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    match compact.as_str() {
        "산악지" => Some("01"),
        "구릉지" => Some("02"),
        "산록경사지" | "산록경사" => Some("03"),
        "곡간지/선상지" | "곡간지·선상지" | "곡간지및선상지" | "곡간및선상지" | "곡간/선상지" | "곡간·선상" | "곡간·선상지" | "곡간지" | "선상지" => Some("04"),
        "해성평탄지" | "해성평탄" => Some("05"),
        "하성평탄지" | "하성평탄" => Some("06"),
        "고원지" => Some("07"),
        "홍적대지" => Some("08"),
        "용암류대지" | "용암대지" => Some("09"),
        "용암류평탄" | "용암류평탄지" | "용암평탄" => Some("10"),
        "기타" => Some("99"),
        _ => None,
    }
}

/// Extracts and normalizes an official NAAS `soil_type_geo` code from a GDAL table cell, supporting text,
/// integer, and exact integral float cells (common in Korean ESRI `.dbf` numeric columns).
#[must_use]
pub fn cell_terrain_code(cell: Option<&strata_engine::Cell>) -> Option<&'static str> {
    match cell {
        Some(strata_engine::Cell::Text(s)) => normalize_terrain_code(s),
        Some(strata_engine::Cell::Integer(n)) if (1..=99).contains(n) => {
            normalize_terrain_code(&format!("{n:02}"))
        }
        Some(strata_engine::Cell::Real(v))
            if v.is_finite() && *v >= 1.0 && *v <= 99.0 && (*v - v.round()).abs() < 1e-6 =>
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = v.round() as u32;
            normalize_terrain_code(&format!("{n:02}"))
        }
        _ => None,
    }
}

fn is_blocked_non_landform_column(name: &str, low: &str) -> bool {
    const BLOCKED_EN: [&str; 10] = [
        "code_st", "code_dc", "code_ad", "code_sg", "deepsoil", "soildra", "soildep", "surston",
        "slope", "erosion",
    ];
    const BLOCKED_ID_MEASURE_EN: [&str; 7] = ["_id", "_fid", "_gid", "_seq", "area", "len", "cnt"];
    const BLOCKED_KO: [&str; 12] = [
        "심토", "배수", "토심", "자갈", "경사", "침식", "화학", "비옥", "면적", "길이", "순번", "번호",
    ];
    BLOCKED_EN.iter().any(|b| low == *b || low.contains(b))
        || BLOCKED_ID_MEASURE_EN.iter().any(|b| low.ends_with(b) || low.contains(b))
        || BLOCKED_KO.iter().any(|b| name.contains(b))
}

fn landform_column_rank(name: &str) -> Option<u8> {
    let trimmed = name.trim();
    let low = trimmed.to_ascii_lowercase();
    if low.is_empty() || is_blocked_non_landform_column(trimmed, &low) {
        return None;
    }
    if low == "soil_type_geo" {
        return Some(1);
    }
    if matches!(low.as_str(), "soil_type_" | "tpgrp_tpcd" | "tpgrp_cd" | "soil_t_geo" | "soil_geo" | "tpgrp") {
        return Some(2);
    }
    // Include `"분포지"` / `"분포지\u{fffd}"`: exact 10-byte ESRI `.dbf` UTF-8 truncation of `"분포지형"` (12 bytes).
    if matches!(low.as_str(), "tpgrp_nm" | "topography")
        || matches!(trimmed, "분포지형" | "분포지형코드" | "분포지형명" | "분포지" | "분포지\u{fffd}")
    {
        return Some(3);
    }
    let has_code_or_name_hint = low.contains("cd")
        || low.contains("code")
        || low.contains("nm")
        || low.contains("name")
        || trimmed.contains("코드")
        || trimmed.contains("명")
        || trimmed.contains("유형")
        || trimmed.contains("구분");
    if trimmed.contains("분포지형")
        || (trimmed.contains("분포") && trimmed.contains("지형"))
        || (low.contains("tpgrp") && has_code_or_name_hint)
    {
        return Some(4);
    }
    None
}

/// Selects the highest-priority 분포지형 (`soil_type_geo`) column from a SHP/GPKG schema, returning the
/// exact case-preserved column name. Explicitly rejects non-landform soil attributes (심토토성, 배수등급,
/// 유효토심, 자갈함량, 경사, 침식).
#[must_use]
pub fn pick_landform_column(columns: &[(String, strata_engine::ColumnKind)]) -> Option<String> {
    columns
        .iter()
        .enumerate()
        .filter_map(|(idx, (name, _))| landform_column_rank(name).map(|rank| (rank, idx, name)))
        .min_by_key(|(rank, idx, _)| (*rank, *idx))
        .map(|(_, _, name)| name.clone())
}
