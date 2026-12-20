//! Tests for in-memory and single-layer EPSG:5179 SHP export (`S3-EXP5179`).
//! Coordinates are explicitly tagged by CRS (work EPSG:5187/5186 -> submission EPSG:5179 via PROJ).
//! Tolerance: `< 1e-6 m` (sub-micrometre, far tighter than `< 1 mm`) vs `strata_engine::Transformer`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use gdal::spatial_ref::{AxisMappingStrategy, SpatialRef};
use gdal::vector::{Feature, FieldDefn, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType};
use gdal::{Dataset, DriverManager};

use super::{
    export_memory_layer_to_epsg5179_shp, MemoryFeature, MemoryFieldDef, MemoryFieldKind,
    MemoryGeomType, MemoryLayerExport, MemoryValue,
};
use crate::{export_layer_to_epsg5179_shp, read_shapefile, Cell, Shapes, SubmitEncoding, SubmitSource, Transformer};

fn field(name: &str, kind: MemoryFieldKind) -> MemoryFieldDef {
    MemoryFieldDef { name: name.to_owned(), kind, width: 0, precision: 0 }
}

fn read_text_and_polys(shp: &Path, encoding: &str, col: &str) -> (Vec<String>, Vec<Vec<[f64; 2]>>) {
    let (mut texts, mut rings) = (Vec::new(), Vec::new());
    read_shapefile(shp, encoding, &[col], &mut |row| {
        if let Some(Cell::Text(s)) = row.cells.first() { texts.push(s.clone()); }
        if let Shapes::Polygons(polys) = row.shapes { rings.extend(polys.into_iter().flatten()); }
        true
    })
    .expect("read_shapefile");
    (texts, rings)
}

#[test]
fn memory_5187_polygon_exports_utf8_and_cp949_within_1e_6_m_of_proj() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("tempdir");
    // Clockwise exterior ring in EPSG:5187 metres near Gyeongju.
    let ring = [[219_800.0, 360_100.0], [219_800.0, 360_200.0], [219_900.0, 360_200.0], [219_900.0, 360_100.0], [219_800.0, 360_100.0]];
    let wkt = format!("POLYGON(({}))", ring.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(","));
    let spec = MemoryLayerExport {
        title: "조사구역".to_owned(),
        source_epsg: 5187,
        geom_type: MemoryGeomType::Polygon,
        fields: vec![field("fid", MemoryFieldKind::Integer64), field("site_name", MemoryFieldKind::String), field("area_m2", MemoryFieldKind::Real)],
        features: vec![MemoryFeature {
            wkt,
            values: vec![MemoryValue::Int(1), MemoryValue::Text("경주 황남동 유적".to_owned()), MemoryValue::Real(10_000.0)],
        }],
    };
    let tr = Transformer::new(5187, 5179).expect("proj 5187->5179");
    let expected: Vec<[f64; 2]> = ring.iter().map(|p| tr.transform(*p).expect("pt")).collect();
    for (enc, cpg_want, read_enc, stem) in [(SubmitEncoding::Utf8, "UTF-8", "UTF-8", "poly_utf8"), (SubmitEncoding::EucKr, "949", "CP949", "poly_cp949")] {
        let out = dir.path().join(format!("{stem}.shp"));
        let (written, count) = export_memory_layer_to_epsg5179_shp(&spec, &out, enc).expect("export");
        assert_eq!((written.as_path(), count), (out.as_path(), 1));
        for ext in ["shp", "shx", "dbf", "prj", "cpg"] { assert!(written.with_extension(ext).is_file(), "missing .{ext}"); }
        assert_eq!(std::fs::read_to_string(written.with_extension("cpg")).unwrap().trim(), cpg_want);
        let (texts, rings) = read_text_and_polys(&written, read_enc, "site_name");
        assert_eq!((texts, rings.len()), (vec!["경주 황남동 유적".to_owned()], 1));
        for (g, e) in rings[0].iter().zip(&expected) {
            let err = (g[0] - e[0]).hypot(g[1] - e[1]);
            assert!(err < 1e-6, "PROJ mismatch ({stem}): got={g:?} expected={e:?} err={err}");
        }
    }
}

