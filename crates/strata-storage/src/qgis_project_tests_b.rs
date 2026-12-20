//! Security and edge-case regression tests for S3-8-FIX1.
//! C++ refs: `target/cpp-ref/src/app/MainWindowSession.cpp:323-325`.

use std::io::{Cursor, Write};

use rusqlite::Connection;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

use super::{
    extract_qgs_from_zip_bytes, parse_workspace_snapshot, read_gpkg_layer_styles,
    read_workspace_xml_strict, read_workspace_xml_with_fallback, MAX_STYLE_QML_BYTES,
    MAX_UNCOMPRESSED_QGS_BYTES,
};

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        w.start_file(*name, opts).expect("start");
        w.write_all(data).expect("write");
    }
    w.finish().expect("finish").into_inner()
}

fn build_raw_zip_with_entries(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, data) in entries {
        let off = out.len() as u32;
        let len = data.len() as u32;
        let nlen = name.len() as u16;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);

        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&nlen.to_le_bytes());
        cd.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        cd.extend_from_slice(&off.to_le_bytes());
        cd.extend_from_slice(name);
    }
    let cd_off = out.len() as u32;
    let cd_size = cd.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

fn build_zip64_fake_count_archive(fake_entries: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let eocd64_off = out.len() as u64;
    out.extend_from_slice(b"PK\x06\x06");
    out.extend_from_slice(&44_u64.to_le_bytes());
    out.extend_from_slice(&45_u16.to_le_bytes());
    out.extend_from_slice(&45_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&fake_entries.to_le_bytes());
    out.extend_from_slice(&fake_entries.to_le_bytes());
    out.extend_from_slice(&0_u64.to_le_bytes());
    out.extend_from_slice(&0_u64.to_le_bytes());
    out.extend_from_slice(b"PK\x06\x07");
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&eocd64_off.to_le_bytes());
    out.extend_from_slice(&1_u32.to_le_bytes());
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
    out.extend_from_slice(&0xFFFF_FFFF_u32.to_le_bytes());
    out.extend_from_slice(&0xFFFF_FFFF_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

#[test]
fn p0_1_xml_errors_are_static_and_never_leak_datasource_secrets() {
    for bad_ds in [
        b"<qgis><projectlayers><maplayer><datasource>https://example.invalid/?a=1&key=SECRET_TOKEN_XYZ</datasource></maplayer></projectlayers></qgis>".as_slice(),
        b"<qgis><projectlayers><maplayer><datasource>https://example.invalid/?a=1&key=SECRET_TOKEN_XYZ;</datasource></maplayer></projectlayers></qgis>".as_slice(),
    ] {
        let err = parse_workspace_snapshot(bad_ds).expect_err("unescaped &key must fail");
        assert!(err.is_ascii() && !err.contains("SECRET_TOKEN_XYZ"), "leaked secret: {err}");
    }

    let bad_tag = b"<qgis><SECRET_TOKEN_XYZ></WRONG_TOKEN></qgis>";
    let err2 = parse_workspace_snapshot(bad_tag).expect_err("mismatched tag must fail");
    assert!(
        err2.is_ascii() && !err2.contains("SECRET_TOKEN_XYZ") && !err2.contains("WRONG_TOKEN"),
        "leaked tag: {err2}"
    );

    let bad_attr = b"<qgis><Layouts><Layout name=\"a&SECRET_TOKEN_XYZ;\"/></Layouts></qgis>";
    let err3 = parse_workspace_snapshot(bad_attr).expect_err("bad entity in attr must fail");
    assert!(err3.is_ascii() && !err3.contains("SECRET_TOKEN_XYZ"), "leaked attr: {err3}");
}

#[test]
fn p0_2_zip64_fake_count_duplicate_names_unsafe_paths_and_qgz_size_cap() {
    let fake64 = build_zip64_fake_count_archive(10_000_000);
    let err64 = extract_qgs_from_zip_bytes(&fake64, None).expect_err("zip64 fake count");
    assert!(err64.contains("too many entries"), "expected prescan entries err, got: {err64}");

    let dup = build_raw_zip_with_entries(&[(b"survey.qgs", b"<qgis/>"), (b"survey.qgs", b"<qgis/>")]);
    let err_dup = extract_qgs_from_zip_bytes(&dup, Some("survey")).expect_err("dup entry");
    assert!(err_dup.contains("duplicate"), "expected duplicate entry err, got: {err_dup}");

    for bad_name in [
        b"sub/survey.qgs".as_slice(),
        b"../survey.qgs",
        b".qgs",
        b"a..b.qgs",
        b"survey\0.qgs",
    ] {
        let z = build_raw_zip_with_entries(&[(bad_name, b"<qgis/>")]);
        assert!(extract_qgs_from_zip_bytes(&z, None).is_err(), "expected err for {bad_name:?}");
    }
    let dot_slash = build_zip(&[("./survey.qgs", b"<qgis/>")]);
    assert_eq!(extract_qgs_from_zip_bytes(&dot_slash, Some("survey")).expect("./ ok"), b"<qgis/>");
    let dot_back = build_zip(&[(".\\survey.qgs", b"<qgis/>")]);
    assert_eq!(extract_qgs_from_zip_bytes(&dot_back, Some("survey")).expect(".\\ ok"), b"<qgis/>");

    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = dir.path().join("bigqgz.gpkg");
    Connection::open(&gpkg).expect("gpkg").execute_batch("CREATE TABLE d(id INT);").expect("d");
    std::fs::File::create(dir.path().join("bigqgz.qgz"))
        .expect("qgz")
        .set_len(72 * 1024 * 1024 + 1)
        .expect("set_len");
    let err_big = read_workspace_xml_strict(&gpkg).expect_err("oversized qgz");
    assert!(err_big.contains("exceeds"), "expected size cap err, got: {err_big}");
}

#[test]
fn p0_3_layer_styles_caps_meta_rows_total_bytes_and_nonfinite_default() {
    let dir = tempfile::tempdir().expect("tempdir");

    let meta_db = dir.path().join("meta.gpkg");
    {
        let conn = Connection::open(&meta_db).expect("open");
        conn.execute_batch("CREATE TABLE layer_styles(f_table_name TEXT, styleName TEXT, styleQML TEXT, useAsDefault);")
            .expect("ddl");
        conn.execute(
            "INSERT INTO layer_styles VALUES (?1, 's', '<qgis/>', 1)",
            ["a".repeat(4097)],
        )
        .expect("ins");
    }
    assert!(read_gpkg_layer_styles(&meta_db).expect_err("meta > 4 KiB").contains("exceeds"));

    let rows_db = dir.path().join("rows.gpkg");
    {
        let conn = Connection::open(&rows_db).expect("open");
        conn.execute_batch("CREATE TABLE layer_styles(f_table_name TEXT, styleName TEXT, styleQML TEXT, useAsDefault);")
            .expect("ddl");
        for i in 0..513 {
            conn.execute("INSERT INTO layer_styles VALUES (?1, 's', '<qgis/>', 0)", [format!("t{i}")])
                .expect("ins");
        }
    }
    assert!(read_gpkg_layer_styles(&rows_db).expect_err("513 rows").contains("row count"));

    let total_db = dir.path().join("total.gpkg");
    {
        let conn = Connection::open(&total_db).expect("open");
        conn.execute_batch("CREATE TABLE layer_styles(f_table_name TEXT, styleName TEXT, styleQML TEXT, useAsDefault);")
            .expect("ddl");
        let big_4m = "x".repeat(MAX_STYLE_QML_BYTES);
        for i in 0..9 {
            conn.execute("INSERT INTO layer_styles VALUES (?1, 's', ?2, 0)", rusqlite::params![format!("t{i}"), &big_4m])
                .expect("ins");
        }
    }
    assert!(read_gpkg_layer_styles(&total_db).expect_err("36 MiB > 32 MiB").contains("total size"));

    let inf_db = dir.path().join("inf.gpkg");
    {
        let conn = Connection::open(&inf_db).expect("open");
        conn.execute_batch("CREATE TABLE layer_styles(f_table_name TEXT, styleName TEXT, styleQML TEXT, useAsDefault);")
            .expect("ddl");
        conn.execute("INSERT INTO layer_styles VALUES ('t', 's', '<qgis/>', 9e999)", []).expect("ins inf");
    }
    let rows = read_gpkg_layer_styles(&inf_db).expect("read inf");
    assert!(!rows[0].use_as_default, "non-finite Real must not become true");
    assert!(!super::io_helpers::value_to_bool(rusqlite::types::ValueRef::Real(f64::NAN)));
}

#[test]
fn p0_4_xml_attribute_bomb_rejected() {
    let mut xml = String::from("<qgis");
    for i in 0..513 {
        xml.push_str(&format!(" a{i}=\"1\""));
    }
    xml.push_str("/>");
    let err = parse_workspace_snapshot(xml.as_bytes()).expect_err("513 attrs");
    assert!(err.contains("too many attributes"), "expected attr cap err, got: {err}");
}

#[test]
fn p1_3_duplicate_survey_rows_rejected() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = dir.path().join("dup_rows.gpkg");
    let z = build_zip(&[("survey.qgs", b"<qgis/>")]);
    {
        let conn = Connection::open(&gpkg).expect("open");
        conn.execute_batch("CREATE TABLE qgis_projects(name TEXT, metadata BLOB, content BLOB);")
            .expect("ddl");
        conn.execute("INSERT INTO qgis_projects VALUES ('survey', X'', ?1)", [&z]).expect("ins 1");
        conn.execute("INSERT INTO qgis_projects VALUES ('survey', X'', ?1)", [&z]).expect("ins 2");
    }
    let err = read_workspace_xml_strict(&gpkg).expect_err("duplicate survey rows");
    assert!(err.contains("duplicate"), "expected duplicate row err, got: {err}");
}

