//! Source resolution for right-click single-layer EPSG:5179 SHP export (`S3-EXP5179`).
//! Produces a `Send + 'static` snapshot (`MemoryLayerExport` or file `SubmitSource`) so the
//! background worker never touches `StrataAppState` or mutates source files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use strata_engine::{
    MemoryFeature, MemoryFieldDef, MemoryFieldKind, MemoryGeomType, MemoryLayerExport, MemoryValue,
    SubmitSource,
};
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::schema::LegendGroup;

use crate::app_state::picture_layers::PICTURE_PREFIX;
use crate::app_state::StrataAppState;
use crate::ref_vector::data::Look;
use crate::ref_vector::text::provider_encoding;
use crate::survey_folder::survey_folder;

const RASTER_MSG: &str = "래스터·배경 지도 레이어는 SHP(EPSG:5179)로 내보낼 수 없습니다.";
const NO_CRS_MSG: &str = "좌표계가 없는 레이어는 EPSG:5179로 내보낼 수 없습니다.";
const EMPTY_MSG: &str = "이 레이어에는 도형이 없습니다.";
const MISSING_FILE_MSG: &str = "레이어 파일을 찾을 수 없습니다. 자료를 다시 열어 주세요.";

/// Resolved `Send + 'static` source for background EPSG:5179 SHP export.
pub(crate) enum Export5179JobSource {
    File { source: SubmitSource, source_encoding: Option<String> },
    Memory(MemoryLayerExport),
}

/// Parses `user:buffer_ring_<m>` (`true`) or `user:buffer_label_<m>` (`false`).
pub(crate) fn parse_buffer_key(key: &str) -> Option<(u32, bool)> {
    if let Some(m) = key.strip_prefix("user:buffer_ring_") {
        return m.parse::<u32>().ok().filter(|&v| v > 0).map(|v| (v, true));
    }
    key.strip_prefix("user:buffer_label_").and_then(|m| m.parse::<u32>().ok().filter(|&v| v > 0)).map(|v| (v, false))
}

/// Resolves the `contours.gpkg` backing `contour:<stem>:points` (sibling `:lines` spec first, then
/// `<survey_folder>/측량등고선/<stem>/contours.gpkg`, `survey_contour_make.rs:88-126`).
pub(crate) fn resolve_contour_points_gpkg(app: &StrataAppState, key: &str) -> Option<PathBuf> {
    let stem = key.strip_prefix("contour:")?.strip_suffix(":points")?;
    if stem.is_empty() || stem == "." || stem == ".." || stem.contains('/') || stem.contains('\\') {
        return None;
    }
    if let Some(spec) = app.ref_vectors.spec_of(&format!("contour:{stem}:lines")) {
        return Some(spec.file.clone());
    }
    survey_folder(app.survey_path.as_deref()).map(|root| root.join("측량등고선").join(stem).join("contours.gpkg"))
}

fn col_def(name: impl Into<String>, kind: MemoryFieldKind, width: i32) -> MemoryFieldDef {
    MemoryFieldDef { name: name.into(), kind, width, precision: 0 }
}

fn parse_sql_width(decl: &str) -> i32 {
    let Some(open) = decl.find('(') else { return 0 };
    let rest = &decl[open + 1..];
    rest[..rest.find([',', ')']).unwrap_or(rest.len())].trim().parse::<i32>().ok().filter(|&w| w > 0).unwrap_or(0)
}

/// Maps SQLite column declarations to DBF-safe kinds; all SQLite integer columns map to
/// `Integer64` so 64-bit values never overflow `i32` (`S3-EXP5179-FIX1` P1-6).
fn sql_col_kind(decl: &str) -> (MemoryFieldKind, i32) {
    let up = decl.trim().to_ascii_uppercase();
    let base = up.split('(').next().unwrap_or("").trim();
    if base.contains("DATETIME") || base.contains("TIMESTAMP") { (MemoryFieldKind::DateTime, 0) }
    else if base == "DATE" { (MemoryFieldKind::Date, 0) }
    else if base.contains("BOOL") { (MemoryFieldKind::Boolean, 0) }
    else if base.contains("INT") { (MemoryFieldKind::Integer64, 0) }
    else if ["REAL", "DOUBLE", "FLOAT", "NUM", "DEC"].iter().any(|k| base.contains(k)) { (MemoryFieldKind::Real, 0) }
    else { (MemoryFieldKind::String, parse_sql_width(&up)) }
}