#[test]
fn memory_5186_line_and_point_and_multipoint_promotion_match_proj() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("tempdir");
    let tr = Transformer::new(5186, 5179).expect("proj 5186->5179");
    let line_pts = [[200_000.0, 550_000.0], [200_120.0, 550_080.0]];
    let line_spec = MemoryLayerExport {
        title: "단면선".to_owned(),
        source_epsg: 5186,
        geom_type: MemoryGeomType::LineString,
        fields: vec![field("fid", MemoryFieldKind::Integer64), field("note", MemoryFieldKind::String)],
        features: vec![MemoryFeature {
            wkt: format!("LINESTRING({} {}, {} {})", line_pts[0][0], line_pts[0][1], line_pts[1][0], line_pts[1][1]),
            values: vec![MemoryValue::Int(1), MemoryValue::Text("A-A'".to_owned())],
        }],
    };
    let line_out = dir.path().join("line_5179.shp");
    assert_eq!(export_memory_layer_to_epsg5179_shp(&line_spec, &line_out, SubmitEncoding::Utf8).unwrap().1, 1);
    let mut got_lines = Vec::new();
    read_shapefile(&line_out, "UTF-8", &[], &mut |row| { if let Shapes::Lines(ls) = row.shapes { got_lines.extend(ls); } true }).unwrap();
    for (g, orig) in got_lines[0].iter().zip(&line_pts) {
        let e = tr.transform(*orig).unwrap();
        assert!((g[0] - e[0]).hypot(g[1] - e[1]) < 1e-6);
    }

    let (p1, p2) = ([200_050.0, 550_020.0], [200_070.0, 550_040.0]);
    let pt_spec = MemoryLayerExport {
        title: "유물점".to_owned(),
        source_epsg: 5186,
        geom_type: MemoryGeomType::Point,
        fields: vec![field("fid", MemoryFieldKind::Integer64), field("label", MemoryFieldKind::String)],
        features: vec![
            MemoryFeature { wkt: format!("POINT({} {})", p1[0], p1[1]), values: vec![MemoryValue::Int(1), MemoryValue::Text("토기".to_owned())] },
            MemoryFeature { wkt: format!("MULTIPOINT(({} {}), ({} {}))", p1[0], p1[1], p2[0], p2[1]), values: vec![MemoryValue::Int(2), MemoryValue::Text("철기".to_owned())] },
        ],
    };
    let pt_out = dir.path().join("pt_5179.shp");
    assert_eq!(export_memory_layer_to_epsg5179_shp(&pt_spec, &pt_out, SubmitEncoding::Utf8).unwrap().1, 2);
    let ds = Dataset::open(&pt_out).unwrap();
    assert_eq!(ds.layer(0).unwrap().defn().geom_fields().next().unwrap().field_type(), OGRwkbGeometryType::wkbMultiPoint);
    let mut got_pts = Vec::new();
    read_shapefile(&pt_out, "UTF-8", &[], &mut |row| { if let Shapes::Points(ps) = row.shapes { got_pts.extend(ps); } true }).unwrap();
    assert_eq!(got_pts.len(), 3);
    let e2 = tr.transform(p2).unwrap();
    assert!((got_pts[2][0] - e2[0]).hypot(got_pts[2][1] - e2[1]) < 1e-6);
}

