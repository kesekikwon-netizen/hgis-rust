//! Bounded read-only QGIS workspace (`.qgz`/`.qgs`/`qgis_projects`) and `layer_styles` reader
//! (`ORDER.yaml` S3-8 / S3-8-FIX1).
//!
//! Reads workspaces in C++ Strata precedence order
//! (`target/cpp-ref/src/app/MainWindowSession.cpp:284-325`):
//! 1. Embedded `qgis_projects` (`name = 'survey'`, `target/cpp-ref/src/core/SurveyStorage.cpp:345-370`)
//! 2. Companion `<stem>.qgz` if it exists, else companion `<stem>.qgs`

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::sqlite_read::open_survey_read_only;

#[path = "qgis_project_io.rs"]
mod io_helpers;
#[path = "qgis_project_xml.rs"]
mod xml;
#[path = "qgis_project_zip.rs"]
mod zip_helpers;

pub use io_helpers::read_gpkg_layer_styles;
pub use xml::parse_workspace_snapshot;
pub use zip_helpers::{extract_qgs_from_zip, extract_qgs_from_zip_bytes};

use io_helpers::{load_embedded_bytes, EmbeddedQuery};

/// Maximum uncompressed `.qgs` payload accepted from a `.qgz` archive or companion `.qgs` (64 MiB).
pub const MAX_UNCOMPRESSED_QGS_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum `.qgz` archive file size accepted before opening (72 MiB).
pub const MAX_QGZ_ARCHIVE_BYTES: u64 = 72 * 1024 * 1024;

/// Maximum number of ZIP entries allowed in a `.qgz` archive.
pub const MAX_ZIP_ENTRIES: usize = 512;

/// Maximum `styleQML` byte length accepted per `layer_styles` row (4 MiB).
pub const MAX_STYLE_QML_BYTES: usize = 4 * 1024 * 1024;

/// Maximum rows read from GeoPackage `layer_styles`.
pub const MAX_STYLE_ROWS: usize = 512;

/// Maximum cumulative byte size across all `layer_styles` rows (32 MiB).
pub const MAX_TOTAL_STYLE_BYTES: usize = 32 * 1024 * 1024;

/// Maximum XML attributes permitted on a single `.qgs` element.
pub const MAX_ATTRS_PER_ELEMENT: usize = 512;

pub(crate) const MAX_EMBEDDED_CONTENT_BYTES: i64 =
    (MAX_UNCOMPRESSED_QGS_BYTES as i64) * 2 + 16 * 1024 * 1024;

/// Origin from which a survey workspace XML was loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceOrigin {
    Embedded,
    CompanionQgz,
    CompanionQgs,
}

/// Single map layer entry parsed read-only from `<projectlayers>` and `<layer-tree-group>`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceLayerEntry {
    pub id: String,
    pub name: String,
    pub source: String,
    pub provider: String,
    pub visible: bool,
    pub opacity: f32,
    pub srs_authid: Option<String>,
}

/// Read-only structural summary of a QGIS `.qgs` project XML document.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceSnapshot {
    pub project_epsg: Option<u32>,
    pub layers: Vec<WorkspaceLayerEntry>,
    pub has_user_sheet_layout: bool,
    pub user_sheet_has_map: bool,
}

/// Loaded canonical QGIS workspace XML, parsed snapshot, and lowercase hex SHA-256 fingerprint.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceXml {
    pub source: WorkspaceOrigin,
    pub xml_bytes: Vec<u8>,
    pub base_sha256: String,
    pub snapshot: WorkspaceSnapshot,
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
    load_companion(survey, None)
}

