//! Unit tests for `soil_local` and `soil_terrain` landform column/code normalization, multi-CRS SHP/GPKG
//! library clipping, deduplication, fail-closed CRS/non-landform guards, and legacy C++ GPKG reuse.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use gdal::spatial_ref::SpatialRef;
use gdal::vector::{Feature, FieldDefn, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType};
use gdal::DriverManager;
use strata_engine::{read_table, write_new_table, Cell, ColumnKind, Row, Scope, ShapeKind, Shapes, TableLayout, Transformer};

use super::*;
use crate::soil_prepare::{COLOUR_COLUMN, LABEL_COLUMN, STORED_EPSG, TABLE};
use crate::soil_request::TERRAIN_FIELD;
use crate::soil_terrain::{cell_terrain_code, normalize_terrain_code, pick_landform_column};

fn square(x: f64, y: f64, s: f64) -> Vec<[f64; 2]> {
    vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s], [x, y]]
}

fn scope_at(x: f64, y: f64, radius: f64) -> Scope {
    let wkt = format!("POLYGON (({x} {y}, {} {y}, {} {}, {x} {}, {x} {y}))", x + 100.0, x + 100.0, y + 100.0, y + 100.0);
    Scope::around(&[wkt], radius).unwrap().unwrap()
}

fn write_shp(path: &Path, epsg: Option<u32>, col_name: &str, col_ty: OGRFieldType::Type, rows: &[(Vec<[f64; 2]>, &str)]) {
    let drv = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap();
    let mut ds = drv.create_vector_only(path).unwrap();
    let srs = epsg.map(|e| SpatialRef::from_epsg(e).unwrap());
    let lyr = ds.create_layer(LayerOptions { name: "soil", srs: srs.as_ref(), ty: OGRwkbGeometryType::wkbPolygon, options: Some(&["ENCODING=UTF-8"]) }).unwrap();
    FieldDefn::new(col_name, col_ty).unwrap().add_to_layer(&lyr).unwrap();
    for (ring, val) in rows {
        let mut feat = Feature::new(lyr.defn()).unwrap();
        match col_ty {
            OGRFieldType::OFTString => feat.set_field_string(0, val).unwrap(),
            OGRFieldType::OFTReal => feat.set_field_double(0, val.parse().unwrap()).unwrap(),
            _ => feat.set_field_integer64(0, val.parse().unwrap()).unwrap(),
        }
        let mut poly = Geometry::empty(OGRwkbGeometryType::wkbPolygon).unwrap();
        let mut r = Geometry::empty(OGRwkbGeometryType::wkbLinearRing).unwrap();
        for p in ring {
            r.add_point_2d((p[0], p[1]));
        }
        poly.add_geometry(r).unwrap();
        feat.set_geometry(poly).unwrap();
        feat.create(&lyr).unwrap();
    }
    ds.close().unwrap();
}