#[test]
fn memory_export_fails_closed_on_invalid_crs_empty_and_bad_wkt() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("tempdir");
    let base = MemoryLayerExport {
        title: "시험".to_owned(),
        source_epsg: 5187,
        geom_type: MemoryGeomType::Point,
        fields: vec![field("fid", MemoryFieldKind::Integer64)],
        features: vec![MemoryFeature { wkt: "POINT(219800 360100)".to_owned(), values: vec![MemoryValue::Int(1)] }],
    };
    for bad_epsg in [0, -1, 999_999] {
        let mut s = base.clone();
        s.source_epsg = bad_epsg;
        let out = dir.path().join(format!("bad_{bad_epsg}.shp"));
        let err = export_memory_layer_to_epsg5179_shp(&s, &out, SubmitEncoding::Utf8).expect_err("bad epsg");
        assert!(err.0.contains("좌표계") && !out.exists(), "epsg={bad_epsg}: {err}");
    }
    let mut empty = base.clone();
    empty.features.clear();
    assert!(export_memory_layer_to_epsg5179_shp(&empty, &dir.path().join("empty.shp"), SubmitEncoding::Utf8).unwrap_err().0.contains("도형이 없습니다"));
    let mut bad_wkt = base.clone();
    bad_wkt.features[0].wkt = "NOT_A_VALID_WKT".to_owned();
    let err = export_memory_layer_to_epsg5179_shp(&bad_wkt, &dir.path().join("bad_wkt.shp"), SubmitEncoding::Utf8).unwrap_err();
    assert!(err.0.contains("WKT") || err.0.contains("도형"), "{err}");
}

#[test]
fn file_export_rejects_local_cs_empty_and_same_path_and_preserves_cp949_without_cpg() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("tempdir");
    let local_shp = dir.path().join("local_cs.shp");
    {
        let drv = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap();
        let mut ds = drv.create_vector_only(&local_shp).unwrap();
        let srs = SpatialRef::from_wkt(r#"LOCAL_CS["RawCAD",UNIT["metre",1]]"#).unwrap();
        let mut layer = ds.create_layer(LayerOptions { name: "local_cs", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPoint, options: None }).unwrap();
        layer.create_feature(Geometry::from_wkt("POINT(10 20)").unwrap()).unwrap();
    }
    let local_src = SubmitSource { gpkg: local_shp, table: String::new(), title: "로컬도면".to_owned() };
    assert!(export_layer_to_epsg5179_shp(&local_src, &dir.path().join("local_out.shp"), SubmitEncoding::Utf8, None).unwrap_err().0.contains("좌표계"));

    let cp949_shp = dir.path().join("kor_cp949.shp");
    {
        let drv = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap();
        let mut ds = drv.create_vector_only(&cp949_shp).unwrap();
        let mut srs = SpatialRef::from_epsg(5186).unwrap();
        srs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
        let layer = ds.create_layer(LayerOptions { name: "kor_cp949", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPoint, options: Some(&["ENCODING=949"]) }).unwrap();
        FieldDefn::new("name", OGRFieldType::OFTString).unwrap().add_to_layer(&layer).unwrap();
        let mut feat = Feature::new(layer.defn()).unwrap();
        feat.set_field_string(0, "신라 왕경 유적").unwrap();
        feat.set_geometry(Geometry::from_wkt("POINT(200000 550000)").unwrap()).unwrap();
        feat.create(&layer).unwrap();
    }
    let _ = std::fs::remove_file(cp949_shp.with_extension("cpg"));
    let cp949_src = SubmitSource { gpkg: cp949_shp.clone(), table: String::new(), title: "한글SHP".to_owned() };
    let orig_shp_bytes = std::fs::read(&cp949_shp).unwrap();
    assert!(export_layer_to_epsg5179_shp(&cp949_src, &cp949_shp, SubmitEncoding::Utf8, Some("CP949")).unwrap_err().0.contains("원본 파일"));
    assert!(export_layer_to_epsg5179_shp(&cp949_src, &dir.path().join("kor_cp949"), SubmitEncoding::Utf8, Some("CP949")).unwrap_err().0.contains("원본 파일"));
    assert_eq!(std::fs::read(&cp949_shp).unwrap(), orig_shp_bytes);

    let out_utf8 = dir.path().join("kor_5179.shp");
    assert_eq!(export_layer_to_epsg5179_shp(&cp949_src, &out_utf8, SubmitEncoding::Utf8, Some("CP949")).unwrap().1, 1);
    let mut got_names = Vec::new();
    read_shapefile(&out_utf8, "UTF-8", &["name"], &mut |row| { if let Some(Cell::Text(s)) = row.cells.first() { got_names.push(s.clone()); } true }).unwrap();
    assert_eq!(got_names, vec!["신라 왕경 유적".to_owned()]);

    let empty_gpkg = dir.path().join("empty_layer.gpkg");
    {
        let drv = DriverManager::get_driver_by_name("GPKG").unwrap();
        let mut ds = drv.create_vector_only(&empty_gpkg).unwrap();
        let srs = SpatialRef::from_epsg(5187).unwrap();
        let _ = ds.create_layer(LayerOptions { name: "empty_tbl", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPolygon, options: None }).unwrap();
    }
    let empty_src = SubmitSource { gpkg: empty_gpkg, table: "empty_tbl".to_owned(), title: "빈레이어".to_owned() };
    assert!(export_layer_to_epsg5179_shp(&empty_src, &dir.path().join("empty_out.shp"), SubmitEncoding::Utf8, None).unwrap_err().0.contains("도형이 없습니다"));
}

