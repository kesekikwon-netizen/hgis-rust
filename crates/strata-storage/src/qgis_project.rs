//! Bounded read-only QGIS workspace (`.qgz`/`.qgs`/`qgis_projects`) and `layer_styles` reader
//! (`ORDER.yaml` S3-8).
//!
//! Reads workspaces in C++ Strata precedence order
//! (`target/cpp-ref/src/app/MainWindowSession.cpp:284-325`):
//! 1. Embedded `qgis_projects` (`name = 'survey'`, `target/cpp-ref/src/core/SurveyStorage.cpp:345-370`)
//! 2. Companion `<stem>.qgz`
//! 3. Companion `<stem>.qgs`

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

use rusqlite::types::ValueRef;
use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::sqlite_read::open_survey_read_only;

#[path = "qgis_project_io.rs"]
mod io_helpers;
#[path = "qgis_project_xml.rs"]
mod xml;

pub use io_helpers::{extract_qgs_from_zip, extract_qgs_from_zip_bytes, read_gpkg_layer_styles};
pub use xml::{parse_workspace_snapshot, WorkspaceLayerEntry, WorkspaceSnapshot};

use io_helpers::{decode_hex, sqlite_reason};

/// Maximum uncompressed `.qgs` payload accepted from a `.qgz` archive or companion `.qgs` (64 MiB).
pub const MAX_UNCOMPRESSED_QGS_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum number of ZIP entries allowed in a `.qgz` archive.
pub const MAX_ZIP_ENTRIES: usize = 512;

/// Maximum `styleQML` byte length accepted per `layer_styles` row (4 MiB).
pub const MAX_STYLE_QML_BYTES: usize = 4 * 1024 * 1024;

const MAX_EMBEDDED_CONTENT_BYTES: i64 = (MAX_UNCOMPRESSED_QGS_BYTES as i64) * 2 + 16 * 1024 * 1024;

/// Origin from which a survey workspace XML was loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceOrigin {
    Embedded,
    CompanionQgz,
    CompanionQgs,
}

/// Loaded canonical QGIS workspace XML and lowercase hex SHA-256 fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceXml {
    pub source: WorkspaceOrigin,
    pub xml_bytes: Vec<u8>,
    pub base_sha256: String,
    pub fallback_warning: Option<String>,
}

/// Single row read from a GeoPackage `layer_styles` table
/// (`target/cpp-ref/src/core/LayerOps.cpp:1763-1793`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpkgLayerStyle {
    pub table_name: String,
    pub style_name: String,
    pub use_as_default: bool,
    pub style_qml: String,
}

enum LoadState {
    Absent,
    Loaded(WorkspaceXml),
    Err(String),
}

/// Reads the survey workspace XML strictly (fails closed if any higher-precedence workspace is
/// corrupt or oversized), preserving R2 submit verification semantics.
///
/// # Errors
/// Returns an ASCII English reason when `survey` cannot be read or an existing workspace fails.
pub fn read_workspace_xml_strict(survey: &Path) -> Result<Option<WorkspaceXml>, String> {
    let conn = open_survey_read_only(survey).map_err(|e| e.english_reason())?;
    match load_embedded_workspace(&conn)? {
        LoadState::Loaded(ws) => return Ok(Some(ws)),
        LoadState::Err(err) => return Err(err),
        LoadState::Absent => {}
    }
    let stem = survey.file_stem().and_then(|s| s.to_str());
    match load_companion_qgz(&survey.with_extension("qgz"), stem) {
        LoadState::Loaded(ws) => return Ok(Some(ws)),
        LoadState::Err(err) => return Err(err),
        LoadState::Absent => {}
    }
    match load_companion_qgs(&survey.with_extension("qgs")) {
        LoadState::Loaded(ws) => Ok(Some(ws)),
        LoadState::Err(err) => Err(err),
        LoadState::Absent => Ok(None),
    }
}

/// Reads the survey workspace XML for interactive open (`MainWindowSession.cpp:284-325`): if the
/// embedded `qgis_projects` row (or companion `.qgz`) is corrupt/unreadable, records a warning
/// reason in `fallback_warning` and falls back to companion `.qgz` -> `.qgs`.
///
/// # Errors
/// Returns an ASCII English reason if `survey` itself cannot be opened or all existing workspaces
/// fail to load.
pub fn read_workspace_xml_with_fallback(survey: &Path) -> Result<Option<WorkspaceXml>, String> {
    let conn = open_survey_read_only(survey).map_err(|e| e.english_reason())?;
    let mut warnings = Vec::new();
    match load_embedded_workspace(&conn)? {
        LoadState::Loaded(ws) => return Ok(Some(ws)),
        LoadState::Err(err) => warnings.push(format!("embedded workspace failed: {err}")),
        LoadState::Absent => {}
    }
    let stem = survey.file_stem().and_then(|s| s.to_str());
    match load_companion_qgz(&survey.with_extension("qgz"), stem) {
        LoadState::Loaded(mut ws) => {
            ws.fallback_warning = (!warnings.is_empty()).then(|| warnings.join("; "));
            return Ok(Some(ws));
        }
        LoadState::Err(err) => warnings.push(format!("companion .qgz failed: {err}")),
        LoadState::Absent => {}
    }
    match load_companion_qgs(&survey.with_extension("qgs")) {
        LoadState::Loaded(mut ws) => {
            ws.fallback_warning = (!warnings.is_empty()).then(|| warnings.join("; "));
            return Ok(Some(ws));
        }
        LoadState::Err(err) => warnings.push(format!("companion .qgs failed: {err}")),
        LoadState::Absent => {}
    }
    if warnings.is_empty() {
        Ok(None)
    } else {
        Err(warnings.join("; "))
    }
}