#[test]
fn p1_4_xml_strict_root_depth_layout_tree_and_multiplicative_opacity() {
    assert!(parse_workspace_snapshot(b"<svg/>").is_err(), "non-<qgis> root must fail");
    assert!(parse_workspace_snapshot(b"<qgis/><!DOCTYPE qgis>").is_err(), "doctype after root must fail");

    let mut deep_empty = String::from("<qgis>");
    for _ in 0..255 {
        deep_empty.push_str("<a>");
    }
    deep_empty.push_str("<leaf/>");
    for _ in 0..255 {
        deep_empty.push_str("</a>");
    }
    deep_empty.push_str("</qgis>");
    assert!(parse_workspace_snapshot(deep_empty.as_bytes()).is_err(), "empty tag at max depth must fail");

    let oversized = vec![b' '; (MAX_UNCOMPRESSED_QGS_BYTES as usize) + 1];
    assert!(parse_workspace_snapshot(&oversized).expect_err(">64 MiB").contains("exceeds"));

    let nested_layout = b"<qgis><wrapper><Layouts><Layout name=\"user_sheet\"><LayoutItem type=\"65639\"/></Layout></Layouts></wrapper></qgis>";
    let s1 = parse_workspace_snapshot(nested_layout).expect("ok");
    assert!(!s1.has_user_sheet_layout && !s1.user_sheet_has_map);

    let nested_item = b"<qgis><Layouts><Layout name=\"user_sheet\"><PageCollection><LayoutItem type=\"65639\"/></PageCollection></Layout></Layouts></qgis>";
    let s2 = parse_workspace_snapshot(nested_item).expect("ok");
    assert!(s2.has_user_sheet_layout && !s2.user_sheet_has_map);

    let tree_and_op = concat!(
        "<qgis><projectlayers><maplayer type=\"raster\"><id>r1</id><layername>DEM</layername>",
        "<provider>gdal</provider><layerOpacity>0.5</layerOpacity>",
        "<pipe><rasterrenderer opacity=\"0.4\"/></pipe></maplayer></projectlayers>",
        "<layer-tree-group checked=\"Qt::Unchecked\">",
        "<layer-tree-layer id=\"r1\" checked=\"Qt::Checked\"/>",
        "<customproperties><layer-tree-layer id=\"r1\" checked=\"Qt::Unchecked\"/></customproperties>",
        "</layer-tree-group></qgis>"
    );
    let s3 = parse_workspace_snapshot(tree_and_op.as_bytes()).expect("ok");
    assert!(s3.layers[0].visible, "root group checked=Unchecked & customproperties must be ignored");
    assert!((s3.layers[0].opacity - 0.2).abs() < 1e-6, "got {}", s3.layers[0].opacity);
}

#[test]
fn p1_5_corrupt_companion_qgz_does_not_fallback_to_qgs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = dir.path().join("strict_comp.gpkg");
    Connection::open(&gpkg).expect("gpkg").execute_batch("CREATE TABLE d(id INT);").expect("d");
    std::fs::write(dir.path().join("strict_comp.qgz"), b"corrupt zip").expect("bad qgz");
    std::fs::write(dir.path().join("strict_comp.qgs"), b"<qgis/>").expect("valid qgs");
    assert!(read_workspace_xml_with_fallback(&gpkg).is_err(), "corrupt .qgz must not fall back to .qgs");
}
