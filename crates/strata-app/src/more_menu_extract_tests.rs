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

    // Extracted standalone GeoPackage must retain the row.
    let ext = Connection::open(&attempt.moved[0]).expect("open extracted");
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
