//! Tests for DXF CAD import (`KaCadImport.cpp`, `KaCadImportNotice.cpp:40-68`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use strata_engine::Transformer;
use strata_types::crs::WorkCrs;

use crate::app_state::StrataAppState;
use crate::cad_crs_notice::CadNoticeKind;

fn survey(dir: &std::path::Path) -> StrataAppState {
    let path = dir.join("현장.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&path, WorkCrs::Epsg5187).unwrap();
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("현장", &path, WorkCrs::Epsg5187);
    app
}

fn sample_dxf_5186() -> String {
    let groups: &[(&str, &str)] = &[
        ("0", "SECTION"),
        ("2", "HEADER"),
        ("9", "$ACADVER"),
        ("1", "AC1021"),
        ("9", "$DWGCODEPAGE"),
        ("3", "UTF-8"),
        ("0", "ENDSEC"),
        ("0", "SECTION"),
        ("2", "ENTITIES"),
        ("0", "LWPOLYLINE"),
        ("8", "경계"),
        ("90", "2"),
        ("70", "0"),
        ("10", "400500.0"),
        ("20", "360500.0"),
        ("10", "400600.0"),
        ("20", "360550.0"),
        ("0", "POINT"),
        ("8", "기준점"),
        ("10", "400520.0"),
        ("20", "360520.0"),
        ("0", "ENDSEC"),
        ("0", "EOF"),
    ];
    groups.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
}

#[test]
fn other_crs_and_no_coordinates_and_align_load_dxf_onto_map() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = survey(dir.path());
    let dxf = dir.path().join("측량도_5186.dxf");
    std::fs::write(&dxf, sample_dxf_5186()).unwrap();

    app.open_cad_crs_notice(&dxf);
    app.apply_cad_notice(&CadNoticeKind::OtherCrs { auth_id: "EPSG:5186".to_owned() });
    assert!(app.modals.active.is_none());
    let line_key = app.left_layers.entries.iter().find(|e| e.layer_key == "user:측량도_5186 (선)").map(|e| e.layer_key.clone()).expect("dxf line layer");
    let carried = Transformer::new(5186, 5187).unwrap().transform([400_500.0, 360_500.0]).unwrap();
    let data = crate::ref_vector::data::load(app.ref_vectors.spec_of(&line_key).unwrap()).unwrap();
    assert!((data.bbox[0] - carried[0]).abs() < 0.5 && (data.bbox[1] - carried[1]).abs() < 0.5, "{:?} vs {carried:?}", data.bbox);

    // 「좌표 없는 도면으로 보기」 keeps raw drawing coordinates.
    app.open_cad_crs_notice(&dxf);
    app.apply_cad_notice(&CadNoticeKind::NoCoordinates);
    let raw_key = app.left_layers.entries.iter().find(|e| e.layer_key == "user:측량도_5186 (선)").map(|e| e.layer_key.clone()).expect("raw dxf line layer");
    let raw = crate::ref_vector::data::load(app.ref_vectors.spec_of(&raw_key).unwrap()).unwrap();
    assert!((raw.bbox[0] - 400_500.0).abs() < 0.1 && (raw.bbox[1] - 360_500.0).abs() < 0.1, "{:?}", raw.bbox);

    // Unknown CRS must error out and add no layer.
    let dir2 = tempfile::tempdir().unwrap();
    let mut app2 = survey(dir2.path());
    app2.open_cad_crs_notice(&dxf);
    app2.apply_cad_notice(&CadNoticeKind::OtherCrs { auth_id: "EPSG:999999".to_owned() });
    assert!(app2.left_layers.entries.iter().all(|e| !e.layer_key.starts_with("user:측량도_5186")));

    // 「직접 맞추기」 loads a valid DXF if not already loaded.
    app2.open_cad_crs_notice(&dxf);
    app2.apply_cad_notice(&CadNoticeKind::Align);
    assert!(app2.left_layers.entries.iter().any(|e| e.layer_key.starts_with("user:측량도_5186")));
}

