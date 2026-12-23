//! VWorld Data API 2.0 soil topic fetcher for the 5 official datasets under 「토양」 right-click:
//! `LT_C_ASITSOILDRA` (배수등급), `LT_C_ASITSOILDEP` (유효토심), `LT_C_ASITDEEPSOIL` (심토토성),
//! `LT_C_ASITSURSTON` (자갈함량), `LT_C_FSDIFRSTS` (산림입지토양도).
//!
//! Fetches via `soil_vworld_fetch.rs` + `tiled_fetch::fetch`, reprojects through PROJ to
//! `EPSG:5186`, clips with prepared `ScopeTest::cut_polygon`, and writes `ka_color` / `ka_label` /
//! `ka_legend` / `ka_rank` columns for Map, Drawing, Vector PDF, and Legend rendering.

use std::cell::Cell as StdCell;
use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;
use strata_engine::{polygon_area, write_new_table, Cell, ColumnKind, Row, Scope, ShapeKind, Shapes, TableLayout, Transformer};

use crate::collection::feature_collection;
use crate::geojson::{cell, columns_of, polygons_of};
use crate::river_prepare::{KEY_REFUSED, NO_KEY, NO_TRANSFORM};
use crate::soil_vworld_palette::{classify_feature, SoilTopic, COLOUR_COLUMN, LABEL_COLUMN, LEGEND_COLUMN, RANK_COLUMN, STORED_EPSG};
use crate::tiled_fetch::{fetch, Options, Range};
use crate::transfer::{new_storage, Download, Prepared, Stopped, Why, CANCELLED, NOT_SAVED, NOT_VERIFIED};

#[path = "soil_vworld_fetch.rs"]
mod fetch_api;
#[cfg(test)]
#[path = "soil_vworld_tests.rs"]
mod tests;

pub use fetch_api::page_url;
use fetch_api::{collection_epsg, fetch_piece, NOT_CARRIED, NOT_SENT};

const MAX_SPAN: f64 = 80_000.0;
const LABEL_MIN_AREA: f64 = 40_000.0;
const TOO_WIDE_SOIL: &str = "범위가 너무 넓습니다. 조사구역(한 변 80km 이하)으로 좁힌 뒤 다시 내려받으세요.";
const UNREADABLE: &str = "토양 지도에 읽을 수 없는 도형이 있습니다. 기존 지도는 유지됩니다.";
const BAD_KEY_CHARS: &str = "VWorld 인증키 형식이 올바르지 않습니다. 배경지도 설정에서 키를 확인하세요.";

fn failed(why: Why, msg: &str) -> Stopped {
    Stopped::Failed(why, msg.to_owned())
}

fn is_reserved_col(name: &str) -> bool {
    name.eq_ignore_ascii_case("fid")
        || name.eq_ignore_ascii_case("geom")
        || name.eq_ignore_ascii_case(COLOUR_COLUMN)
        || name.eq_ignore_ascii_case(LABEL_COLUMN)
        || name.eq_ignore_ascii_case(LEGEND_COLUMN)
        || name.eq_ignore_ascii_case(RANK_COLUMN)
}