fn format_datetime_for_shp(raw: &str) -> String {
    let s = raw.trim().replace('-', "/").replace('T', " ");
    let (Some(head), Some(rest)) = (s.get(..17), s.get(17..)) else { return s };
    let digits = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
    if digits == 0 { return s; }
    let Ok(secs) = rest[..digits].parse::<f64>() else { return s };
    format!("{head}{secs:06.3}")
}

fn parse_cell(col: &str, raw: Option<&String>, kind: MemoryFieldKind) -> Result<MemoryValue, String> {
    let Some(text) = raw else { return Ok(MemoryValue::Null) };
    let t = text.trim();
    match kind {
        MemoryFieldKind::String => Ok(MemoryValue::Text(text.clone())),
        MemoryFieldKind::Integer | MemoryFieldKind::Integer64 => {
            if t.is_empty() { Ok(MemoryValue::Null) }
            else { t.parse::<i64>().map(MemoryValue::Int).map_err(|_| format!("「{col}」 열의 정수 값이 올바르지 않습니다: {t}")) }
        }
        MemoryFieldKind::Real => {
            if t.is_empty() { Ok(MemoryValue::Null) }
            else {
                t.parse::<f64>().ok().filter(|v| v.is_finite()).map(MemoryValue::Real)
                    .ok_or_else(|| format!("「{col}」 열의 숫자 값이 올바르지 않습니다: {t}"))
            }
        }
        MemoryFieldKind::Boolean => {
            if t.is_empty() { Ok(MemoryValue::Null) }
            else {
                match t.to_ascii_lowercase().as_str() {
                    "1" | "true" | "t" | "yes" => Ok(MemoryValue::Bool(true)),
                    "0" | "false" | "f" | "no" => Ok(MemoryValue::Bool(false)),
                    _ => Err(format!("「{col}」 열의 참/거짓 값이 올바르지 않습니다: {t}")),
                }
            }
        }
        MemoryFieldKind::Date => Ok(if t.is_empty() { MemoryValue::Null } else { MemoryValue::Text(t.replace('-', "/")) }),
        MemoryFieldKind::DateTime => Ok(if t.is_empty() { MemoryValue::Null } else { MemoryValue::Text(format_datetime_for_shp(t)) }),
    }
}

fn geom_from_token(token: &str) -> Option<MemoryGeomType> {
    let up = token.trim().to_ascii_uppercase();
    if up.contains("MULTIPOLYGON") { Some(MemoryGeomType::MultiPolygon) }
    else if up.contains("POLYGON") { Some(MemoryGeomType::Polygon) }
    else if up.contains("MULTILINESTRING") { Some(MemoryGeomType::MultiLineString) }
    else if up.contains("LINE") { Some(MemoryGeomType::LineString) }
    else if up.contains("MULTIPOINT") { Some(MemoryGeomType::MultiPoint) }
    else if up.contains("POINT") { Some(MemoryGeomType::Point) }
    else { None }
}

type CardDraftOverlay = (i64, BTreeMap<String, String>);

/// Overlays uncommitted card drafts READ-ONLY for the exported table only (`S3-EXP5179-FIX1` P0-4),
/// never mutating `StrataAppState`, `card_drafts`, undo history, or `is_dirty`.
fn card_draft_overlay(app: &StrataAppState, t: &SurveyFileTable) -> Result<Option<CardDraftOverlay>, String> {
    let Some(card) = app.home_map.card.as_ref().filter(|c| c.table == t.table) else { return Ok(None) };
    if app.home_map.card_drafts.is_empty() { return Ok(None); }
    let Some(feat) = t.layer.features.iter().find(|f| f.fid == card.fid) else { return Ok(None) };
    let mut attrs = feat.attributes.clone();
    for (field, text) in &app.home_map.card_drafts {
        match crate::feature_card::card_value(t, card.fid, field, text) {
            Ok(Some(changes)) => {
                for (col, val) in changes {
                    if let Some(v) = val { attrs.insert(col, v); } else { attrs.remove(&col); }
                }
            }
            Ok(None) => {}
            Err(e) => return Err(format!("속성 카드 「{field}」 값 오류: {e}")),
        }
    }
    Ok(Some((card.fid, attrs)))
}