#[test]
fn preserves_cp949_korean_layer_and_text_in_derived_gpkg() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = survey(dir.path());
    let dxf = dir.path().join("한글도면_5187.dxf");
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$DWGCODEPAGE\n3\nANSI_949\n0\nENDSEC\n");
    bytes.extend_from_slice(b"0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n");
    bytes.extend_from_slice(&[0xB0, 0xE6, 0xB0, 0xE8, 0xBC, 0xB1]); // "경계선" in CP949
    bytes.extend_from_slice(b"\n90\n2\n70\n0\n10\n219800.0\n20\n360300.0\n10\n219900.0\n20\n360350.0\n");
    bytes.extend_from_slice(b"0\nTEXT\n8\n");
    bytes.extend_from_slice(&[0xC1, 0xD6, 0xB1, 0xE2]); // "주기" in CP949
    bytes.extend_from_slice(b"\n10\n219820.0\n20\n360320.0\n40\n2.0\n1\n");
    bytes.extend_from_slice(&[0x31, 0xC8, 0xA3, 0x20, 0xC1, 0xD6, 0xB0, 0xC5, 0xC1, 0xF6]); // "1호 주거지" in CP949
    bytes.extend_from_slice(b"\n0\nENDSEC\n0\nEOF\n");
    std::fs::write(&dxf, bytes).unwrap();

    app.drop_paths(std::slice::from_ref(&dxf));
    let ln_spec = app.ref_vectors.spec_of("user:한글도면_5187 (선)").expect("line layer");
    let mut layer_names = Vec::new();
    strata_engine::read_table(&ln_spec.file, &ln_spec.table, &["Layer"], &mut |row| {
        if let Some(strata_engine::Cell::Text(s)) = row.cells.first() {
            layer_names.push(s.clone());
        }
        true
    })
    .unwrap();
    assert_eq!(layer_names, vec!["경계선"]);

    let pt_spec = app.ref_vectors.spec_of("user:한글도면_5187 (점)").expect("point layer");
    let mut texts = Vec::new();
    strata_engine::read_table(&pt_spec.file, &pt_spec.table, &["Layer", "text"], &mut |row| {
        if let (Some(strata_engine::Cell::Text(l)), Some(strata_engine::Cell::Text(t))) = (row.cells.first(), row.cells.get(1)) {
            texts.push((l.clone(), t.clone()));
        }
        true
    })
    .unwrap();
    assert_eq!(texts, vec![("주기".to_owned(), "1호 주거지".to_owned())]);
}

#[test]
fn dwg_is_cleanly_refused_without_adding_layers() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = survey(dir.path());
    let rows = app.left_layers.entries.len();
    let dwg = dir.path().join("plan.dwg");
    std::fs::write(&dwg, b"AC1027fake").unwrap();
    app.drop_paths(&[dwg]);
    assert_eq!(app.left_layers.entries.len(), rows);
    assert!(app.status_left_message().contains("DWG") && app.status_left_message().contains("DXF"));
}

#[test]
fn reimport_only_replaces_layers_from_same_dxf_path() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = survey(dir.path());
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let dxf_a = a.join("same.dxf");
    let dxf_b = b.join("same.dxf");
    std::fs::write(&dxf_a, sample_dxf_5186()).unwrap();
    std::fs::write(&dxf_b, sample_dxf_5186()).unwrap();

    app.open_cad_crs_notice(&dxf_a);
    app.apply_cad_notice(&CadNoticeKind::OtherCrs { auth_id: "EPSG:5186".to_owned() });
    app.open_cad_crs_notice(&dxf_b);
    app.apply_cad_notice(&CadNoticeKind::OtherCrs { auth_id: "EPSG:5186".to_owned() });

    let line_rows: Vec<_> = app.left_layers.entries.iter().filter(|e| e.layer_key.contains("same (선)")).collect();
    assert_eq!(line_rows.len(), 2, "two distinct same.dxf files must keep both line layers: {:?}", app.left_layers.entries);
}