#[test]
fn normalize_terrain_code_and_pick_landform_column_enforce_landform_only() {
    assert_eq!(normalize_terrain_code("01"), Some("01"));
    assert_eq!(normalize_terrain_code("4"), Some("04"));
    assert_eq!(normalize_terrain_code("4.0"), Some("04"));
    assert_eq!(normalize_terrain_code("  하성평탄지 "), Some("06"));
    assert_eq!(normalize_terrain_code("곡간지 및 선상지"), Some("04"));
    assert_eq!(normalize_terrain_code("곡간 및 선상지"), Some("04"));
    assert_eq!(normalize_terrain_code("곡간/선상지"), Some("04"));
    assert_eq!(normalize_terrain_code("용암류평탄지"), Some("10"));
    assert_eq!(normalize_terrain_code("미사식양질"), None);
    assert_eq!(cell_terrain_code(Some(&Cell::Real(4.0))), Some("04"));
    assert_eq!(cell_terrain_code(Some(&Cell::Real(4.5))), None);
    assert_eq!(cell_terrain_code(Some(&Cell::Integer(6))), Some("06"));

    let cols = vec![
        ("code_st".to_owned(), ColumnKind::Text),
        ("TPGRP_NM".to_owned(), ColumnKind::Text),
        ("soil_type_geo".to_owned(), ColumnKind::Text),
    ];
    assert_eq!(pick_landform_column(&cols).as_deref(), Some("soil_type_geo"));

    let dbf_trunc = vec![("soil_type_".to_owned(), ColumnKind::Text)];
    assert_eq!(pick_landform_column(&dbf_trunc).as_deref(), Some("soil_type_"));

    let ko_trunc = vec![("분포지".to_owned(), ColumnKind::Text)];
    assert_eq!(pick_landform_column(&ko_trunc).as_deref(), Some("분포지"));

    let blocked = vec![
        ("code_st".to_owned(), ColumnKind::Text),
        ("code_dc".to_owned(), ColumnKind::Text),
        ("deepsoil".to_owned(), ColumnKind::Text),
        ("slope_cd".to_owned(), ColumnKind::Text),
        ("TPGRP_ID".to_owned(), ColumnKind::Integer),
        ("TPGRP_AREA".to_owned(), ColumnKind::Real),
        ("분포지형면적".to_owned(), ColumnKind::Real),
    ];
    assert_eq!(pick_landform_column(&blocked), None);
}

#[test]
fn library_merges_multi_crs_shp_and_gpkg_dedups_and_rejects_bad_files() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("soil_lib");
    let survey = dir.path().join("survey");
    std::fs::create_dir_all(lib.join("sub")).unwrap();
    std::fs::create_dir_all(&survey).unwrap();
    let scope = scope_at(200_000.0, 450_000.0, 2_000.0);

    // 1) EPSG:5174 SHP with float code 4.0 (곡간지/선상지)
    let to_5174 = Transformer::new(5186, 5174).unwrap();
    let r1_5186 = square(200_200.0, 450_200.0, 300.0);
    let r1_5174 = to_5174.transform_all(&r1_5186).unwrap();
    write_shp(&lib.join("sheet_a.shp"), Some(5174), "TPGRP_TPCD", OGRFieldType::OFTReal, &[(r1_5174, "4.0")]);

    // 2) Duplicate polygon in EPSG:5186 GPKG + second unique polygon with Korean name ("하성평탄지")
    let r2_5186 = square(200_700.0, 450_200.0, 300.0);
    let gpkg_src = lib.join("sub").join("sheet_b.gpkg");
    let layout = TableLayout {
        table: "landform_kr",
        epsg: 5186,
        kind: ShapeKind::Polygons,
        columns: &[("분포지형", ColumnKind::Text)],
    };
    write_new_table(
        &gpkg_src,
        &layout,
        &mut vec![
            Row { shapes: Shapes::Polygons(vec![vec![r1_5186]]), cells: vec![Cell::Text("04".to_owned())] },
            Row { shapes: Shapes::Polygons(vec![vec![r2_5186]]), cells: vec![Cell::Text("하성평탄지".to_owned())] },
        ]
        .into_iter(),
    )
    .unwrap();

    // 3) Non-landform 심토토성 SHP (must be skipped)
    write_shp(&lib.join("subsoil_wrong.shp"), Some(5186), "code_st", OGRFieldType::OFTString, &[(square(200_000.0, 450_500.0, 200.0), "05")]);

    // 4) Unknown CRS SHP (must be skipped fail-closed)
    write_shp(&lib.join("no_crs.shp"), None, "soil_type_", OGRFieldType::OFTString, &[(square(200_000.0, 450_800.0, 200.0), "01")]);

    // 5) Distant SHP (fast-rejected by bbox)
    write_shp(&lib.join("distant.shp"), Some(5186), "soil_type_", OGRFieldType::OFTString, &[(square(380_000.0, 620_000.0, 300.0), "01")]);

    let requested = survey.join(crate::soil_prepare::FILE_NAME);
    let prepared = prepare_from_library(&scope, &requested, Some(&survey), &lib, &|| false)
        .unwrap()
        .expect("materialized from library");
    assert_eq!(prepared.rows, 2, "duplicate polygon suppressed and 3 invalid/distant files skipped");

    let mut codes = Vec::new();
    let mut colors = Vec::new();
    let mut labels = Vec::new();
    read_table(&prepared.gpkg, TABLE, &[TERRAIN_FIELD, COLOUR_COLUMN, LABEL_COLUMN], &mut |r| {
        if let [Cell::Text(c), Cell::Text(col), Cell::Text(lbl)] = r.cells.as_slice() {
            codes.push(c.clone());
            colors.push(col.clone());
            labels.push(lbl.clone());
        }
        true
    })
    .unwrap();
    codes.sort();
    assert_eq!(codes, vec!["04", "06"]);
    assert!(colors.contains(&"#FEF4B6".to_owned()) && colors.contains(&"#C0EFF5".to_owned()));
    assert!(labels.contains(&"곡간·선상".to_owned()) && labels.contains(&"하성평탄".to_owned()));
}