fn snapshot_survey_table(app: &StrataAppState, t: &SurveyFileTable, title: &str) -> Result<MemoryLayerExport, String> {
    if t.srs_id <= 0 { return Err(NO_CRS_MSG.to_owned()); }
    if t.layer.features.is_empty() { return Err(EMPTY_MSG.to_owned()); }
    let geom_type = geom_from_token(&t.geometry_type)
        .or_else(|| t.layer.features.iter().find_map(|f| geom_from_token(&f.wkt_geom)))
        .ok_or_else(|| EMPTY_MSG.to_owned())?;
    let overlay = card_draft_overlay(app, t)?;
    let mut fields = vec![col_def("fid", MemoryFieldKind::Integer64, 0)];
    let mut col_names: Vec<&str> = Vec::new();
    for (name, decl) in &t.columns {
        if !name.eq_ignore_ascii_case("fid") {
            let (kind, width) = sql_col_kind(decl);
            fields.push(col_def(name.clone(), kind, width));
            col_names.push(name.as_str());
        }
    }
    let mut ordered: Vec<_> = t.layer.features.iter().collect();
    ordered.sort_by(|a, b| match (a.fid > 0, b.fid > 0) {
        (true, true) => a.fid.cmp(&b.fid),
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (false, false) => b.fid.cmp(&a.fid),
    });
    let mut next_pos = ordered.iter().filter(|f| f.fid > 0).map(|f| f.fid).max().unwrap_or(0) + 1;
    let mut features = Vec::with_capacity(ordered.len());
    for feat in ordered {
        let export_fid = if feat.fid > 0 { feat.fid } else { let id = next_pos; next_pos += 1; id };
        let attrs = overlay.as_ref().filter(|(fid, _)| *fid == feat.fid).map_or(&feat.attributes, |(_, m)| m);
        let mut values = Vec::with_capacity(fields.len());
        values.push(MemoryValue::Int(export_fid));
        for (col_name, def) in col_names.iter().zip(&fields[1..]) {
            values.push(parse_cell(col_name, attrs.get(*col_name), def.kind)?);
        }
        features.push(MemoryFeature { wkt: feat.wkt_geom.clone(), values });
    }
    Ok(MemoryLayerExport { title: title.to_owned(), source_epsg: t.srs_id, geom_type, fields, features })
}

fn snapshot_buffer_layer(app: &StrataAppState, meters: u32, is_ring: bool, title: &str) -> Result<MemoryLayerExport, String> {
    let ring = app.home_map.real_survey.distance_rings.get(&meters).ok_or_else(|| MISSING_FILE_MSG.to_owned())?;
    let epsg = i32::try_from(ring.crs.epsg_code()).map_err(|_| NO_CRS_MSG.to_owned())?;
    let (geom_type, col_name, text, wkts): (_, &str, String, Vec<String>) = if is_ring {
        if ring.lines.is_empty() { return Err(EMPTY_MSG.to_owned()); }
        let mut out = Vec::with_capacity(ring.lines.len());
        for line in &ring.lines {
            if line.len() < 2 || !line.iter().flatten().all(|v| v.is_finite()) {
                return Err("주변 거리 경계 도형 좌표가 올바르지 않습니다.".to_owned());
            }
            let pts: Vec<String> = line.iter().map(|p| format!("{} {}", p[0], p[1])).collect();
            out.push(format!("LINESTRING({})", pts.join(",")));
        }
        (MemoryGeomType::LineString, "note", format!("주변 {meters}m"), out)
    } else {
        if ring.labels.is_empty() { return Err(EMPTY_MSG.to_owned()); }
        let mut out = Vec::with_capacity(ring.labels.len());
        for pt in &ring.labels {
            if !pt[0].is_finite() || !pt[1].is_finite() {
                return Err("주변 거리 글자 좌표가 올바르지 않습니다.".to_owned());
            }
            out.push(format!("POINT({} {})", pt[0], pt[1]));
        }
        (MemoryGeomType::Point, "label", format!("{meters}m"), out)
    };
    let features = wkts
        .into_iter()
        .enumerate()
        .map(|(i, wkt)| MemoryFeature { wkt, values: vec![MemoryValue::Int((i + 1) as i64), MemoryValue::Text(text.clone())] })
        .collect();
    Ok(MemoryLayerExport {
        title: title.to_owned(), source_epsg: epsg, geom_type,
        fields: vec![col_def("fid", MemoryFieldKind::Integer64, 0), col_def(col_name, MemoryFieldKind::String, 0)],
        features,
    })
}

