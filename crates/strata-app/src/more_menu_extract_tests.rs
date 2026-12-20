//! Tests for extracting embedded non-domain vector tables (`MainWindowSession.cpp:1066-1114`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use rusqlite::Connection;
use strata_storage::gpkg::GpkgRepository;
use strata_types::crs::WorkCrs;

fn make_survey_with_ref_table(dir: &Path) -> PathBuf {
    let survey = dir.join("survey.gpkg");
    GpkgRepository::create_new_survey(&survey, WorkCrs::Epsg5187).expect("create survey");
    let conn = Connection::open(&survey).expect("open");
    conn.execute_batch(
        "CREATE TABLE \"ref_river_sample\" (fid INTEGER PRIMARY KEY AUTOINCREMENT, geom LINESTRING, name TEXT);
         INSERT INTO gpkg_contents (table_name, data_type, identifier, srs_id)
           VALUES ('ref_river_sample', 'features', 'ref_river_sample', 5187);
         INSERT INTO gpkg_geometry_columns (table_name, column_name, geometry_type_name, srs_id, z, m)
           VALUES ('ref_river_sample', 'geom', 'LINESTRING', 5187, 0, 0);
         INSERT INTO \"ref_river_sample\" (geom, name) VALUES (NULL, '형산강');",
    )
    .expect("seed ref table");
    survey
}

#[test]
fn embedded_reference_vectors_lists_only_non_domain_tables_and_extracts_them() {
    let dir = tempfile::tempdir().expect("temp");
    let clean = dir.path().join("clean.gpkg");
    GpkgRepository::create_new_survey(&clean, WorkCrs::Epsg5187).expect("clean");
    assert!(embedded_reference_vector_names(&clean).is_empty());

    let survey = make_survey_with_ref_table(dir.path());
    assert_eq!(embedded_reference_vector_names(&survey), vec!["ref_river_sample"]);

    let out_dir = dir.path().join("참조지도");
    let attempt = extract_embedded_reference_vectors(&survey, &out_dir);
    assert!(attempt.error.is_none(), "error: {:?}", attempt.error);
    assert!(attempt.failed.is_empty(), "failed: {:?}", attempt.failed);
    assert_eq!(attempt.moved.len(), 1);
    assert!(attempt.moved[0].exists());
    assert!(embedded_reference_vector_names(&survey).is_empty());

    // Extracted standalone GeoPackage must have valid GPKG PRAGMAs and retain the row.
    let ext = Connection::open(&attempt.moved[0]).expect("open extracted");
    let app_id: i64 = ext.query_row("PRAGMA application_id", [], |r| r.get(0)).expect("app_id");
    let user_ver: i64 = ext.query_row("PRAGMA user_version", [], |r| r.get(0)).expect("user_ver");
    assert_eq!(app_id, 1_196_444_487);
    assert_eq!(user_ver, 10_400);
    let name: String = ext
        .query_row("SELECT name FROM \"ref_river_sample\"", [], |r| r.get(0))
        .expect("row");
    assert_eq!(name, "형산강");

    // Domain tables in the survey must stay untouched.
    let conn = Connection::open(&survey).expect("reopen survey");
    let domain_cnt: i64 = conn
        .query_row(
            "SELECT count(*) FROM gpkg_contents WHERE table_name = 'survey_area'",
            [],
            |r| r.get(0),
        )
        .expect("domain");
    assert_eq!(domain_cnt, 1);
}

#[test]
fn extract_excludes_survey_area_and_owned_distance_buffer_tables_and_refuses_dirty() {
    let dir = tempfile::tempdir().expect("temp");
    let survey = dir.path().join("survey.gpkg");
    GpkgRepository::create_new_survey(&survey, WorkCrs::Epsg5187).expect("create");
    let conn = Connection::open(&survey).expect("open");
    conn.execute_batch(
        "CREATE TABLE \"survey_area_2\" (fid INTEGER PRIMARY KEY AUTOINCREMENT, geom POLYGON);
         INSERT INTO gpkg_contents (table_name, data_type, identifier, srs_id)
           VALUES ('survey_area_2', 'features', 'survey_area_2', 5187);
         CREATE TABLE \"buf_500\" (fid INTEGER PRIMARY KEY AUTOINCREMENT, geom POLYGON);
         INSERT INTO gpkg_contents (table_name, data_type, identifier, description, srs_id)
           VALUES ('buf_500', 'features', 'buf_500', 'ka-hgis:distance-buffer:v1:500:label', 5187);",
    )
    .expect("seed owned tables");
    drop(conn);

    assert!(
        embedded_reference_vector_names(&survey).is_empty(),
        "survey_area_* and owned distance-buffer tables must NEVER be extracted"
    );

    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(survey);
    app.is_dirty = true;
    super::ui_state::clear_all();
    open_dialog(&mut app);
    assert!(!super::ui_state::any_open());
    assert!(
        app.status_left_message().contains("저장하지 않은 편집"),
        "{}",
        app.status_left_message()
    );
}
