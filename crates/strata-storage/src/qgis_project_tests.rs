//! TDD tests for bounded QGIS workspace and `layer_styles` reader (`ORDER.yaml` S3-8).
//! C++ refs: `target/cpp-ref/src/app/MainWindowSession.cpp:284-325`,
//! `target/cpp-ref/src/core/SurveyStorage.cpp:345-370`,
//! `target/cpp-ref/src/core/LayerOps.cpp:1763-1793`.

use std::io::{Cursor, Write};
use std::path::Path;

use rusqlite::Connection;
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

use super::{
    extract_qgs_from_zip_bytes, parse_workspace_snapshot, read_gpkg_layer_styles,
    read_workspace_xml_strict, read_workspace_xml_with_fallback, GpkgLayerStyle, WorkspaceOrigin,
    MAX_STYLE_QML_BYTES, MAX_UNCOMPRESSED_QGS_BYTES, MAX_ZIP_ENTRIES,
};

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        w.start_file(*name, opts).expect("start zip entry");
        w.write_all(data).expect("write zip entry");
    }
    w.finish().expect("finish zip").into_inner()
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn minimal_qgs(epsg: u32, layouts_inner: &str) -> String {
    format!(
        "<qgis version=\"3.40.0\" projectname=\"survey\">\
         <projectCrs><spatialrefsys><authid>EPSG:{epsg}</authid></spatialrefsys></projectCrs>\
         <Layouts>{layouts_inner}</Layouts></qgis>"
    )
}

fn create_dummy_gpkg(path: &Path) {
    let conn = Connection::open(path).expect("create gpkg");
    conn.execute_batch("CREATE TABLE dummy(id INTEGER PRIMARY KEY);").expect("dummy");
}

fn create_embedded_gpkg(path: &Path, sql_text: Option<&str>, raw_blob: Option<&[u8]>, wal: bool) {
    let conn = Connection::open(path).expect("create embedded gpkg");
    if wal {
        conn.pragma_update(None, "journal_mode", "WAL").expect("set WAL");
    }
    conn.execute_batch("CREATE TABLE qgis_projects(name TEXT PRIMARY KEY, metadata BLOB, content BLOB);")
        .expect("create qgis_projects");
    if let Some(t) = sql_text {
        conn.execute("INSERT INTO qgis_projects(name, metadata, content) VALUES ('survey', '{}', ?1)", [t])
            .expect("insert text");
    } else if let Some(b) = raw_blob {
        conn.execute("INSERT INTO qgis_projects(name, metadata, content) VALUES ('survey', X'', ?1)", [b])
            .expect("insert blob");
    }
}

fn assert_ascii_err<T: std::fmt::Debug>(res: Result<T, String>) -> String {
    let msg = res.expect_err("expected Err");
    assert!(!msg.trim().is_empty() && msg.is_ascii(), "expected ASCII English error, got: {msg}");
    msg
}

#[test]
fn embedded_hex_text_and_raw_blob_load_with_sha256_and_no_sidecars() {
    let dir = tempfile::tempdir().expect("tempdir");
    let xml = minimal_qgs(5187, "");
    let z_plain = build_zip(&[("survey.qgs", xml.as_bytes())]);
    let z_bom = build_zip(&[("survey.qgs", format!("\u{FEFF}{xml}").as_bytes())]);

    let gpkg_hex = dir.path().join("wal_hex.gpkg");
    create_embedded_gpkg(&gpkg_hex, Some(&hex_encode(&z_bom)), None, true);
    let before = std::fs::read(&gpkg_hex).expect("read before");
    let ws = read_workspace_xml_strict(&gpkg_hex).expect("strict ok").expect("some ws");
    assert_eq!(ws.source, WorkspaceOrigin::Embedded);
    assert_eq!(ws.xml_bytes, xml.as_bytes());
    assert_eq!(ws.base_sha256, sha256_hex(xml.as_bytes()));
    assert_eq!(ws.base_sha256.len(), 64);
    assert!(ws.fallback_warning.is_none());
    assert_eq!(std::fs::read(&gpkg_hex).expect("read after"), before);
    assert!(!dir.path().join("wal_hex.gpkg-wal").exists());
    assert!(!dir.path().join("wal_hex.gpkg-shm").exists());

    let gpkg_blob = dir.path().join("raw_blob.gpkg");
    create_embedded_gpkg(&gpkg_blob, None, Some(&z_plain), false);
    let ws_blob = read_workspace_xml_strict(&gpkg_blob).expect("blob ok").expect("some blob");
    assert_eq!((ws_blob.source, ws_blob.base_sha256), (WorkspaceOrigin::Embedded, ws.base_sha256.clone()));

    let gpkg_hb = dir.path().join("hex_blob.gpkg");
    create_embedded_gpkg(&gpkg_hb, None, Some(hex_encode(&z_plain).to_ascii_uppercase().as_bytes()), false);
    let ws_hb = read_workspace_xml_strict(&gpkg_hb).expect("hex blob ok").expect("some");
    assert_eq!(ws_hb.base_sha256, ws.base_sha256);
}

