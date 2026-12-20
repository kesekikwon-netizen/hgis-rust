//! Bounded ZIP extraction and GeoPackage `layer_styles` SQLite reader (`ORDER.yaml` S3-8).
//!
//! C++ refs: `target/cpp-ref/src/core/SurveyStorage.cpp:345-370`,
//! `target/cpp-ref/src/core/LayerOps.cpp:1763-1793`.

use std::io::{Cursor, Read, Seek};
use std::path::Path;

use rusqlite::types::ValueRef;

use crate::sqlite_read::open_survey_read_only;

use super::{GpkgLayerStyle, MAX_STYLE_QML_BYTES, MAX_UNCOMPRESSED_QGS_BYTES, MAX_ZIP_ENTRIES};

/// Extracts the `.qgs` entry from a `.qgz` ZIP reader with strict entry-count and size caps.
///
/// Picks `<preferred_stem>.qgs` if present, else the unique `.qgs` entry. Rejects multi-`.qgs`
/// ambiguity, missing `.qgs`, archives exceeding [`MAX_ZIP_ENTRIES`], and entries exceeding
/// [`MAX_UNCOMPRESSED_QGS_BYTES`] without unbounded allocation.
///
/// # Errors
/// Returns an ASCII English reason on corrupt, missing, ambiguous, or oversized input.
pub fn extract_qgs_from_zip<R: Read + Seek>(
    reader: R,
    preferred_stem: Option<&str>,
) -> Result<Vec<u8>, String> {
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| format!("corrupt workspace zip: {e}"))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(format!(
            "workspace zip has too many entries ({} > {MAX_ZIP_ENTRIES})",
            archive.len()
        ));
    }
    let chosen_idx = select_qgs_entry(&archive, preferred_stem)?;
    let entry = archive
        .by_index(chosen_idx)
        .map_err(|e| format!("corrupt workspace zip entry: {e}"))?;
    if entry.is_dir() {
        return Err("workspace zip .qgs entry is a directory".to_owned());
    }
    if entry.size() > MAX_UNCOMPRESSED_QGS_BYTES {
        return Err(format!(
            "workspace .qgs entry exceeds maximum allowed size ({MAX_UNCOMPRESSED_QGS_BYTES} bytes)"
        ));
    }
    let init_cap = usize::try_from(entry.size().min(256 * 1024)).unwrap_or(0);
    let mut buf = Vec::with_capacity(init_cap);
    entry
        .take(MAX_UNCOMPRESSED_QGS_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("corrupt .qgs entry in workspace zip ({:?})", e.kind()))?;
    if (buf.len() as u64) > MAX_UNCOMPRESSED_QGS_BYTES {
        return Err(format!(
            "workspace .qgs entry exceeds maximum allowed size ({MAX_UNCOMPRESSED_QGS_BYTES} bytes)"
        ));
    }
    Ok(buf)
}

/// Extracts the `.qgs` entry from in-memory `.qgz` ZIP bytes with strict entry-count and size caps.
///
/// # Errors
/// Returns an ASCII English reason on corrupt, missing, ambiguous, or oversized input.
pub fn extract_qgs_from_zip_bytes(
    bytes: &[u8],
    preferred_stem: Option<&str>,
) -> Result<Vec<u8>, String> {
    extract_qgs_from_zip(Cursor::new(bytes), preferred_stem)
}

