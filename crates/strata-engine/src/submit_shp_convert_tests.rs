//! Tests for single-layer EPSG:5179 PROJ conversion (`LayerOps::convertToShp5179`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use gdal::spatial_ref::{AxisMappingStrategy, SpatialRef};
use gdal::vector::{LayerAccess, LayerOptions, OGRwkbGeometryType};
use gdal::DriverManager;

use super::convert_layer_to_shp_5179;
use crate::{read_shapefile, Shapes, SubmitSource, Transformer};

fn gpkg_with_polygon(path: &std::path::Path, epsg: Option<u32>, ring: &[[f64; 2]]) -> SubmitSource {
    let driver = DriverManager::get_driver_by_name("GPKG").expect("GPKG");
    let mut ds = driver.create_vector_only(path).expect("create");
    let srs = epsg.map(|code| {
        let mut s = SpatialRef::from_epsg(code).expect("srs");
        s.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
        s
    });
    let mut layer = ds
        .create_layer(LayerOptions {
            name: "survey_area",
            srs: srs.as_ref(),
            ty: OGRwkbGeometryType::wkbPolygon,
            options: None,
        })
        .expect("layer");
    let coords: Vec<String> = ring.iter().map(|p| format!("{} {}", p[0], p[1])).collect();
    let wkt = format!("POLYGON(({}))", coords.join(","));
    layer
        .create_feature(gdal::vector::Geometry::from_wkt(&wkt).expect("wkt"))
        .expect("feature");
    SubmitSource {
        gpkg: path.to_path_buf(),
        table: "survey_area".to_owned(),
        title: "조사구역".to_owned(),
    }
}

#[test]
fn converts_5187_gpkg_layer_to_5179_matching_proj_within_1e_6_m() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("temp");
    // EPSG:5187 metres near Gyeongju (within EPSG:5187 area of use), clockwise exterior ring
    // per ESRI Shapefile specification so vertex order is preserved on round-trip.
    let ring = [
        [219_800.0, 360_100.0],
        [219_800.0, 360_200.0],
        [219_900.0, 360_200.0],
        [219_900.0, 360_100.0],
        [219_800.0, 360_100.0],
    ];
    let src = gpkg_with_polygon(&dir.path().join("site.gpkg"), Some(5187), &ring);
    // Omit `.shp` to test LayerOps.cpp:2446-2448 automatic suffix.
    let raw_out = dir.path().join("survey_5179");
    let (written, count) = convert_layer_to_shp_5179(&src, &raw_out).expect("convert");
    assert_eq!(written, dir.path().join("survey_5179.shp"));
    assert_eq!(count, 1);
    for ext in ["shp", "shx", "dbf", "prj", "cpg"] {
        assert!(written.with_extension(ext).is_file(), "missing .{ext}");
    }
    assert_eq!(
        std::fs::read_to_string(written.with_extension("cpg")).expect("cpg").trim(),
        "UTF-8"
    );

    // Verify exact coordinates against PROJ Transformer(5187 -> 5179); tolerance 1e-6 m (sub-micrometre).
    let tr = Transformer::new(5187, 5179).expect("proj");
    let expected: Vec<[f64; 2]> = ring.iter().map(|p| tr.transform(*p).expect("pt")).collect();
    let mut got_rings = Vec::new();
    read_shapefile(&written, "UTF-8", &[], &mut |row| {
        if let Shapes::Polygons(polys) = row.shapes {
            got_rings.extend(polys.into_iter().flatten());
        }
        false
    })
    .expect("read");
    assert_eq!(got_rings.len(), 1);
    assert_eq!(got_rings[0].len(), expected.len());
    for (g, e) in got_rings[0].iter().zip(&expected) {
        let err = (g[0] - e[0]).hypot(g[1] - e[1]);
        assert!(err < 1e-6, "PROJ mismatch: got={g:?} expected={e:?} err={err}");
    }
}