#[test]
fn companion_qgz_and_qgs_precedence_and_stem_matching() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = dir.path().join("site.2026.gpkg");
    create_dummy_gpkg(&gpkg);
    assert_eq!(read_workspace_xml_strict(&gpkg).expect("absent ok"), None);

    let xml_qgs = minimal_qgs(5186, "");
    std::fs::write(dir.path().join("site.2026.qgs"), &xml_qgs).expect("write qgs");
    let ws_qgs = read_workspace_xml_strict(&gpkg).expect("qgs ok").expect("some qgs");
    assert_eq!(ws_qgs.source, WorkspaceOrigin::CompanionQgs);
    assert_eq!(ws_qgs.base_sha256, sha256_hex(xml_qgs.as_bytes()));

    let xml_qgz = minimal_qgs(5187, "<Layout name=\"user_sheet\"/>");
    let multi = build_zip(&[("other.qgs", b"<qgis/>"), ("site.2026.qgs", xml_qgz.as_bytes())]);
    std::fs::write(dir.path().join("site.2026.qgz"), &multi).expect("write qgz");
    let ws_qgz = read_workspace_xml_strict(&gpkg).expect("qgz ok").expect("some qgz");
    assert_eq!((ws_qgz.source, ws_qgz.xml_bytes.as_slice()), (WorkspaceOrigin::CompanionQgz, xml_qgz.as_bytes()));

    let unique = build_zip(&[("a1b2c3.qgs", xml_qgz.as_bytes())]);
    assert_eq!(extract_qgs_from_zip_bytes(&unique, Some("site.2026")).expect("unique"), xml_qgz.as_bytes());
    assert!(assert_ascii_err(extract_qgs_from_zip_bytes(
        &build_zip(&[("a.qgs", b"<qgis/>"), ("b.qgs", b"<qgis/>")]),
        Some("site.2026"),
    ))
    .contains("multiple"));
    assert!(assert_ascii_err(extract_qgs_from_zip_bytes(&build_zip(&[("s.db", b"x")]), None)).contains("no .qgs"));

    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for i in 0..=MAX_ZIP_ENTRIES {
        w.start_file(format!("e{i}.txt"), opts).expect("start");
    }
    assert!(assert_ascii_err(extract_qgs_from_zip_bytes(&w.finish().expect("fin").into_inner(), None)).contains("entries"));
}

#[test]
fn zip_bomb_and_oversized_qgs_rejected_without_oom() {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    w.start_file("survey.qgs", opts).expect("start bomb");
    let chunk = vec![b' '; 64 * 1024];
    for _ in 0..=((MAX_UNCOMPRESSED_QGS_BYTES as usize) / chunk.len()) {
        w.write_all(&chunk).expect("write bomb chunk");
    }
    let bomb_zip = w.finish().expect("finish bomb").into_inner();
    assert!(bomb_zip.len() < 256 * 1024, "deflated bomb should stay compact");
    assert!(assert_ascii_err(extract_qgs_from_zip_bytes(&bomb_zip, Some("survey"))).contains("exceeds"));

    // Spoof uncompressed_size=100 in local & central headers so Read::take() catches real inflation.
    let mut spoofed = bomb_zip;
    spoofed[22..26].copy_from_slice(&100_u32.to_le_bytes());
    let cd = spoofed.windows(4).rposition(|win| win == b"PK\x01\x02").expect("cd header");
    spoofed[cd + 24..cd + 28].copy_from_slice(&100_u32.to_le_bytes());
    assert_eq!(zip::ZipArchive::new(Cursor::new(&spoofed)).expect("zip").by_index(0).expect("e").size(), 100);
    assert!(assert_ascii_err(extract_qgs_from_zip_bytes(&spoofed, Some("survey"))).contains("exceeds"));

    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = dir.path().join("huge.gpkg");
    create_dummy_gpkg(&gpkg);
    std::fs::File::create(dir.path().join("huge.qgs"))
        .expect("create")
        .set_len(MAX_UNCOMPRESSED_QGS_BYTES + 1)
        .expect("set_len");
    assert!(assert_ascii_err(read_workspace_xml_strict(&gpkg)).contains("exceeds"));
}

