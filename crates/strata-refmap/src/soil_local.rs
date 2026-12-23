//! Local NAAS 분포지형 (`soil_type_geo`) preparation from a user-configured shared SHP/GPKG library folder
//! or a legacy C++ `토양도_흙토람.gpkg` inside the survey folder. Never modifies original user files;
//! PROJ-reprojects to `EPSG:5186`, clips via prepared GEOS geometry (`ScopeTest::cut_polygon`), deduplicates
//! overlapping sheets, and writes a standard `soil_map` GeoPackage with official 11-class colors/labels.

use std::collections::HashSet;
use std::path::Path;

use strata_engine::{write_new_table, ColumnKind, Row, Scope, ShapeKind, TableLayout};

use crate::soil_prepare::{COLOUR_COLUMN, LABEL_COLUMN, NO_TRANSFORM, STORED_EPSG, TABLE};
use crate::soil_request::TERRAIN_FIELD;
use crate::transfer::{new_storage, Prepared, Stopped, Why, CANCELLED, NOT_SAVED, NOT_VERIFIED};

#[path = "soil_local_read.rs"]
mod read;
#[path = "soil_local_scan.rs"]
pub mod scan;
#[cfg(test)]
#[path = "soil_local_tests.rs"]
mod tests;

pub use read::resolve_cpg_encoding;
pub use scan::{find_legacy_cpp_gpkgs, has_legacy_cpp_gpkg};

fn write_materialized(
    requested: &Path,
    rows: Vec<Row>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Prepared>, Stopped> {
    if rows.is_empty() {
        return Ok(None);
    }
    if cancelled() {
        return Err(Stopped::Cancelled(CANCELLED.to_owned()));
    }
    let (folder, gpkg) = new_storage(requested)?;
    let expected = rows.len() as u64;
    let layout = TableLayout {
        table: TABLE,
        epsg: STORED_EPSG,
        kind: ShapeKind::Polygons,
        columns: &[
            (TERRAIN_FIELD, ColumnKind::Text),
            (COLOUR_COLUMN, ColumnKind::Text),
            (LABEL_COLUMN, ColumnKind::Text),
        ],
    };
    let written = write_new_table(&gpkg, &layout, &mut rows.into_iter());
    match written {
        Ok(stored) if stored == expected && !cancelled() => {
            Ok(Some(Prepared { folder, gpkg, rows: stored, warnings: Vec::new() }))
        }
        Ok(_) if cancelled() => {
            let _ = std::fs::remove_dir_all(&folder);
            Err(Stopped::Cancelled(CANCELLED.to_owned()))
        }
        Ok(_) => {
            let _ = std::fs::remove_dir_all(&folder);
            Err(Stopped::Failed(Why::Storage, NOT_VERIFIED.to_owned()))
        }
        Err(_) => {
            let _ = std::fs::remove_dir_all(&folder);
            Err(Stopped::Failed(Why::Storage, NOT_SAVED.to_owned()))
        }
    }
}

/// Scans `library_dir` for official NAAS 분포지형 SHP/GPKG files overlapping `scope` (`EPSG:5186`), clips
/// and deduplicates matching polygons, and materializes a standard `soil_map` GeoPackage beside `requested`.
/// Returns `Ok(None)` when no valid landform polygons overlap `scope`.
///
/// # Errors
/// `Stopped::Cancelled` on cancel, or `Stopped::Failed` on transform/storage failure.
pub fn prepare_from_library(
    scope: &Scope,
    requested: &Path,
    survey_folder: Option<&Path>,
    library_dir: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Prepared>, Stopped> {
    let files = scan::collect_library_files(library_dir, survey_folder, cancelled)?;
    if files.is_empty() {
        return Ok(None);
    }
    // Validate the survey scope once upfront; individual bad-CRS files inside `library_dir` are skipped.
    let _ = scope.polygons().map_err(|_| Stopped::Failed(Why::Data, NO_TRANSFORM.to_owned()))?;
    let clipper = scope.test().map_err(|_| Stopped::Failed(Why::Data, NO_TRANSFORM.to_owned()))?;
    let mut seen: HashSet<read::PolySig> = HashSet::new();
    let mut out_rows = Vec::new();
    for file in files {
        if cancelled() {
            return Err(Stopped::Cancelled(CANCELLED.to_owned()));
        }
        let is_shp = file.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("shp"));
        let batch = if is_shp {
            read::extract_shapefile(&file, scope, &clipper, cancelled)?
        } else {
            read::extract_gpkg(&file, scope, &clipper, true, cancelled)?
        };
        for (row, sig) in batch {
            if seen.insert(sig) {
                out_rows.push(row);
            }
        }
    }
    write_materialized(requested, out_rows, cancelled)
}

/// Reads a single legacy C++ `토양도_흙토람.gpkg` (without modifying it), clips to `scope` (`EPSG:5186`),
/// styles with official 11-class 분포지형 colors/labels, and writes a derived GeoPackage beside `requested`.
/// Returns `Ok(None)` when no polygons in `legacy_file` intersect `scope`.
///
/// # Errors
/// `Stopped::Cancelled` on cancel, or `Stopped::Failed` on transform/storage failure.
pub fn prepare_from_legacy_gpkg(
    scope: &Scope,
    requested: &Path,
    legacy_file: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Prepared>, Stopped> {
    if cancelled() {
        return Err(Stopped::Cancelled(CANCELLED.to_owned()));
    }
    let clipper = scope.test().map_err(|_| Stopped::Failed(Why::Data, NO_TRANSFORM.to_owned()))?;
    let batch = read::extract_gpkg(legacy_file, scope, &clipper, false, cancelled)?;
    let mut seen: HashSet<read::PolySig> = HashSet::new();
    let out_rows: Vec<Row> = batch
        .into_iter()
        .filter_map(|(row, sig)| seen.insert(sig).then_some(row))
        .collect();
    write_materialized(requested, out_rows, cancelled)
}
