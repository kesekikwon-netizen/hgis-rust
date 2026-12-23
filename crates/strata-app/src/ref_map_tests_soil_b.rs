//! Integration tests for Wave 7.2 4-tier soil resolution:
//! Tier 1 shared local library (offline & online), Tier 2 NAAS recovery, Tier 3 legacy C++ GPKG
//! fallback with zero duplicate folders, provenance invalidation on library change, and right-click force refresh.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::Ordering;

use serde_json::json;
use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer};
use strata_refmap::soil_prepare::{FILE_NAME, STORED_EPSG, TABLE};
use strata_refmap::soil_request::TERRAIN_FIELD;
use strata_refmap::transfer::{Request, TransferFailure};

use super::tests::{bench, CENTRE};
use crate::download_jobs::DownloadJobState;

fn soil_ring_near_centre(dx: f64, dy: f64) -> Vec<[f64; 2]> {
    let at = Transformer::new(5187, 5186).unwrap().transform(CENTRE).unwrap();
    let (x, y) = (at[0] + dx, at[1] + dy);
    vec![[x, y], [x + 300.0, y], [x + 300.0, y + 300.0], [x, y + 300.0], [x, y]]
}

fn write_raw_soil_gpkg(path: &Path, table: &str, col: &str, code: &str, dx: f64) {
    let layout = TableLayout {
        table,
        epsg: STORED_EPSG,
        kind: ShapeKind::Polygons,
        columns: &[(col, ColumnKind::Text)],
    };
    write_new_table(
        path,
        &layout,
        &mut vec![Row {
            shapes: Shapes::Polygons(vec![vec![soil_ring_near_centre(dx, 0.0)]]),
            cells: vec![Cell::Text(code.to_owned())],
        }]
        .into_iter(),
    )
    .unwrap();
}

fn count_ref_dirs(root: &Path) -> usize {
    std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("ka-hgis-reference-")))
        .count()
}

fn panic_fetch(_: &Request) -> Result<Vec<u8>, TransferFailure> {
    panic!("network must not be contacted when Tier 1 library serves soil")
}

#[test]
fn soil_library_folder_serves_landform_offline_and_force_refresh_picks_up_new_files() {
    let lib_dir = tempfile::tempdir().unwrap();
    write_raw_soil_gpkg(&lib_dir.path().join("gyeongbuk.gpkg"), "landform", "분포지형", "하성평탄지", 200.0);

    let mut b = bench(panic_fetch, || false);
    b.app.set_soil_library_dir(Some(lib_dir.path().to_path_buf()));
    b.app.handle_ribbon_click("토양");
    b.frame(1.0);

    assert_eq!(b.requests.load(Ordering::SeqCst), 0);
    assert!(b.app.left_layers.entries.iter().any(|e| e.layer_key == "ref_soil"));
    assert_eq!(b.status(), "공용 토양도 보관 폴더에서 분포지형을 불러왔습니다.");
    let spec1 = b.app.ref_vectors.spec_of("ref_soil").expect("loaded").file.clone();
    assert_eq!(strata_engine::table_facts(&spec1, TABLE).unwrap().rows, 1);

    // Adding a second file and using right-click force refresh bypasses Tier 0 cache and loads both polygons.
    write_raw_soil_gpkg(&lib_dir.path().join("gyeongbuk_2.gpkg"), "landform", "soil_type_geo", "01", 800.0);
    b.app.force_refresh_reference_map(&super::SOIL);
    b.frame(2.0);
    let spec2 = b.app.ref_vectors.spec_of("ref_soil").expect("refreshed").file.clone();
    assert_ne!(spec1, spec2);
    assert_eq!(strata_engine::table_facts(&spec2, TABLE).unwrap().rows, 2);
}