#[test]
fn converts_external_shapefile_in_5186_to_5179() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("temp");
    let in_shp = dir.path().join("input_5186.shp");
    {
        let driver = DriverManager::get_driver_by_name("ESRI Shapefile").expect("SHP");
        let mut ds = driver.create_vector_only(&in_shp).expect("create");
        let mut srs = SpatialRef::from_epsg(5186).expect("5186");
        srs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
        let mut layer = ds
            .create_layer(LayerOptions {
                name: "input_5186",
                srs: Some(&srs),
                ty: OGRwkbGeometryType::wkbLineString,
                options: Some(&["ENCODING=UTF-8"]),
            })
            .expect("layer");
        layer
            .create_feature(
                gdal::vector::Geometry::from_wkt("LINESTRING(200000 550000, 200100 550050)")
                    .expect("wkt"),
            )
            .expect("feature");
    }
    let src = SubmitSource {
        gpkg: in_shp,
        table: String::new(),
        title: "외부선".to_owned(),
    };
    let out = dir.path().join("out_5179.shp");
    let (written, count) = convert_layer_to_shp_5179(&src, &out).expect("convert");
    assert_eq!(written, out);
    assert_eq!(count, 1);

    let tr = Transformer::new(5186, 5179).expect("proj");
    let p0 = tr.transform([200_000.0, 550_000.0]).expect("p0");
    let p1 = tr.transform([200_100.0, 550_050.0]).expect("p1");
    let mut lines = Vec::new();
    read_shapefile(&written, "UTF-8", &[], &mut |row| {
        if let Shapes::Lines(ls) = row.shapes {
            lines.extend(ls);
        }
        false
    })
    .expect("read");
    assert_eq!(lines.len(), 1);
    assert!((lines[0][0][0] - p0[0]).hypot(lines[0][0][1] - p0[1]) < 1e-6);
    assert!((lines[0][1][0] - p1[0]).hypot(lines[0][1][1] - p1[1]) < 1e-6);
}

#[test]
fn refuses_layer_without_crs_and_keeps_existing_output_untouched() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("temp");
    let src = gpkg_with_polygon(
        &dir.path().join("nocrs.gpkg"),
        None,
        &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 0.0]],
    );
    let out = dir.path().join("keep.shp");
    std::fs::write(&out, b"original").expect("keep");
    let err = convert_layer_to_shp_5179(&src, &out).expect_err("no crs");
    assert!(err.0.contains("좌표계가 없어 EPSG:5179로 바꿀 수 없습니다"), "{err}");
    assert_eq!(std::fs::read(&out).expect("bytes"), b"original");
}

#[test]
fn rollback_preserves_original_sidecars_when_shx_target_is_a_directory() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("temp");
    let ring_a = [
        [219_800.0, 360_100.0],
        [219_800.0, 360_200.0],
        [219_900.0, 360_200.0],
        [219_900.0, 360_100.0],
        [219_800.0, 360_100.0],
    ];
    let ring_b = [
        [220_500.0, 360_500.0],
        [220_500.0, 360_600.0],
        [220_600.0, 360_600.0],
        [220_600.0, 360_500.0],
        [220_500.0, 360_500.0],
    ];
    let src_a = gpkg_with_polygon(&dir.path().join("a.gpkg"), Some(5187), &ring_a);
    let src_b = gpkg_with_polygon(&dir.path().join("b.gpkg"), Some(5187), &ring_b);
    let out = dir.path().join("existing_5179.shp");
    convert_layer_to_shp_5179(&src_a, &out).expect("initial dataset");

    // Snapshot original bytes of the file sidecars, then inject a deterministic failure at `.shx`.
    let orig_shp = std::fs::read(out.with_extension("shp")).expect("orig shp");
    let orig_dbf = std::fs::read(out.with_extension("dbf")).expect("orig dbf");
    let orig_prj = std::fs::read(out.with_extension("prj")).expect("orig prj");
    let orig_cpg = std::fs::read(out.with_extension("cpg")).expect("orig cpg");
    let shx_path = out.with_extension("shx");
    std::fs::remove_file(&shx_path).expect("remove shx");
    std::fs::create_dir(&shx_path).expect("dir at shx");

    let err = convert_layer_to_shp_5179(&src_b, &out).expect_err("must fail on shx directory");
    assert!(!err.0.is_empty());
    assert_eq!(std::fs::read(out.with_extension("shp")).expect("shp"), orig_shp, "shp must be rolled back");
    assert_eq!(std::fs::read(out.with_extension("dbf")).expect("dbf"), orig_dbf, "dbf must be preserved");
    assert_eq!(std::fs::read(out.with_extension("prj")).expect("prj"), orig_prj, "prj must be preserved");
    assert_eq!(std::fs::read(out.with_extension("cpg")).expect("cpg"), orig_cpg, "cpg must be preserved");
    assert!(shx_path.is_dir(), "shx obstacle remains untouched");
    let leftover_stage = std::fs::read_dir(dir.path()).expect("dir").any(|e| {
        e.expect("entry")
            .file_name()
            .to_string_lossy()
            .starts_with(".ka-hgis-5179-")
    });
    assert!(!leftover_stage, "staging directory must be cleaned up");
}

