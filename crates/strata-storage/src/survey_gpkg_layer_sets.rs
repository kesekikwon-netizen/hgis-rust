//! Atomic `ka_hgis_layer_sets` persistence inside survey GeoPackages
//! (`target/cpp-ref/src/app/KaDrawingLayerSets.cpp:29-59`).
//!
//! Reads use `open_survey_read_only` (sidecar-free, WAL-safe). Writes run inside the caller's
//! `VACUUM INTO` generation transaction so survey edits, distance buffers, and layer-set metadata
//! commit or roll back together without disturbing untouched tables.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::sqlite_read::open_survey_read_only;

pub const LAYER_SETS_TABLE: &str = "ka_hgis_layer_sets";
pub const LAYER_SETS_VERSION: u32 = 1;

/// Map of layer-set display name -> (`layer_key` -> visible).
pub type LayerSetCatalog = BTreeMap<String, BTreeMap<String, bool>>;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    sets: LayerSetCatalog,
}

fn validate_sets(sets: &LayerSetCatalog) -> Result<(), String> {
    if sets.iter().any(|(name, checks)| name.is_empty() || name.trim() != name || checks.keys().any(String::is_empty)) {
        return Err("invalid layer-set metadata name or layer key".to_owned());
    }
    Ok(())
}

/// Reads and validates `ka_hgis_layer_sets` from an open connection (`Ok(None)` if table absent).
pub fn read_layer_sets_from_conn(conn: &Connection) -> Result<Option<LayerSetCatalog>, String> {
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1 COLLATE NOCASE)",
            [LAYER_SETS_TABLE],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !exists {
        return Ok(None);
    }
    let count: i64 = conn.query_row(&format!("SELECT count(*) FROM {LAYER_SETS_TABLE}"), [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if count == 0 {
        return Ok(Some(LayerSetCatalog::new()));
    }
    if count != 1 {
        return Err("invalid layer-set metadata row count".to_owned());
    }
    let payload: String = conn
        .query_row(&format!("SELECT payload FROM {LAYER_SETS_TABLE} WHERE id=1"), [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let document: Document = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
    if document.version != LAYER_SETS_VERSION {
        return Err(format!("unsupported layer-set metadata version {}", document.version));
    }
    validate_sets(&document.sets)?;
    Ok(Some(document.sets))
}

/// Reads `ka_hgis_layer_sets` read-only without creating `-wal`/`-shm` sidecars.
pub fn read_layer_sets(path: &Path) -> Result<Option<LayerSetCatalog>, String> {
    let conn = open_survey_read_only(path).map_err(|e| e.to_string())?;
    read_layer_sets_from_conn(&conn)
}

/// Writes `ka_hgis_layer_sets` inside an active generation transaction.
/// Validates existing rows first, leaves legacy files untouched when absent & empty, and never
/// registers the metadata table in `gpkg_contents`.
pub fn write_layer_sets_in_tx(conn: &Connection, sets: &LayerSetCatalog) -> Result<(), String> {
    let existing = read_layer_sets_from_conn(conn)?;
    if existing.is_none() && sets.is_empty() {
        return Ok(());
    }
    validate_sets(sets)?;
    let payload = serde_json::to_string(&Document { version: LAYER_SETS_VERSION, sets: sets.clone() }).map_err(|e| e.to_string())?;
    conn.execute_batch(&format!("CREATE TABLE IF NOT EXISTS {LAYER_SETS_TABLE} (id INTEGER PRIMARY KEY CHECK(id=1), payload TEXT NOT NULL)"))
        .map_err(|e| e.to_string())?;
    conn.execute(
        &format!("INSERT INTO {LAYER_SETS_TABLE} (id,payload) VALUES (1,?1) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload"),
        [payload],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Bridges an opaque SQLite writer into a validated [`LayerSetCatalog`] via a scratch database.
pub fn extract_layer_sets_via(write_fn: impl FnOnce(&Path) -> Result<(), String>) -> Result<LayerSetCatalog, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let scratch = dir.path().join("layer_sets.sqlite");
    {
        let conn = Connection::open(&scratch).map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA user_version = 0;").map_err(|e| e.to_string())?;
        conn.close().map_err(|(_, e)| e.to_string())?;
    }
    write_fn(&scratch)?;
    Ok(read_layer_sets(&scratch)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_save::sha256_fingerprint;
    use crate::survey_gpkg_read::read_survey_tables;
    use crate::survey_gpkg_save::{save_survey_full, SaveSource};

    fn demo_copy(dir: &Path, name: &str) -> std::path::PathBuf {
        let dst = dir.join(name);
        std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"), &dst).expect("copy demo");
        dst
    }

    #[test]
    fn atomic_save_persists_layer_sets_and_preserves_untouched_tables() {
        let dir = tempfile::tempdir().expect("temp");
        let path = demo_copy(dir.path(), "sets.gpkg");
        Connection::open(&path)
            .expect("open")
            .execute_batch("CREATE TABLE qgis_projects (name TEXT PRIMARY KEY, metadata BLOB, content BLOB); INSERT INTO qgis_projects VALUES ('survey', x'0102', x'DEADBEEF');")
            .expect("seed");
        let tables = read_survey_tables(&path).expect("tables");
        let empty = LayerSetCatalog::new();
        save_survey_full(&path, SaveSource::InPlace, &tables, None, Some(&empty)).expect("empty save");
        assert_eq!(read_layer_sets(&path).expect("read absent"), None);

        let mut sets = LayerSetCatalog::new();
        sets.insert("유구 배치".to_owned(), BTreeMap::from([("feature_poly".to_owned(), true), ("survey_area".to_owned(), false)]));
        save_survey_full(&path, SaveSource::InPlace, &tables, None, Some(&sets)).expect("save sets");
        assert_eq!(read_layer_sets(&path).expect("read sets"), Some(sets));
        let conn = Connection::open(&path).expect("verify");
        let raw: Vec<u8> = conn.query_row("SELECT content FROM qgis_projects WHERE name='survey'", [], |r| r.get(0)).expect("qgis_projects");
        assert_eq!(raw, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        let reg: i64 = conn.query_row("SELECT count(*) FROM gpkg_contents WHERE table_name='ka_hgis_layer_sets'", [], |r| r.get(0)).expect("contents");
        assert_eq!(reg, 0);
        drop(conn);

        save_survey_full(&path, SaveSource::InPlace, &tables, None, Some(&empty)).expect("clear sets");
        assert_eq!(read_layer_sets(&path).expect("read cleared"), Some(LayerSetCatalog::new()));
    }

    #[test]
    fn corrupt_or_future_layer_sets_abort_save_atomically() {
        let dir = tempfile::tempdir().expect("temp");
        let path = demo_copy(dir.path(), "future.gpkg");
        Connection::open(&path)
            .expect("open")
            .execute_batch("CREATE TABLE ka_hgis_layer_sets (id INTEGER PRIMARY KEY CHECK(id=1), payload TEXT NOT NULL); INSERT INTO ka_hgis_layer_sets VALUES (1, '{\"version\":99,\"sets\":{}}');")
            .expect("inject future");
        let before = sha256_fingerprint(&path).expect("before");
        let tables = read_survey_tables(&path).expect("tables");
        let empty = LayerSetCatalog::new();
        assert!(save_survey_full(&path, SaveSource::InPlace, &tables, None, Some(&empty)).is_err());
        assert_eq!(sha256_fingerprint(&path).expect("after"), before);
    }
}
