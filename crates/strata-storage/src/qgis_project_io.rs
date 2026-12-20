//! GeoPackage `qgis_projects` / `layer_styles` SQLite readers and hex helpers (`ORDER.yaml` S3-8-FIX1).
//!
//! C++ refs: `target/cpp-ref/src/core/SurveyStorage.cpp:345-370`,
//! `target/cpp-ref/src/core/LayerOps.cpp:1763-1793`.

use std::path::Path;

use rusqlite::types::ValueRef;
use rusqlite::Connection;

use crate::sqlite_read::open_survey_read_only;

use super::{
    extract_qgs_from_zip_bytes, GpkgLayerStyle, MAX_EMBEDDED_CONTENT_BYTES, MAX_STYLE_QML_BYTES,
    MAX_STYLE_ROWS, MAX_TOTAL_STYLE_BYTES,
};

const MAX_STYLE_META_BYTES: i64 = 4 * 1024;

pub(super) enum EmbeddedQuery {
    Absent,
    Bytes(Vec<u8>),
    Err(String),
}

/// Queries `qgis_projects` (`name = 'survey'`) and releases SQLite cursors before returning.
pub(super) fn load_embedded_bytes(conn: &Connection) -> Result<EmbeddedQuery, String> {
    let has_table: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'qgis_projects'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("cannot query survey file: {}", sqlite_reason(&e)))?;
    if has_table == 0 {
        return Ok(EmbeddedQuery::Absent);
    }
    let mut stmt = match conn.prepare(
        "SELECT octet_length(content), \
         CASE WHEN octet_length(content) > ?1 THEN NULL ELSE content END \
         FROM qgis_projects WHERE name = 'survey'",
    ) {
        Ok(s) => s,
        Err(e) => return Ok(EmbeddedQuery::Err(format!("cannot read qgis_projects table: {}", sqlite_reason(&e)))),
    };
    let mut rows = match stmt.query([MAX_EMBEDDED_CONTENT_BYTES]) {
        Ok(r) => r,
        Err(e) => return Ok(EmbeddedQuery::Err(format!("cannot query qgis_projects table: {}", sqlite_reason(&e)))),
    };
    let row = match rows.next() {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(EmbeddedQuery::Absent),
        Err(e) => return Ok(EmbeddedQuery::Err(format!("cannot read embedded workspace row: {}", sqlite_reason(&e)))),
    };
    let content_len: Option<i64> = match row.get(0) {
        Ok(v) => v,
        Err(e) => return Ok(EmbeddedQuery::Err(format!("cannot read embedded workspace size: {}", sqlite_reason(&e)))),
    };
    if content_len.is_some_and(|n| n > MAX_EMBEDDED_CONTENT_BYTES) {
        return Ok(EmbeddedQuery::Err("embedded workspace content exceeds maximum allowed size".to_owned()));
    }
    let content = match row.get_ref(1) {
        Ok(v) => v,
        Err(e) => return Ok(EmbeddedQuery::Err(format!("cannot read embedded workspace content: {}", sqlite_reason(&e)))),
    };
    let extracted = match content {
        ValueRef::Text(hex) => decode_hex(hex).and_then(|z| extract_qgs_from_zip_bytes(&z, Some("survey"))),
        ValueRef::Blob(bytes) if bytes.starts_with(b"PK") => extract_qgs_from_zip_bytes(bytes, Some("survey")),
        ValueRef::Blob(bytes) => match decode_hex(bytes) {
            Ok(z) => extract_qgs_from_zip_bytes(&z, Some("survey")),
            Err(_) => extract_qgs_from_zip_bytes(bytes, Some("survey")),
        },
        ValueRef::Null | ValueRef::Integer(_) | ValueRef::Real(_) => {
            Err("embedded workspace content is empty or invalid".to_owned())
        }
    };
    match rows.next() {
        Ok(Some(_)) => return Ok(EmbeddedQuery::Err("duplicate embedded 'survey' rows in qgis_projects".to_owned())),
        Err(e) => return Ok(EmbeddedQuery::Err(format!("cannot read embedded workspace row: {}", sqlite_reason(&e)))),
        Ok(None) => {}
    }
    Ok(match extracted {
        Ok(b) => EmbeddedQuery::Bytes(b),
        Err(e) => EmbeddedQuery::Err(e),
    })
}