#[test]
fn rollback_restores_all_five_sidecars_when_shx_placement_fails() {
    let dir = tempfile::tempdir().expect("temp");
    let target = dir.path().join("dataset.shp");
    let stage = dir.path().join("stage");
    let backup = stage.join("backup");
    std::fs::create_dir_all(&backup).expect("dirs");
    let staged_shp = stage.join("dataset.shp");

    let exts = ["shp", "shx", "dbf", "prj", "cpg"];
    for ext in exts {
        std::fs::write(target.with_extension(ext), format!("orig-{ext}")).expect("orig");
        std::fs::write(staged_shp.with_extension(ext), format!("new-{ext}")).expect("new");
    }

    let err = super::replace_sidecars(&staged_shp, &target, &backup, |from, to| {
        if to == target.with_extension("shx") {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "injected shx placement failure",
            ))
        } else {
            std::fs::rename(from, to)
        }
    })
    .expect_err("must fail on shx placement");
    assert!(err.0.contains("확정하지 못했습니다"), "{err}");

    for ext in exts {
        assert_eq!(
            std::fs::read_to_string(target.with_extension(ext)).expect(ext),
            format!("orig-{ext}"),
            "sidecar .{ext} must be rolled back byte-for-byte"
        );
    }
}

#[test]
fn fix1_backup_preserved_aux_sidecars_path_key_reserved_names_and_custom_prj() {
    let _guard = super::super::tests::gdal_lock();
    let dir = tempfile::tempdir().expect("temp");

    // P0-5: UNC verbatim prefix stripped BEFORE `\\?\` prefix.
    if cfg!(windows) {
        assert_eq!(super::normalized_path_key(std::path::Path::new(r"\\?\UNC\Srv\Share\Sub\a.SHP")), r"\\srv\share\sub\a.shp");
        assert_eq!(super::normalized_path_key(std::path::Path::new(r"\\?\D:\Tmp\a.SHP")), r"d:\tmp\a.shp");
    }
    // P1-5: Windows reserved names and trailing spaces/dots rejected cleanly.
    for bad in ["CON.shp", "NUL", "COM1.shp", "LPT9.a.shp", "name .shp", "name."] {
        assert!(!super::prepare_target(&dir.path().join(bad)).expect_err(bad).0.is_empty(), "{bad}");
    }
    // P1-4: Uppercase `.SHP` normalized to lowercase `.shp`.
    let (norm, _, _) = super::prepare_target(&dir.path().join("UPPER.SHP")).expect("upper");
    assert_eq!(norm.extension().and_then(|e| e.to_str()), Some("shp"));

    // P0-2 + P1-4: Aux sidecars (.qix, .shp.xml) backed up and preserved when rollback fails.
    let target = dir.path().join("aux_ds.shp");
    let mut stage = super::StageDir::create_in(dir.path()).expect("stage");
    let backup = stage.dir.join("backup");
    std::fs::create_dir(&backup).expect("backup");
    let staged_shp = stage.dir.join("aux_ds.shp");
    for ext in ["shp", "shx", "dbf", "prj", "cpg"] {
        std::fs::write(target.with_extension(ext), format!("orig-{ext}")).unwrap();
        std::fs::write(staged_shp.with_extension(ext), format!("new-{ext}")).unwrap();
    }
    for aux in ["qix", "shp.xml"] { std::fs::write(target.with_extension(aux), format!("aux-{aux}")).unwrap(); }
    let (err, preserve) = super::replace_sidecars_inner(
        &staged_shp, &target, &backup, None,
        |from, to| if to == target.with_extension("shx") { Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "place fail")) } else { std::fs::rename(from, to) },
        |_bak, _orig| Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "restore fail")),
    )
    .expect_err("must fail with rollback error");
    assert!(preserve && err.0.contains(&backup.display().to_string()), "backup path missing: {err}");
    stage.preserve_backup = preserve;
    drop(stage);
    assert!(backup.join("bak.shp").is_file() && backup.join("bak.qix").is_file() && backup.join("bak.shp.xml").is_file());

    // P1-9: Non-KNOWN_EPSG valid projected ESRI `.prj` returns true; missing `.prj` returns false.
    let custom_shp = dir.path().join("utm50.shp");
    {
        let drv = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap();
        let mut ds = drv.create_vector_only(&custom_shp).unwrap();
        let srs = SpatialRef::from_epsg(32650).unwrap();
        srs.morph_to_esri().unwrap();
        let mut layer = ds.create_layer(LayerOptions { name: "utm50", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPoint, options: None }).unwrap();
        layer.create_feature(gdal::vector::Geometry::from_wkt("POINT(500000 4000000)").unwrap()).unwrap();
    }
    assert!(super::shapefile_has_valid_srs(&custom_shp), "valid non-KNOWN_EPSG .prj must pass");
    std::fs::remove_file(custom_shp.with_extension("prj")).unwrap();
    assert!(!super::shapefile_has_valid_srs(&custom_shp), "missing .prj must fail");
}