#[test]
fn corrupt_embedded_strict_fails_closed_while_fallback_uses_companion() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gpkg = dir.path().join("fb.gpkg");
    let qgz = dir.path().join("fb.qgz");
    let qgs = dir.path().join("fb.qgs");
    let xml_qgz = minimal_qgs(5187, "");
    let xml_qgs = minimal_qgs(5186, "");

    create_embedded_gpkg(&gpkg, Some("not-valid-hex"), None, false);
    std::fs::write(&qgz, build_zip(&[("fb.qgs", xml_qgz.as_bytes())])).expect("write qgz");
    assert_ascii_err(read_workspace_xml_strict(&gpkg));
    let fb_qgz = read_workspace_xml_with_fallback(&gpkg).expect("fallback qgz").expect("some");
    assert_eq!((fb_qgz.source, fb_qgz.xml_bytes.as_slice()), (WorkspaceOrigin::CompanionQgz, xml_qgz.as_bytes()));
    assert!(fb_qgz.fallback_warning.as_deref().is_some_and(|w| !w.is_empty() && w.is_ascii()));

    let bad_xml_zip = build_zip(&[("survey.qgs", b"<qgis><Layouts>")]);
    Connection::open(&gpkg)
        .expect("reopen")
        .execute("UPDATE qgis_projects SET content = ?1 WHERE name = 'survey'", [hex_encode(&bad_xml_zip)])
        .expect("update corrupt xml");
    // Corrupt embedded + corrupt .qgz fails closed (C++ MainWindowSession.cpp:323-325 does not fall back to .qgs).
    std::fs::write(&qgz, b"corrupt zip bytes").expect("write bad qgz");
    std::fs::write(&qgs, &xml_qgs).expect("write valid qgs");
    assert_ascii_err(read_workspace_xml_strict(&gpkg));
    assert_ascii_err(read_workspace_xml_with_fallback(&gpkg));

    // Corrupt embedded + absent .qgz + valid .qgs falls back cleanly to companion .qgs.
    std::fs::remove_file(&qgz).expect("rm qgz");
    let fb_qgs = read_workspace_xml_with_fallback(&gpkg).expect("fallback qgs").expect("some");
    assert_eq!((fb_qgs.source, fb_qgs.xml_bytes.as_slice()), (WorkspaceOrigin::CompanionQgs, xml_qgs.as_bytes()));
    assert_eq!(fb_qgs.snapshot.project_epsg, Some(5186));
    assert!(fb_qgs.fallback_warning.is_some());

    std::fs::remove_file(&qgs).expect("rm qgs");
    assert_ascii_err(read_workspace_xml_with_fallback(&gpkg));
}

#[test]
fn parse_workspace_snapshot_extracts_crs_layers_visibility_opacity_and_user_sheet() {
    let xml = concat!(
        "<!DOCTYPE qgis PUBLIC 'http://mrcc.com/qgis.dtd' 'SYSTEM'>\n<qgis version=\"3.40.0\">",
        "<projectCrs><spatialrefsys><authid>EPSG:5186</authid></spatialrefsys></projectCrs>",
        "<projectlayers>",
        "<maplayer type=\"vector\"><id>area_1</id><datasource>./survey.gpkg|layername=survey_area</datasource>",
        "<layername>조사구역</layername><srs><spatialrefsys><authid>EPSG:5186</authid></spatialrefsys></srs>",
        "<provider>ogr</provider><layerOpacity>0.65</layerOpacity></maplayer>",
        "<maplayer type=\"vector\"><id>hidden_2</id><datasource>/missing/external/parcel.shp</datasource>",
        "<layername>지적도</layername><provider>ogr</provider></maplayer>",
        "<maplayer type=\"raster\"><id>ext_wms_3</id>",
        "<datasource>type=xyz&amp;url=https://offline.invalid/{z}/{x}/{y}.png</datasource>",
        "<layername>배경영상</layername><srs><spatialrefsys><authid>EPSG:3857</authid></spatialrefsys></srs>",
        "<provider>wms</provider><pipe><rasterrenderer opacity=\"0.4\" type=\"singlebandcolordata\"/></pipe></maplayer>",
        "</projectlayers>",
        "<layer-tree-group><layer-tree-group name=\"조사 데이터\" checked=\"Qt::Checked\">",
        "<layer-tree-layer id=\"area_1\" name=\"조사구역\" checked=\"Qt::Checked\"/>",
        "<layer-tree-layer id=\"hidden_2\" name=\"지적도\" checked=\"Qt::Unchecked\"/></layer-tree-group>",
        "<layer-tree-group name=\"숨긴 그룹\" checked=\"Qt::Unchecked\">",
        "<layer-tree-layer id=\"ext_wms_3\" name=\"배경영상\" checked=\"Qt::Checked\"/></layer-tree-group>",
        "</layer-tree-group>",
        "<Layouts><Layout name=\"user_sheet\"><LayoutItem id=\"ka_map\" type=\"65639\"/>",
        "<LayoutItem id=\"leg\" type=\"65642\"><layer-tree-group><layer-tree-layer id=\"area_1\" checked=\"Qt::Unchecked\"/></layer-tree-group></LayoutItem>",
        "</Layout></Layouts></qgis>"
    );
    let snap = parse_workspace_snapshot(xml.as_bytes()).expect("parse snapshot");
    assert_eq!((snap.project_epsg, snap.has_user_sheet_layout, snap.user_sheet_has_map), (Some(5186), true, true));
    assert_eq!(snap.layers.len(), 3);
    assert_eq!((snap.layers[0].id.as_str(), snap.layers[0].name.as_str(), snap.layers[0].provider.as_str(), snap.layers[0].visible), ("area_1", "조사구역", "ogr", true));
    assert!((snap.layers[0].opacity - 0.65).abs() < 1e-6);
    assert_eq!(snap.layers[0].srs_authid.as_deref(), Some("EPSG:5186"));
    assert_eq!((snap.layers[1].source.as_str(), snap.layers[1].visible), ("/missing/external/parcel.shp", false));
    assert!((snap.layers[1].opacity - 1.0).abs() < 1e-6);
    assert_eq!((snap.layers[2].source.as_str(), snap.layers[2].provider.as_str(), snap.layers[2].visible), ("type=xyz&url=https://offline.invalid/{z}/{x}/{y}.png", "wms", false));
    assert!((snap.layers[2].opacity - 0.4).abs() < 1e-6);
    assert_eq!(snap.layers[2].srs_authid.as_deref(), Some("EPSG:3857"));

    let s2 = parse_workspace_snapshot(
        b"<qgis><projectCrs><spatialrefsys><authid>USER:100001</authid></spatialrefsys></projectCrs><Layouts><Layout name=\"user_sheet\"/></Layouts></qgis>",
    )
    .expect("parse non-epsg");
    assert_eq!((s2.project_epsg, s2.has_user_sheet_layout, s2.user_sheet_has_map), (None, true, false));
}