#[test]
fn utf8_shp_without_cpg_and_korean_column_with_ascii_codes_retries_utf8_and_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    let survey = dir.path().join("survey");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(&survey).unwrap();
    let shp = lib.join("ko_col.shp");
    write_shp(&shp, Some(5186), "분포지형", OGRFieldType::OFTString, &[(square(200_100.0, 450_100.0, 300.0), "01")]);
    let _ = std::fs::remove_file(shp.with_extension("cpg"));

    let scope = scope_at(200_000.0, 450_000.0, 1_000.0);
    let prepared = prepare_from_library(&scope, &survey.join(crate::soil_prepare::FILE_NAME), Some(&survey), &lib, &|| false)
        .unwrap()
        .expect("UTF-8 retry recovered Korean column name");
    assert_eq!(prepared.rows, 1);
}

#[test]
fn legacy_cpp_gpkg_is_found_styled_and_original_file_stays_unmodified() {
    let dir = tempfile::tempdir().unwrap();
    let legacy_dir = dir.path().join("ka-hgis-reference-cpp001");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    let legacy_file = legacy_dir.join(crate::soil_prepare::FILE_NAME);
    let layout = TableLayout {
        table: TABLE,
        epsg: STORED_EPSG,
        kind: ShapeKind::Polygons,
        columns: &[(TERRAIN_FIELD, ColumnKind::Text)],
    };
    write_new_table(
        &legacy_file,
        &layout,
        &mut vec![Row {
            shapes: Shapes::Polygons(vec![vec![square(200_100.0, 450_100.0, 300.0)]]),
            cells: vec![Cell::Text("08".to_owned())],
        }]
        .into_iter(),
    )
    .unwrap();
    let orig_bytes = std::fs::read(&legacy_file).unwrap();

    assert!(has_legacy_cpp_gpkg(dir.path()));
    let found = find_legacy_cpp_gpkgs(dir.path());
    assert_eq!(found, vec![legacy_file.clone()]);

    let scope = scope_at(200_000.0, 450_000.0, 1_000.0);
    let prepared = prepare_from_legacy_gpkg(&scope, &dir.path().join(crate::soil_prepare::FILE_NAME), &legacy_file, &|| false)
        .unwrap()
        .expect("legacy C++ gpkg materialized");
    assert_eq!(prepared.rows, 1);
    assert_ne!(prepared.gpkg, legacy_file);
    assert_eq!(std::fs::read(&legacy_file).unwrap(), orig_bytes, "original C++ gpkg must never be modified");

    // Cancelled run creates no output directory.
    let before: usize = std::fs::read_dir(dir.path()).unwrap().count();
    let err = prepare_from_legacy_gpkg(&scope, &dir.path().join(crate::soil_prepare::FILE_NAME), &legacy_file, &|| true).unwrap_err();
    assert!(matches!(err, Stopped::Cancelled(_)));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), before);
}