fn build(
    topic: SoilTopic,
    scope: &Scope,
    range: &Range,
    key: &str,
    gpkg: &Path,
    download: Download<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, Stopped> {
    let stop = || Stopped::Cancelled(CANCELLED.to_owned());
    let key_refused = StdCell::new(false);
    let shared_epsg = StdCell::new(None);
    let fetched = fetch(
        range,
        &mut |piece| fetch_piece(topic, &piece, key, download, cancelled, &key_refused, &shared_epsg),
        cancelled,
        Options::default(),
    );
    if fetched.cancelled || cancelled() {
        return Err(stop());
    }
    if !fetched.ok {
        let why = if key_refused.get() { Why::KeyRefused } else { Why::Service };
        let msg = if key_refused.get() {
            KEY_REFUSED.to_owned()
        } else if fetched.error.is_empty() {
            NOT_SENT.to_owned()
        } else {
            fetched.error
        };
        return Err(Stopped::Failed(why, msg));
    }
    let collection = feature_collection(&fetched.body).map_err(|e| failed(Why::Service, &e))?;
    let features = collection.get("features").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    if features.is_empty() {
        return Err(failed(Why::NoData, topic.no_data_message()));
    }
    let source = shared_epsg.get().or_else(|| collection_epsg(&collection)).ok_or_else(|| failed(Why::Data, NOT_CARRIED))?;
    let carry = Transformer::new(source, STORED_EPSG).map_err(|_| failed(Why::Data, NOT_CARRIED))?;
    let scope_test = scope.test().map_err(|_| failed(Why::Data, UNREADABLE))?;
    let mut seen_cols = HashSet::new();
    let columns: Vec<(String, ColumnKind)> = columns_of(features)
        .into_iter()
        .filter(|(n, _)| !is_reserved_col(n) && seen_cols.insert(n.to_ascii_lowercase()))
        .collect();

    let mut rows = Vec::new();
    for feature in features {
        if cancelled() {
            return Err(stop());
        }
        let geom = feature.get("geometry");
        if geom.is_none_or(Value::is_null) {
            continue;
        }
        let Some(shapes) = geom.and_then(polygons_of).filter(|p| !p.is_empty()) else {
            continue;
        };
        let mut polygons = Vec::new();
        for rings in shapes {
            let mut carried = Vec::with_capacity(rings.len());
            for ring in rings {
                let ring = if source == STORED_EPSG { ring } else { carry.transform_all(&ring).map_err(|_| failed(Why::Data, NOT_CARRIED))? };
                if ring.iter().flatten().any(|v| !v.is_finite()) {
                    return Err(failed(Why::Data, NOT_CARRIED));
                }
                carried.push(ring);
            }
            polygons.extend(scope_test.cut_polygon(&carried).map_err(|_| failed(Why::Data, UNREADABLE))?);
        }
        if polygons.is_empty() {
            continue;
        }
        let props = feature.get("properties").and_then(Value::as_object);
        let style = classify_feature(topic, props);
        let total_area: f64 = polygons.iter().filter_map(|p| polygon_area(p).ok()).sum();
        let map_label = if total_area >= LABEL_MIN_AREA { style.ka_label } else { String::new() };
        let mut cells: Vec<Cell> = columns.iter().map(|(n, k)| cell(props.and_then(|p| p.get(n)), *k)).collect();
        cells.extend([
            Cell::Text(style.ka_color),
            Cell::Text(map_label),
            Cell::Text(style.ka_legend),
            Cell::Integer(style.ka_rank),
        ]);
        rows.push(Row { shapes: Shapes::Polygons(polygons), cells });
    }
    if rows.is_empty() {
        return Err(failed(Why::NoData, topic.no_data_message()));
    }
    let mut layout: Vec<(&str, ColumnKind)> = columns.iter().map(|(n, k)| (n.as_str(), *k)).collect();
    layout.extend([
        (COLOUR_COLUMN, ColumnKind::Text),
        (LABEL_COLUMN, ColumnKind::Text),
        (LEGEND_COLUMN, ColumnKind::Text),
        (RANK_COLUMN, ColumnKind::Integer),
    ]);
    let expected = rows.len() as u64;
    let table_layout = TableLayout { table: topic.table(), epsg: STORED_EPSG, kind: ShapeKind::Polygons, columns: &layout };
    let stored = write_new_table(gpkg, &table_layout, &mut rows.into_iter()).map_err(|_| failed(Why::Storage, NOT_SAVED))?;
    if stored != expected {
        return Err(failed(Why::Storage, NOT_VERIFIED));
    }
    if cancelled() {
        return Err(stop());
    }
    Ok(stored)
}

/// Fetches one VWorld soil topic for `scope` (EPSG:5186) using the user's VWorld `key`.
pub fn prepare(
    topic: SoilTopic,
    scope: &Scope,
    requested: &Path,
    key: &str,
    download: Download<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Prepared, Stopped> {
    if cancelled() {
        return Err(Stopped::Cancelled(CANCELLED.to_owned()));
    }
    let key = key.trim();
    if key.is_empty() {
        return Err(failed(Why::NoKey, NO_KEY));
    }
    if !key.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '&' | '?' | '#' | '/' | '=' | '%' | '"' | '\'' | '\\')) {
        return Err(failed(Why::KeyRefused, BAD_KEY_CHARS));
    }
    let bbox = scope.bbox().map_err(|_| failed(Why::Data, NO_TRANSFORM))?;
    if bbox.iter().any(|v| !v.is_finite()) || bbox[2] <= bbox[0] || bbox[3] <= bbox[1] || bbox[2] - bbox[0] > MAX_SPAN || bbox[3] - bbox[1] > MAX_SPAN {
        return Err(failed(Why::TooWide, TOO_WIDE_SOIL));
    }
    let range = Transformer::new(STORED_EPSG, 4326).and_then(|to| to.transform_box(bbox)).map_err(|_| failed(Why::Data, NO_TRANSFORM))?;
    let (folder, gpkg) = new_storage(requested)?;
    match build(topic, scope, &range, key, &gpkg, download, cancelled) {
        Ok(rows) => Ok(Prepared { folder, gpkg, rows, warnings: Vec::new() }),
        Err(stopped) => {
            let _ = std::fs::remove_dir_all(&folder);
            Err(stopped)
        }
    }
}

pub fn prepare_dra(s: &Scope, r: &Path, k: &str, d: Download<'_>, c: &dyn Fn() -> bool) -> Result<Prepared, Stopped> { prepare(SoilTopic::Dra, s, r, k, d, c) }
pub fn prepare_dep(s: &Scope, r: &Path, k: &str, d: Download<'_>, c: &dyn Fn() -> bool) -> Result<Prepared, Stopped> { prepare(SoilTopic::Dep, s, r, k, d, c) }
pub fn prepare_tex(s: &Scope, r: &Path, k: &str, d: Download<'_>, c: &dyn Fn() -> bool) -> Result<Prepared, Stopped> { prepare(SoilTopic::Tex, s, r, k, d, c) }
pub fn prepare_stn(s: &Scope, r: &Path, k: &str, d: Download<'_>, c: &dyn Fn() -> bool) -> Result<Prepared, Stopped> { prepare(SoilTopic::Stn, s, r, k, d, c) }
pub fn prepare_forest(s: &Scope, r: &Path, k: &str, d: Download<'_>, c: &dyn Fn() -> bool) -> Result<Prepared, Stopped> { prepare(SoilTopic::Forest, s, r, k, d, c) }