/// Reads the survey workspace XML for interactive open (`MainWindowSession.cpp:284-325`): if the
/// embedded `qgis_projects` row is corrupt/unreadable, records a warning reason in
/// `fallback_warning` and falls back to companion `.qgz` (if present) else `.qgs`.
/// When companion `.qgz` exists and fails, does NOT fall back to a potentially stale `.qgs`.
///
/// # Errors
/// Returns an ASCII English reason if `survey` cannot be opened or the selected workspace fails.
pub fn read_workspace_xml_with_fallback(survey: &Path) -> Result<Option<WorkspaceXml>, String> {
    let conn = open_survey_read_only(survey).map_err(|e| e.english_reason())?;
    let embedded_warning = match load_embedded_workspace(&conn)? {
        LoadState::Loaded(ws) => return Ok(Some(ws)),
        LoadState::Err(err) => Some(format!("embedded workspace failed: {err}")),
        LoadState::Absent => None,
    };
    load_companion(survey, embedded_warning)
}

fn load_embedded_workspace(conn: &rusqlite::Connection) -> Result<LoadState, String> {
    let raw_xml = match load_embedded_bytes(conn)? {
        EmbeddedQuery::Absent => return Ok(LoadState::Absent),
        EmbeddedQuery::Bytes(b) => b,
        EmbeddedQuery::Err(e) => return Ok(LoadState::Err(e)),
    };
    Ok(match finalize_workspace(raw_xml, WorkspaceOrigin::Embedded) {
        Ok(ws) => LoadState::Loaded(ws),
        Err(e) => LoadState::Err(e),
    })
}

/// Loads companion `<stem>.qgz` if it exists, else `<stem>.qgs` (`MainWindowSession.cpp:323-325`).
fn load_companion(
    survey: &Path,
    embedded_warning: Option<String>,
) -> Result<Option<WorkspaceXml>, String> {
    let stem = survey.file_stem().and_then(|s| s.to_str());
    match load_companion_qgz(&survey.with_extension("qgz"), stem) {
        LoadState::Loaded(mut ws) => {
            ws.fallback_warning = embedded_warning;
            return Ok(Some(ws));
        }
        LoadState::Err(err) => return Err(join_warning(embedded_warning, &err)),
        LoadState::Absent => {}
    }
    match load_companion_qgs(&survey.with_extension("qgs")) {
        LoadState::Loaded(mut ws) => {
            ws.fallback_warning = embedded_warning;
            Ok(Some(ws))
        }
        LoadState::Err(err) => Err(join_warning(embedded_warning, &err)),
        LoadState::Absent => match embedded_warning {
            Some(warn) => Err(warn),
            None => Ok(None),
        },
    }
}

fn join_warning(prefix: Option<String>, err: &str) -> String {
    match prefix {
        Some(w) => format!("{w}; {err}"),
        None => err.to_owned(),
    }
}

fn load_companion_qgz(qgz: &Path, stem: Option<&str>) -> LoadState {
    let file = match File::open(qgz) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return LoadState::Absent,
        Err(e) => return LoadState::Err(format!("cannot read companion .qgz ({:?})", e.kind())),
    };
    match file.metadata() {
        Ok(m) if !m.is_file() => return LoadState::Err("cannot read companion .qgz (not a regular file)".to_owned()),
        Ok(m) if m.len() > MAX_QGZ_ARCHIVE_BYTES => {
            return LoadState::Err(format!(
                "companion .qgz exceeds maximum allowed archive size ({MAX_QGZ_ARCHIVE_BYTES} bytes)"
            ));
        }
        Ok(_) => {}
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
        Ok(m) if !m.is_file() => return LoadState::Err("cannot read companion .qgs (not a regular file)".to_owned()),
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

fn finalize_workspace(mut raw: Vec<u8>, source: WorkspaceOrigin) -> Result<WorkspaceXml, String> {
    if raw.starts_with(b"\xEF\xBB\xBF") {
        raw.drain(..3);
    }
    let snapshot = parse_workspace_snapshot(&raw)?;
    let digest = Sha256::digest(&raw);
    let mut base_sha256 = String::with_capacity(64);
    for b in digest {
        let _ = write!(base_sha256, "{b:02x}");
    }
    Ok(WorkspaceXml { source, xml_bytes: raw, base_sha256, snapshot, fallback_warning: None })
}

#[cfg(test)]
#[path = "qgis_project_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "qgis_project_tests_b.rs"]
mod tests_b;