fn load_embedded_workspace(conn: &Connection) -> Result<LoadState, String> {
    let has_table: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'qgis_projects'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| format!("cannot query survey file: {}", sqlite_reason(&e)))?;
    if has_table == 0 {
        return Ok(LoadState::Absent);
    }
    let mut stmt = match conn.prepare(
        "SELECT octet_length(content), \
         CASE WHEN octet_length(content) > ?1 THEN NULL ELSE content END \
         FROM qgis_projects WHERE name = 'survey'",
    ) {
        Ok(s) => s,
        Err(e) => return Ok(LoadState::Err(format!("cannot read qgis_projects table: {}", sqlite_reason(&e)))),
    };
    let mut rows = match stmt.query([MAX_EMBEDDED_CONTENT_BYTES]) {
        Ok(r) => r,
        Err(e) => return Ok(LoadState::Err(format!("cannot query qgis_projects table: {}", sqlite_reason(&e)))),
    };
    let row = match rows.next() {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(LoadState::Absent),
        Err(e) => return Ok(LoadState::Err(format!("cannot read embedded workspace row: {}", sqlite_reason(&e)))),
    };
    if row.get::<_, Option<i64>>(0).ok().flatten().is_some_and(|n| n > MAX_EMBEDDED_CONTENT_BYTES) {
        return Ok(LoadState::Err("embedded workspace content exceeds maximum allowed size".to_owned()));
    }
    let content = match row.get_ref(1) {
        Ok(v) => v,
        Err(e) => return Ok(LoadState::Err(format!("cannot read embedded workspace content: {}", sqlite_reason(&e)))),
    };
    let raw_xml = match content {
        ValueRef::Text(hex) => decode_hex(hex).and_then(|z| extract_qgs_from_zip_bytes(&z, Some("survey"))),
        ValueRef::Blob(bytes) => match decode_hex(bytes) {
            Ok(z) => extract_qgs_from_zip_bytes(&z, Some("survey")),
            Err(_) => extract_qgs_from_zip_bytes(bytes, Some("survey")),
        },
        ValueRef::Null | ValueRef::Integer(_) | ValueRef::Real(_) => {
            Err("embedded workspace content is empty or invalid".to_owned())
        }
    };
    Ok(match raw_xml.and_then(|b| finalize_workspace(b, WorkspaceOrigin::Embedded)) {
        Ok(ws) => LoadState::Loaded(ws),
        Err(e) => LoadState::Err(e),
    })
}

fn load_companion_qgz(qgz: &Path, stem: Option<&str>) -> LoadState {
    let file = match File::open(qgz) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return LoadState::Absent,
        Err(e) => return LoadState::Err(format!("cannot read companion .qgz ({:?})", e.kind())),
    };
    match file.metadata() {
        Ok(m) if m.is_file() => {}
        Ok(_) => return LoadState::Err("cannot read companion .qgz (not a regular file)".to_owned()),
        Err(e) => return LoadState::Err(format!("cannot read companion .qgz ({:?})", e.kind())),
    }
    match extract_qgs_from_zip(BufReader::new(file), stem)
        .and_then(|b| finalize_workspace(b, WorkspaceOrigin::CompanionQgz))
    {
        Ok(ws) => LoadState::Loaded(ws),
        Err(e) => LoadState::Err(e),
    }
}

fn load_companion_qgs(qgs: &Path) -> LoadState {
    let file = match File::open(qgs) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return LoadState::Absent,
        Err(e) => return LoadState::Err(format!("cannot read companion .qgs ({:?})", e.kind())),
    };
    match file.metadata() {
        Ok(m) if !m.is_file() => {
            return LoadState::Err("cannot read companion .qgs (not a regular file)".to_owned());
        }
        Ok(m) if m.len() > MAX_UNCOMPRESSED_QGS_BYTES => {
            return LoadState::Err(format!(
                "companion .qgs exceeds maximum allowed size ({MAX_UNCOMPRESSED_QGS_BYTES} bytes)"
            ));
        }
        Ok(_) => {}
        Err(e) => return LoadState::Err(format!("cannot read companion .qgs ({:?})", e.kind())),
    }
    let mut buf = Vec::new();
    if let Err(e) = file.take(MAX_UNCOMPRESSED_QGS_BYTES + 1).read_to_end(&mut buf) {
        return LoadState::Err(format!("cannot read companion .qgs ({:?})", e.kind()));
    }
    if (buf.len() as u64) > MAX_UNCOMPRESSED_QGS_BYTES {
        return LoadState::Err(format!(
            "companion .qgs exceeds maximum allowed size ({MAX_UNCOMPRESSED_QGS_BYTES} bytes)"
        ));
    }
    match finalize_workspace(buf, WorkspaceOrigin::CompanionQgs) {
        Ok(ws) => LoadState::Loaded(ws),
        Err(e) => LoadState::Err(e),
    }
}

fn finalize_workspace(raw: Vec<u8>, source: WorkspaceOrigin) -> Result<WorkspaceXml, String> {
    let xml_bytes = match raw.strip_prefix(b"\xEF\xBB\xBF") {
        Some(stripped) => stripped.to_vec(),
        None => raw,
    };
    parse_workspace_snapshot(&xml_bytes)?;
    let digest = Sha256::digest(&xml_bytes);
    let mut base_sha256 = String::with_capacity(64);
    for b in digest {
        let _ = write!(base_sha256, "{b:02x}");
    }
    Ok(WorkspaceXml { source, xml_bytes, base_sha256, fallback_warning: None })
}

#[cfg(test)]
#[path = "qgis_project_tests.rs"]
mod tests;