#[test]
fn legacy_cpp_gpkg_fallback_works_on_naas_503_without_folder_spam_and_upgrades_on_naas_recovery() {
    let naas_503 = |_: &Request| Err(TransferFailure::ServiceUnavailable);
    let mut b = bench(naas_503, || true);
    let legacy_dir = b.dir.path().join("ka-hgis-reference-cppold");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    write_raw_soil_gpkg(&legacy_dir.join(FILE_NAME), TABLE, TERRAIN_FIELD, "08", 300.0);

    // 1st press during HTTP 503: NAAS fails fast (1 hits request), Tier 3 materializes legacy C++ once.
    b.app.handle_ribbon_click("토양");
    b.frame(1.0);
    assert_eq!(b.requests.load(Ordering::SeqCst), 1);
    assert!(b.app.left_layers.entries.iter().any(|e| e.layer_key == "ref_soil"));
    assert!(b.status().contains("기존 토양도"), "{}", b.status());
    let dirs_after_first = count_ref_dirs(b.dir.path());
    assert_eq!(dirs_after_first, 2, "original C++ dir + 1 derived dir");

    // 2nd session press while NAAS still 503: reuses derived legacy dir without creating a 3rd folder!
    b.app.left_layers.entries.retain(|e| e.layer_key != "ref_soil");
    b.app.handle_ribbon_click("토양");
    b.frame(2.0);
    assert_eq!(count_ref_dirs(b.dir.path()), 2, "zero folder proliferation on repeated fallback");

    // When NAAS recovers later, complete=false lets the next session automatically upgrade to full NAAS map.
    let naas_ok = |req: &Request| -> Result<Vec<u8>, TransferFailure> {
        if req.url.contains("&resultType=hits&") {
            return Ok(br#"<FeatureCollection numberMatched="1"/>"#.to_vec());
        }
        let table: f64 = req.url.split('&').find_map(|p| p.strip_prefix("typeNames=soilmap:SOIL_")).and_then(|n| n.parse().ok()).unwrap();
        let ring = soil_ring_near_centre(table * 400.0, 0.0);
        Ok(json!({
            "type": "FeatureCollection",
            "crs": {"type": "name", "properties": {"name": "EPSG:5186"}},
            "features": [{"type": "Feature", "properties": {"soil_type_geo": "04"}, "geometry": {"type": "Polygon", "coordinates": [ring]}}]
        })
        .to_string()
        .into_bytes())
    };
    b.app.left_layers.entries.retain(|e| e.layer_key != "ref_soil");
    b.app.ref_maps = super::run::RefMapJobs::for_test(std::sync::Arc::new(move |req, _| naas_ok(req)), || true);
    b.app.handle_ribbon_click("토양");
    b.frame(3.0);
    assert_eq!(b.status(), super::SOIL.added);
    let upgraded = b.app.ref_vectors.spec_of("ref_soil").expect("upgraded").file.clone();
    assert_eq!(strata_engine::table_facts(&upgraded, TABLE).unwrap().rows, 3);
}

#[test]
fn empty_library_dir_offline_reports_clear_library_miss_message() {
    let empty_lib = tempfile::tempdir().unwrap();
    let mut b = bench(panic_fetch, || false);
    b.app.set_soil_library_dir(Some(empty_lib.path().to_path_buf()));
    b.app.handle_ribbon_click("토양");
    b.frame(1.0);
    assert!(!b.app.left_layers.entries.iter().any(|e| e.layer_key == "ref_soil"));
    let jobs = b.app.download_jobs.jobs();
    assert!(matches!(
        &jobs[0].state,
        DownloadJobState::Stopped { reason, .. } if reason.contains("공용 토양도 보관 폴더")
    ));
}

#[test]
fn tier0_kept_soil_map_hits_when_library_unchanged_and_invalidates_on_change_or_clear() {
    let lib_a = tempfile::tempdir().unwrap();
    let lib_b = tempfile::tempdir().unwrap();
    write_raw_soil_gpkg(&lib_a.path().join("a.gpkg"), "soil_a", "분포지형", "산악지", 150.0);
    write_raw_soil_gpkg(&lib_b.path().join("b1.gpkg"), "soil_b", "soil_type_geo", "06", 200.0);
    write_raw_soil_gpkg(&lib_b.path().join("b2.gpkg"), "soil_b", "soil_type_geo", "08", 700.0);

    let mut b = bench(panic_fetch, || false);
    b.app.set_soil_library_dir(Some(lib_a.path().to_path_buf()));
    b.app.handle_ribbon_click("토양");
    b.frame(1.0);
    let first_file = b.app.ref_vectors.spec_of("ref_soil").expect("loaded a").file.clone();
    assert_eq!(count_ref_dirs(b.dir.path()), 1);

    // Same library_dir on next session -> Tier 0 cache hit (0 new jobs, 0 new folders).
    b.app.left_layers.entries.retain(|e| e.layer_key != "ref_soil");
    let jobs_before = b.app.download_jobs.len();
    b.app.handle_ribbon_click("토양");
    assert_eq!(b.status(), super::SOIL.kept);
    assert_eq!(b.app.download_jobs.len(), jobs_before);
    assert_eq!(b.app.ref_vectors.spec_of("ref_soil").unwrap().file, first_file);

    // Changing library_dir to lib_b invalidates Tier 0 cache and extracts lib_b (2 rows).
    b.app.left_layers.entries.retain(|e| e.layer_key != "ref_soil");
    b.app.set_soil_library_dir(Some(lib_b.path().to_path_buf()));
    b.app.handle_ribbon_click("토양");
    b.frame(2.0);
    let second_file = b.app.ref_vectors.spec_of("ref_soil").expect("loaded b").file.clone();
    assert_ne!(second_file, first_file);
    assert_eq!(strata_engine::table_facts(&second_file, TABLE).unwrap().rows, 2);

    // Clearing library_dir invalidates Tier 0 cache (offline -> refuses cleanly without remounting lib_b).
    b.app.left_layers.entries.retain(|e| e.layer_key != "ref_soil");
    b.app.clear_soil_library_dir();
    b.app.handle_ribbon_click("토양");
    assert_eq!(b.status(), super::SOIL.offline);
    assert!(!b.app.left_layers.entries.iter().any(|e| e.layer_key == "ref_soil"));
}

#[test]
fn manual_soil_import_rejects_non_landform_gpkg_and_preserves_existing_soil_layer() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("subsoil.gpkg");
    write_raw_soil_gpkg(&bad, "subsoil", "code_st", "05", 100.0);

    let mut b = bench(panic_fetch, || false);
    assert!(!b.app.load_local_soil_file(&bad));
    assert!(b.status().contains("분포지형"), "{}", b.status());
    assert!(!b.app.left_layers.entries.iter().any(|e| e.layer_key == "ref_soil"));
}
