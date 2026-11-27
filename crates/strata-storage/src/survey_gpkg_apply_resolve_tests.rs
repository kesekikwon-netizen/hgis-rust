//! TDD regression tests for Item #18 cross-review finding P2-5
//! (`create_missing_table` DOUBLE/FLOAT type mapping and R-tree `update4`/`update5` triggers).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::Connection;
use strata_types::crs::WorkCrs;

use crate::edit_buffer::LayerEditBuffer;
use crate::gpkg::GpkgRepository;
use crate::gpkg_sql_functions::register_gpkg_sql_functions;
use crate::survey_gpkg_read::SurveyFileTable;

use super::apply_table_edits;

#[test]
fn create_missing_table_maps_double_float_and_installs_update4_update5_triggers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("missing_table_resolve.gpkg");
    GpkgRepository::create_new_survey(&path, WorkCrs::Epsg5187).expect("create");

    let mut layer = LayerEditBuffer::default();
    layer.add_unsaved_feature(
        "POLYGON ((200000 450000, 200010 450000, 200010 450010, 200000 450010, 200000 450000))".to_owned(),
        BTreeMap::from([
            ("area_d".to_owned(), "100.5".to_owned()),
            ("ratio_f".to_owned(), "0.25".to_owned()),
            ("score_r".to_owned(), "3.5".to_owned()),
            ("cnt".to_owned(), "7".to_owned()),
            ("jibun".to_owned(), "1-1".to_owned()),
        ]),
    );
    let table = SurveyFileTable {
        table: "cadastral_copied".to_owned(),
        srs_id: 5187,
        geometry_type: "POLYGON".to_owned(),
        columns: vec![
            ("area_d".to_owned(), "DOUBLE".to_owned()),
            ("ratio_f".to_owned(), "FLOAT".to_owned()),
            ("score_r".to_owned(), "REAL".to_owned()),
            ("cnt".to_owned(), "INTEGER".to_owned()),
            ("jibun".to_owned(), "TEXT".to_owned()),
        ],
        layer,
        baseline: Vec::new(),
    };

    let conn = Connection::open(&path).expect("open");
    register_gpkg_sql_functions(&conn).expect("funcs");
    assert_eq!(apply_table_edits(&conn, &table).expect("apply"), Some(1));

    // Verify DOUBLE and FLOAT map to REAL (consistent with attr_value).
    let mut stmt = conn.prepare("SELECT name, type FROM pragma_table_info('cadastral_copied')").expect("pragma");
    let col_types: BTreeMap<String, String> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .expect("query")
        .map(|r| r.expect("row"))
        .collect();
    assert_eq!(col_types.get("area_d").map(String::as_str), Some("REAL"));
    assert_eq!(col_types.get("ratio_f").map(String::as_str), Some("REAL"));
    assert_eq!(col_types.get("score_r").map(String::as_str), Some("REAL"));
    assert_eq!(col_types.get("cnt").map(String::as_str), Some("INTEGER"));
    assert_eq!(col_types.get("jibun").map(String::as_str), Some("TEXT"));

    // Verify all 7 R-tree triggers matching survey_gpkg_ddl.rs:135-141 exist.
    let mut trig_stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'cadastral_copied'")
        .expect("triggers");
    let triggers: BTreeSet<String> = trig_stmt
        .query_map([], |r| r.get::<_, String>(0))
        .expect("query")
        .map(|r| r.expect("row"))
        .collect();
    for suffix in ["insert", "update6", "update7", "update2", "update5", "update4", "delete"] {
        let name = format!("rtree_cadastral_copied_geom_{suffix}");
        assert!(triggers.contains(&name), "missing R-tree trigger {name}");
    }

    // Exercise update5 (fid changed, non-empty geom) and update4 (fid changed, NULL geom).
    conn.execute("UPDATE \"cadastral_copied\" SET fid = 42 WHERE fid = 1", []).expect("update fid");
    let ids: Vec<i64> = conn
        .prepare("SELECT id FROM \"rtree_cadastral_copied_geom\"")
        .expect("rtree")
        .query_map([], |r| r.get(0))
        .expect("q")
        .map(|r| r.expect("id"))
        .collect();
    assert_eq!(ids, vec![42], "update5 must move R-tree entry from old fid 1 to new fid 42");

    conn.execute("UPDATE \"cadastral_copied\" SET fid = 43, geom = NULL WHERE fid = 42", []).expect("update fid+null");
    let rem: i64 = conn
        .query_row("SELECT count(*) FROM \"rtree_cadastral_copied_geom\"", [], |r| r.get(0))
        .expect("count");
    assert_eq!(rem, 0, "update4 must clear R-tree entry when fid changes and geom becomes NULL");
}