#[test]
fn fix1_flatten_2d_wkb_unknown_multipoint_shape_encoding_guard_and_case_fields() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("tempdir");

    // P1-7: RAII SHAPE_ENCODING guard preserves caller's prior thread-local value.
    gdal::config::set_thread_local_config_option("SHAPE_ENCODING", "CP949").unwrap();
    // P1-8 (memory) + P2 (case-insensitive DBF field dedup): 3D POINT Z + `Name`/`name` fields.
    let mem = MemoryLayerExport {
        title: "3D점".to_owned(),
        source_epsg: 5187,
        geom_type: MemoryGeomType::Point,
        fields: vec![field("fid", MemoryFieldKind::Integer64), field("Name", MemoryFieldKind::String), field("name", MemoryFieldKind::String)],
        features: vec![MemoryFeature {
            wkt: "POINT Z (219800 360100 55.5)".to_owned(),
            values: vec![MemoryValue::Int(1), MemoryValue::Text("A".to_owned()), MemoryValue::Text("B".to_owned())],
        }],
    };
    let mem_out = dir.path().join("z_and_case.shp");
    assert_eq!(export_memory_layer_to_epsg5179_shp(&mem, &mem_out, SubmitEncoding::Utf8).unwrap().1, 1);
    assert_eq!(gdal::config::get_thread_local_config_option("SHAPE_ENCODING", "MISSING").unwrap(), "CP949");
    gdal::config::clear_thread_local_config_option("SHAPE_ENCODING").unwrap();
    let ds = Dataset::open(&mem_out).unwrap();
    let layer = ds.layer(0).unwrap();
    let field_names: Vec<String> = layer.defn().fields().map(|f| f.name()).collect();
    assert_eq!(field_names, vec!["fid", "Name", "name2"], "case-insensitive dedup failed: {field_names:?}");
    assert_eq!(layer.defn().geom_fields().next().unwrap().field_type(), OGRwkbGeometryType::wkbPoint);

    // P1-8 (file): GPKG with wkbUnknown containing 3D POINT Z + MULTIPOINT Z resolves, flattens, promotes.
    let unk_gpkg = dir.path().join("unk.gpkg");
    {
        let drv = DriverManager::get_driver_by_name("GPKG").unwrap();
        let mut ds = drv.create_vector_only(&unk_gpkg).unwrap();
        let mut srs = SpatialRef::from_epsg(5186).unwrap();
        srs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
        let mut layer = ds.create_layer(LayerOptions { name: "mixed_pts", srs: Some(&srs), ty: OGRwkbGeometryType::wkbUnknown, options: None }).unwrap();
        layer.create_feature(Geometry::from_wkt("POINT Z (200000 550000 12.0)").unwrap()).unwrap();
        layer.create_feature(Geometry::from_wkt("MULTIPOINT Z ((200010 550010 13.0), (200020 550020 14.0))").unwrap()).unwrap();
    }
    let unk_src = SubmitSource { gpkg: unk_gpkg, table: "mixed_pts".to_owned(), title: "혼합점".to_owned() };
    let unk_out = dir.path().join("unk_5179.shp");
    assert_eq!(export_layer_to_epsg5179_shp(&unk_src, &unk_out, SubmitEncoding::Utf8, None).unwrap().1, 2);
    let out_ds = Dataset::open(&unk_out).unwrap();
    assert_eq!(out_ds.layer(0).unwrap().defn().geom_fields().next().unwrap().field_type(), OGRwkbGeometryType::wkbMultiPoint);
}