/// Reads all rows from a GeoPackage's `layer_styles` table (if present) via `open_survey_read_only`
/// without creating `-wal`/`-shm` sidecars (`LayerOps.cpp:1763-1793`).
///
/// # Errors
/// Returns an ASCII English reason if `survey` cannot be opened, `layer_styles` cannot be queried,
/// or a `styleQML` cell exceeds [`MAX_STYLE_QML_BYTES`].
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
    let limit = MAX_STYLE_QML_BYTES as i64;
    let mut stmt = conn
        .prepare(
            "SELECT f_table_name, styleName, useAsDefault, octet_length(styleQML), \
             CASE WHEN octet_length(styleQML) > ?1 THEN NULL ELSE styleQML END \
             FROM layer_styles ORDER BY rowid",
        )
        .map_err(|e| format!("cannot read layer_styles table: {}", sqlite_reason(&e)))?;
    let mut rows = stmt
        .query([limit])
        .map_err(|e| format!("cannot query layer_styles table: {}", sqlite_reason(&e)))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("cannot read layer_styles row: {}", sqlite_reason(&e)))?
    {
        let qml_len: Option<i64> = row
            .get(3)
            .map_err(|e| format!("cannot read styleQML size: {}", sqlite_reason(&e)))?;
        if qml_len.is_some_and(|n| n > limit) {
            return Err(format!(
                "layer_styles styleQML exceeds maximum allowed size ({MAX_STYLE_QML_BYTES} bytes)"
            ));
        }
        let table_name = value_to_string(
            row.get_ref(0).map_err(|e| format!("cannot read f_table_name: {}", sqlite_reason(&e)))?,
        )?;
        let style_name = value_to_string(
            row.get_ref(1).map_err(|e| format!("cannot read styleName: {}", sqlite_reason(&e)))?,
        )?;
        let use_as_default = value_to_bool(
            row.get_ref(2).map_err(|e| format!("cannot read useAsDefault: {}", sqlite_reason(&e)))?,
        );
        let style_qml = value_to_string(
            row.get_ref(4).map_err(|e| format!("cannot read styleQML: {}", sqlite_reason(&e)))?,
        )?;
        if style_qml.len() > MAX_STYLE_QML_BYTES {
            return Err(format!(
                "layer_styles styleQML exceeds maximum allowed size ({MAX_STYLE_QML_BYTES} bytes)"
            ));
        }
        out.push(GpkgLayerStyle { table_name, style_name, use_as_default, style_qml });
    }
    Ok(out)
}

fn select_qgs_entry<R: Read + Seek>(
    archive: &zip::ZipArchive<R>,
    preferred_stem: Option<&str>,
) -> Result<usize, String> {
    let mut qgs_entries = Vec::new();
    for i in 0..archive.len() {
        let Some(name) = archive.name_for_index(i) else { continue };
        if name.ends_with('/') || name.ends_with('\\') {
            continue;
        }
        let b = name.as_bytes();
        if b.len() > 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".qgs") {
            qgs_entries.push((i, name));
        }
    }
    if qgs_entries.is_empty() {
        return Err("workspace zip has no .qgs entry".to_owned());
    }
    if let Some(stem) = preferred_stem.filter(|s| !s.is_empty()) {
        let expected = format!("{stem}.qgs");
        let matched: Vec<usize> = qgs_entries
            .iter()
            .filter(|(_, n)| n.strip_prefix("./").unwrap_or(n).eq_ignore_ascii_case(&expected))
            .map(|(idx, _)| *idx)
            .collect();
        if matched.len() == 1 {
            return Ok(matched[0]);
        }
        if matched.len() > 1 {
            return Err("workspace zip has multiple matching .qgs entries".to_owned());
        }
    }
    if qgs_entries.len() == 1 {
        Ok(qgs_entries[0].0)
    } else {
        Err("workspace zip has multiple .qgs entries".to_owned())
    }
}

pub(super) fn decode_hex(hex: &[u8]) -> Result<Vec<u8>, String> {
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

pub(super) fn sqlite_reason(err: &rusqlite::Error) -> String {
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

fn value_to_bool(val: ValueRef<'_>) -> bool {
    match val {
        ValueRef::Null => false,
        ValueRef::Integer(n) => n != 0,
        ValueRef::Real(f) => f != 0.0,
        ValueRef::Text(b) | ValueRef::Blob(b) => std::str::from_utf8(b).is_ok_and(|s| {
            let t = s.trim();
            t == "1" || t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("t")
        }),
    }
}