/// Normalizes a shapefile's `.cpg`/provider encoding token, stripping UTF-8 BOM and avoiding
/// false-matching non-Korean ANSI code pages such as `ANSI 1252` (`S3-EXP5179-FIX1` P1-3).
pub(crate) fn normalized_shp_encoding(path: &Path) -> Option<String> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp")) { return None; }
    let raw = provider_encoding(path);
    let cleaned = raw.trim().trim_start_matches('\u{FEFF}').trim();
    match cleaned.to_ascii_uppercase().as_str() {
        "UTF-8" | "UTF8" | "65001" | "CP65001" => Some("UTF-8".to_owned()),
        "" | "CP949" | "949" | "MS949" | "ANSI" | "ANSI 949" | "EUC-KR" | "EUCKR"
            | "KS_C_5601-1987" | "SYSTEM" => Some("CP949".to_owned()),
        _ => Some(cleaned.to_owned()),
    }
}

/// Cheap pre-dialog check returning the layer title without cloning geometry/attributes.
pub(crate) fn prevalidate_export5179(app: &StrataAppState, key: &str) -> Result<String, String> {
    let entry = app.left_layers.entries.iter().find(|e| e.layer_key == key)
        .ok_or_else(|| "선택한 레이어를 찾을 수 없습니다.".to_owned())?;
    let title = entry.label_ko.clone();
    let is_picture = key.starts_with(PICTURE_PREFIX) || app.pictures.layers.iter().any(|p| p.key == key);
    if entry.group == LegendGroup::Basemap || key == "vworld_cadastral_wms"
        || crate::ref_tile_layers::ref_tile_layer(key).is_some() || is_picture
    {
        return Err(RASTER_MSG.to_owned());
    }
    if let Some(table) = app.survey_tables.iter().find(|t| t.table == key) {
        if table.srs_id <= 0 { return Err(NO_CRS_MSG.to_owned()); }
        if table.layer.features.is_empty() { return Err(EMPTY_MSG.to_owned()); }
        return Ok(title);
    }
    if let Some((meters, is_ring)) = parse_buffer_key(key) {
        let ring = app.home_map.real_survey.distance_rings.get(&meters).ok_or_else(|| MISSING_FILE_MSG.to_owned())?;
        if (is_ring && ring.lines.is_empty()) || (!is_ring && ring.labels.is_empty()) { return Err(EMPTY_MSG.to_owned()); }
        return Ok(title);
    }
    if key.starts_with("contour:") && key.ends_with(":points") {
        let gpkg = resolve_contour_points_gpkg(app, key).ok_or_else(|| MISSING_FILE_MSG.to_owned())?;
        return if gpkg.is_file() { Ok(title) } else { Err(MISSING_FILE_MSG.to_owned()) };
    }
    if let Some(spec) = app.ref_vectors.spec_of(key) {
        if matches!(spec.look, Look::Heights { .. } | Look::Relief { .. }) { return Err(RASTER_MSG.to_owned()); }
        if app.ref_vectors.is_raw_local(key) { return Err(NO_CRS_MSG.to_owned()); }
        return if spec.file.is_file() { Ok(title) } else { Err(MISSING_FILE_MSG.to_owned()) };
    }
    Err(MISSING_FILE_MSG.to_owned())
}

/// Resolves the clicked legend layer `key` into a `Send + 'static` export job source (read-only).
pub(crate) fn resolve_export5179_source(app: &StrataAppState, key: &str) -> Result<(String, Export5179JobSource), String> {
    let title = prevalidate_export5179(app, key)?;
    if let Some(table) = app.survey_tables.iter().find(|t| t.table == key) {
        return snapshot_survey_table(app, table, &title).map(|mem| (title, Export5179JobSource::Memory(mem)));
    }
    if let Some((meters, is_ring)) = parse_buffer_key(key) {
        return snapshot_buffer_layer(app, meters, is_ring, &title).map(|mem| (title, Export5179JobSource::Memory(mem)));
    }
    if key.starts_with("contour:") && key.ends_with(":points") {
        let gpkg = resolve_contour_points_gpkg(app, key).ok_or_else(|| MISSING_FILE_MSG.to_owned())?;
        return Ok((title.clone(), Export5179JobSource::File {
            source: SubmitSource { gpkg, table: "survey_points".to_owned(), title },
            source_encoding: None,
        }));
    }
    let spec = app.ref_vectors.spec_of(key).ok_or_else(|| MISSING_FILE_MSG.to_owned())?;
    let source_encoding = normalized_shp_encoding(&spec.file);
    Ok((title.clone(), Export5179JobSource::File {
        source: SubmitSource { gpkg: spec.file.clone(), table: spec.table.clone(), title },
        source_encoding,
    }))
}