#[test]
fn fix2_shared_target_lock_cancel_before_phase1_and_empty_backup_flag() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("tempdir");
    let mem = MemoryLayerExport {
        title: "잠금시험".to_owned(),
        source_epsg: 5187,
        geom_type: MemoryGeomType::Point,
        fields: vec![field("fid", MemoryFieldKind::Integer64)],
        features: vec![MemoryFeature { wkt: "POINT(219800 360100)".to_owned(), values: vec![MemoryValue::Int(1)] }],
    };

    // R2-P1-1: Shared TargetLockGuard blocks concurrent writes to the same target across all export APIs.
    let out = dir.path().join("shared_lock.shp");
    std::fs::write(&out, b"KEEP").unwrap();
    {
        let _lock = crate::TargetLockGuard::acquire(&out).expect("acquire");
        assert!(crate::TargetLockGuard::acquire(&out).is_none());
        let err = export_memory_layer_to_epsg5179_shp(&mem, &out, SubmitEncoding::Utf8).expect_err("locked");
        assert!(err.0.contains("진행 중"), "{err}");
        assert_eq!(std::fs::read(&out).unwrap(), b"KEEP");
    }
    assert_eq!(export_memory_layer_to_epsg5179_shp(&mem, &out, SubmitEncoding::Utf8).unwrap().1, 1);

    // R2-P1-3: Cancel checked immediately before Phase 1 leaves existing sidecars completely untouched.
    let cancel = std::sync::atomic::AtomicBool::new(true);
    let keep_shp = dir.path().join("cancel_keep.shp");
    std::fs::write(&keep_shp, b"ORIG-CANCEL").unwrap();
    let err = crate::export_memory_layer_to_epsg5179_shp_cancellable(&mem, &keep_shp, SubmitEncoding::Utf8, Some(&cancel))
        .expect_err("cancelled");
    assert!(err.0.contains("취소"), "{err}");
    assert_eq!(std::fs::read(&keep_shp).unwrap(), b"ORIG-CANCEL");

    // R2-P1-3 + R2-P2-1(a): Direct replace_sidecars_inner checks cancel before Phase 1, and does NOT
    // set preserve_backup when backed_up is empty.
    let stage = dir.path().join("st");
    let backup = stage.join("backup");
    std::fs::create_dir_all(&backup).unwrap();
    let staged = stage.join("fresh.shp");
    for ext in ["shp", "shx", "dbf", "prj", "cpg"] { std::fs::write(staged.with_extension(ext), ext).unwrap(); }
    let fresh_target = dir.path().join("fresh.shp");
    let (ce, cpres) = super::super::submit_shp_convert::replace_sidecars_inner(
        &staged, &fresh_target, &backup, Some(&cancel), |a, b| std::fs::rename(a, b), |a, b| std::fs::rename(a, b),
    ).expect_err("cancel before phase 1");
    assert!(!cpres && ce.0.contains("취소") && !fresh_target.exists());
    let (_, pres_empty) = super::super::submit_shp_convert::replace_sidecars_inner(
        &staged, &fresh_target, &backup, None,
        |from, to| if to == fresh_target.with_extension("shx") { Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "fail")) } else { std::fs::rename(from, to) },
        |_, _| Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "unused")),
    ).expect_err("fresh placement fail");
    assert!(!pres_empty, "preserve_backup must be false when backed_up is empty");
}