#[test]
fn read_gpkg_layer_styles_reads_table_and_enforces_4mib_cap() {
    let dir = tempfile::tempdir().expect("tempdir");
    let no_table = dir.path().join("no_styles.gpkg");
    create_dummy_gpkg(&no_table);
    assert_eq!(read_gpkg_layer_styles(&no_table).expect("no table ok"), Vec::new());

    let styled = dir.path().join("styled.gpkg");
    {
        let conn = Connection::open(&styled).expect("open styled");
        conn.pragma_update(None, "journal_mode", "WAL").expect("WAL");
        conn.execute_batch(
            "CREATE TABLE layer_styles(id INTEGER PRIMARY KEY AUTOINCREMENT, f_table_name TEXT, styleName TEXT, styleQML TEXT, useAsDefault BOOLEAN);",
        )
        .expect("create layer_styles");
        conn.execute("INSERT INTO layer_styles(f_table_name, styleName, styleQML, useAsDefault) VALUES ('survey_area','ka_hgis','<qgis><renderer-v2/></qgis>',1)", []).expect("ins 1");
        conn.execute("INSERT INTO layer_styles(f_table_name, styleName, styleQML, useAsDefault) VALUES ('feature_poly','보조스타일','<qgis/>','true')", []).expect("ins 2");
        conn.execute("INSERT INTO layer_styles(f_table_name, styleName, styleQML, useAsDefault) VALUES ('trial_trench','alt','<qgis/>',0)", []).expect("ins 3");
    }
    assert_eq!(
        read_gpkg_layer_styles(&styled).expect("read styles"),
        vec![
            GpkgLayerStyle { table_name: "survey_area".into(), style_name: "ka_hgis".into(), use_as_default: true, style_qml: "<qgis><renderer-v2/></qgis>".into() },
            GpkgLayerStyle { table_name: "feature_poly".into(), style_name: "보조스타일".into(), use_as_default: true, style_qml: "<qgis/>".into() },
            GpkgLayerStyle { table_name: "trial_trench".into(), style_name: "alt".into(), use_as_default: false, style_qml: "<qgis/>".into() },
        ]
    );
    assert!(!dir.path().join("styled.gpkg-wal").exists() && !dir.path().join("styled.gpkg-shm").exists());

    let huge_qml = "a".repeat(MAX_STYLE_QML_BYTES + 1);
    Connection::open(&styled)
        .expect("reopen")
        .execute("INSERT INTO layer_styles(f_table_name, styleName, styleQML, useAsDefault) VALUES ('x','big',?1,1)", [&huge_qml])
        .expect("insert huge style");
    assert!(assert_ascii_err(read_gpkg_layer_styles(&styled)).contains("exceeds"));
}