/// Reads all rows from a GeoPackage's `layer_styles` table (if present) via `open_survey_read_only`
/// without creating `-wal`/`-shm` sidecars (`LayerOps.cpp:1763-1793`).
///
/// # Errors
/// Returns an ASCII English reason if `survey` cannot be opened, `layer_styles` cannot be queried,
/// or any row/column/total size cap is exceeded.
pub fn read_gpkg_layer_styles(survey: &Path) -> Result<Vec<GpkgLayerStyle>, String> {
    let conn = open_survey_read_only(survey).map_err(|e| e.english_reason())?;
    let has_table: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'layer_styles'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("cannot query survey file: {}", sqlite_reason(&e)))?;
    if has_table == 0 {
        return Ok(Vec::new());
    }
    let qml_limit = MAX_STYLE_QML_BYTES as i64;
    let row_limit = (MAX_STYLE_ROWS as i64) + 1;
    let mut stmt = conn
        .prepare(
            "SELECT \
             octet_length(f_table_name), CASE WHEN octet_length(f_table_name) > ?1 THEN NULL ELSE f_table_name END, \
             octet_length(styleName),    CASE WHEN octet_length(styleName)    > ?1 THEN NULL ELSE styleName    END, \
             octet_length(useAsDefault), CASE WHEN octet_length(useAsDefault) > ?1 THEN NULL ELSE useAsDefault END, \
             octet_length(styleQML),     CASE WHEN octet_length(styleQML)     > ?2 THEN NULL ELSE styleQML     END \
             FROM layer_styles ORDER BY rowid LIMIT ?3",
        )
        .map_err(|e| format!("cannot read layer_styles table: {}", sqlite_reason(&e)))?;
    let mut rows = stmt
        .query([MAX_STYLE_META_BYTES, qml_limit, row_limit])
        .map_err(|e| format!("cannot query layer_styles table: {}", sqlite_reason(&e)))?;
    let mut out = Vec::new();
    let mut total_bytes = 0usize;
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("cannot read layer_styles row: {}", sqlite_reason(&e)))?
    {
        if out.len() >= MAX_STYLE_ROWS {
            return Err(format!("layer_styles exceeds maximum allowed row count ({MAX_STYLE_ROWS})"));
        }
        check_len(row, 0, MAX_STYLE_META_BYTES, "f_table_name")?;
        check_len(row, 2, MAX_STYLE_META_BYTES, "styleName")?;
        check_len(row, 4, MAX_STYLE_META_BYTES, "useAsDefault")?;
        check_len(row, 6, qml_limit, "styleQML")?;

        let table_name = value_to_string(
            row.get_ref(1).map_err(|e| format!("cannot read f_table_name: {}", sqlite_reason(&e)))?,
        )?;
        let style_name = value_to_string(
            row.get_ref(3).map_err(|e| format!("cannot read styleName: {}", sqlite_reason(&e)))?,
        )?;
        let use_as_default = value_to_bool(
            row.get_ref(5).map_err(|e| format!("cannot read useAsDefault: {}", sqlite_reason(&e)))?,
        );
        let style_qml = value_to_string(
            row.get_ref(7).map_err(|e| format!("cannot read styleQML: {}", sqlite_reason(&e)))?,
        )?;
        total_bytes = total_bytes
            .saturating_add(table_name.len())
            .saturating_add(style_name.len())
            .saturating_add(style_qml.len());
        if total_bytes > MAX_TOTAL_STYLE_BYTES {
            return Err(format!(
                "layer_styles total size exceeds maximum allowed size ({MAX_TOTAL_STYLE_BYTES} bytes)"
            ));
        }
        out.push(GpkgLayerStyle { table_name, style_name, use_as_default, style_qml });
    }
    Ok(out)
}

fn check_len(row: &rusqlite::Row<'_>, col: usize, limit: i64, name: &str) -> Result<(), String> {
    let len: Option<i64> = row
        .get(col)
        .map_err(|e| format!("cannot read {name} size: {}", sqlite_reason(&e)))?;
    if len.is_some_and(|n| n > limit) {
        return Err(format!("layer_styles {name} exceeds maximum allowed size ({limit} bytes)"));
    }
    Ok(())
}

fn decode_hex(hex: &[u8]) -> Result<Vec<u8>, String> {
    if hex.len() as u64 > MAX_EMBEDDED_CONTENT_BYTES as u64 {
        return Err("embedded workspace content exceeds maximum allowed size".to_owned());
    }
    if hex.is_empty() || !hex.len().is_multiple_of(2) {
        return Err("corrupt hex in embedded workspace".to_owned());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for pair in hex.chunks_exact(2) {
        let hi = hex_nibble(pair[0]).ok_or_else(|| "corrupt hex in embedded workspace".to_owned())?;
        let lo = hex_nibble(pair[1]).ok_or_else(|| "corrupt hex in embedded workspace".to_owned())?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn sqlite_reason(err: &rusqlite::Error) -> String {
    match err {
        rusqlite::Error::SqliteFailure(ffi_err, _) => ffi_err.to_string(),
        rusqlite::Error::InvalidPath(_) => "invalid path".to_owned(),
        _ => "sqlite error".to_owned(),
    }
}

fn value_to_string(val: ValueRef<'_>) -> Result<String, String> {
    match val {
        ValueRef::Null => Ok(String::new()),
        ValueRef::Text(b) | ValueRef::Blob(b) => std::str::from_utf8(b)
            .map(str::to_owned)
            .map_err(|_| "layer_styles column is not valid UTF-8".to_owned()),
        ValueRef::Integer(n) => Ok(n.to_string()),
        ValueRef::Real(f) => Ok(f.to_string()),
    }
}

pub(super) fn value_to_bool(val: ValueRef<'_>) -> bool {
    match val {
        ValueRef::Null => false,
        ValueRef::Integer(n) => n != 0,
        ValueRef::Real(f) => f.is_finite() && f != 0.0,
        ValueRef::Text(b) | ValueRef::Blob(b) => std::str::from_utf8(b).is_ok_and(|s| {
            let t = s.trim();
            t == "1" || t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("t")
        }),
    }
}
