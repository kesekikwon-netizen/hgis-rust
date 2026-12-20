//! Tests for DXF CAD import (`KaCadImport.cpp`, `KaCadImportNotice.cpp:40-68`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use strata_engine::{read_table, Cell, Shapes, Transformer};
use strata_types::crs::{CrsCode, WorkCrs};

use crate::app_state::user_files::dxf::{DxfCrsChoice, IMPORTED_DXF_DIR};
use crate::app_state::StrataAppState;
use crate::cad_crs_notice::CadNoticeKind;
use crate::ref_vector::pdf::DXF_TEXT_LABEL;

fn survey_in(dir: &Path, crs: WorkCrs) -> (StrataAppState, PathBuf) {
    let path = dir.join("현장.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&path, crs).unwrap();
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("현장", &path, crs);
    (app, path)
}

fn survey(dir: &Path) -> StrataAppState {
    survey_in(dir, WorkCrs::Epsg5187).0
}

fn dxf_text(groups: &[(&str, &str)]) -> String {
    groups.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
}

fn sample_dxf_5186() -> String {
    dxf_text(&[
        ("0", "SECTION"), ("2", "HEADER"), ("9", "$ACADVER"), ("1", "AC1021"), ("9", "$DWGCODEPAGE"), ("3", "UTF-8"), ("0", "ENDSEC"),
        ("0", "SECTION"), ("2", "ENTITIES"),
        ("0", "LWPOLYLINE"), ("8", "경계"), ("90", "2"), ("70", "0"), ("10", "400500.0"), ("20", "360500.0"), ("10", "400600.0"), ("20", "360550.0"),
        ("0", "POINT"), ("8", "기준점"), ("10", "400520.0"), ("20", "360520.0"),
        ("0", "ENDSEC"), ("0", "EOF"),
    ])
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

    // 「직접 맞추기」 loads the DXF and immediately starts the GCP align session on its line layer.
    app2.open_cad_crs_notice(&dxf);
    app2.apply_cad_notice(&CadNoticeKind::Align);
    assert!(app2.modals.active.is_none());
    assert!(app2.left_layers.entries.iter().any(|e| e.layer_key == "user:측량도_5186 (선)"));
    assert!(app2.align.vector.is_some(), "Align notice must start vector GCP align session");
    assert_eq!(app2.align.target_layer.as_deref(), Some("user:측량도_5186 (선)"));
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
    read_table(&ln_spec.file, &ln_spec.table, &["Layer"], &mut |row| {
        if let Some(Cell::Text(s)) = row.cells.first() { layer_names.push(s.clone()); }
        true
    }).unwrap();
    assert_eq!(layer_names, vec!["경계선"]);

    let pt_spec = app.ref_vectors.spec_of("user:한글도면_5187 (점)").expect("point layer");
    assert_eq!(pt_spec.label, Some(DXF_TEXT_LABEL));
    let mut texts = Vec::new();
    read_table(&pt_spec.file, &pt_spec.table, &["Layer", "text"], &mut |row| {
        if let (Some(Cell::Text(l)), Some(Cell::Text(t))) = (row.cells.first(), row.cells.get(1)) { texts.push((l.clone(), t.clone())); }
        true
    }).unwrap();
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
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let (dxf_a, dxf_b) = (a.join("same.dxf"), b.join("same.dxf"));
    std::fs::write(&dxf_a, sample_dxf_5186()).unwrap();
    std::fs::write(&dxf_b, sample_dxf_5186()).unwrap();

    app.open_cad_crs_notice(&dxf_a);
    app.apply_cad_notice(&CadNoticeKind::OtherCrs { auth_id: "EPSG:5186".to_owned() });
    app.open_cad_crs_notice(&dxf_b);
    app.apply_cad_notice(&CadNoticeKind::OtherCrs { auth_id: "EPSG:5186".to_owned() });

    let line_rows: Vec<_> = app.left_layers.entries.iter().filter(|e| e.layer_key.contains("same (선)")).collect();
    assert_eq!(line_rows.len(), 2, "two distinct same.dxf files must keep both line layers: {:?}", app.left_layers.entries);
}

/// Multi-CRS conversion matrix: `5174, 5179, 5185, 5186, 5187, 4326, 32652` -> BOTH `EPSG:5186` and `EPSG:5187`.
/// Tolerance: `< 0.001 m` (`< 1 mm`) Euclidean error against direct `strata_engine::Transformer::new(src, dst)`.
#[test]
fn multi_crs_dxf_conversion_matrix_matches_proj_within_1mm() {
    let site_wgs84 = [129.224_f64, 35.842_f64]; // Gyeongju in EPSG:4326 (lon, lat)
    for work_crs in [WorkCrs::Epsg5186, WorkCrs::Epsg5187] {
        let dst_epsg = CrsCode::from(work_crs).epsg_number();
        for src_epsg in [5174_u32, 5179, 5185, 5186, 5187, 4326, 32652] {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, _) = survey_in(dir.path(), work_crs);
            let p0 = Transformer::new(4326, src_epsg).unwrap().transform(site_wgs84).unwrap();
            let d = if src_epsg == 4326 { 0.0005 } else { 50.0 };
            let p1 = [p0[0] + d, p0[1] + d];
            let dxf_path = dir.path().join("plan_src.dxf");
            let content = dxf_text(&[
                ("0", "SECTION"), ("2", "HEADER"), ("9", "$ACADVER"), ("1", "AC1021"), ("0", "ENDSEC"),
                ("0", "SECTION"), ("2", "ENTITIES"),
                ("0", "LWPOLYLINE"), ("8", "경계"), ("90", "2"), ("70", "0"),
                ("10", &format!("{:.10}", p0[0])), ("20", &format!("{:.10}", p0[1])),
                ("10", &format!("{:.10}", p1[0])), ("20", &format!("{:.10}", p1[1])),
                ("0", "ENDSEC"), ("0", "EOF"),
            ]);
            std::fs::write(&dxf_path, content).unwrap();

            let choice = if matches!(src_epsg, 4326 | 5179 | 32652) { DxfCrsChoice::Auto } else { DxfCrsChoice::Epsg(src_epsg) };
            let _ = app.add_user_dxf(&dxf_path, choice).ok().expect("dxf import");
            let spec = app.ref_vectors.spec_of("user:plan_src").expect("imported layer spec");
            let mut got = Vec::new();
            read_table(&spec.file, &spec.table, &[], &mut |row| {
                if let Shapes::Lines(ls) = row.shapes { got.extend(ls.into_iter().flatten()); }
                true
            }).unwrap();
            assert_eq!(got.len(), 2, "src={src_epsg} -> dst={dst_epsg}");
            let expected = Transformer::new(src_epsg, dst_epsg).unwrap().transform_all(&[p0, p1]).unwrap();
            for (a, b) in got.iter().zip(&expected) {
                let err_m = (a[0] - b[0]).hypot(a[1] - b[1]);
                assert!(err_m < 0.001, "EPSG:{src_epsg} -> EPSG:{dst_epsg} error {err_m} m >= 1 mm ({a:?} vs {b:?})");
            }
        }
    }
}

#[test]
fn survey_folder_dxf_cache_survives_save_reopen_and_exports_vector_pdf_marks() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, survey_path) = survey_in(dir.path(), WorkCrs::Epsg5187);
    let rich_dxf = dir.path().join("발굴도면_5187.dxf");
    let rich = dxf_text(&[
        ("0", "SECTION"), ("2", "HEADER"), ("9", "$ACADVER"), ("1", "AC1021"), ("0", "ENDSEC"),
        ("0", "SECTION"), ("2", "ENTITIES"),
        ("0", "LWPOLYLINE"), ("8", "경계선"), ("90", "2"), ("70", "0"), ("10", "219800.0"), ("20", "360300.0"), ("10", "219900.0"), ("20", "360350.0"),
        ("0", "TEXT"), ("8", "주기"), ("10", "219820.0"), ("20", "360320.0"), ("40", "2.0"), ("1", r"\M+5C1D6\M+5B0C5\M+5C1F6"),
        ("0", "3DFACE"), ("8", "유구면"), ("10", "219810.0"), ("20", "360310.0"), ("11", "219840.0"), ("21", "360310.0"), ("12", "219840.0"), ("22", "360340.0"), ("13", "219810.0"), ("23", "360340.0"),
        ("0", "ENDSEC"), ("0", "EOF"),
    ]);
    std::fs::write(&rich_dxf, rich).unwrap();
    let local_dxf = dir.path().join("로컬스케치.dxf");
    let local = dxf_text(&[
        ("0", "SECTION"), ("2", "HEADER"), ("9", "$ACADVER"), ("1", "AC1021"), ("0", "ENDSEC"),
        ("0", "SECTION"), ("2", "ENTITIES"),
        ("0", "LWPOLYLINE"), ("8", "벽체"), ("90", "2"), ("70", "0"), ("10", "0.0"), ("20", "0.0"), ("10", "25.0"), ("20", "15.0"),
        ("0", "ENDSEC"), ("0", "EOF"),
    ]);
    std::fs::write(&local_dxf, local).unwrap();

    let _ = app.add_user_dxf(&rich_dxf, DxfCrsChoice::Auto).ok().expect("rich dxf");
    let _ = app.add_user_dxf(&local_dxf, DxfCrsChoice::Auto).ok().expect("local dxf");
    assert!(app.ref_vectors.is_raw_local("user:로컬스케치"), "unstated local coords must be raw_local");
    assert!(!app.ref_vectors.is_raw_local("user:발굴도면_5187 (선)"));
    let cache_root = dir.path().join(IMPORTED_DXF_DIR);
    for key in ["user:발굴도면_5187 (선)", "user:발굴도면_5187 (점)", "user:발굴도면_5187 (면)"] {
        let spec = app.ref_vectors.spec_of(key).expect(key);
        assert_eq!(spec.file.parent(), Some(cache_root.as_path()), "cached under <survey>/가져온도면");
    }
    assert!(app.save_survey_project());

    let mut opened = StrataAppState::new_startup();
    assert!(opened.open_survey_gpkg(&survey_path));
    assert_eq!(opened.ref_vectors.spec_of("user:발굴도면_5187 (선)").map(|s| s.table.as_str()), Some("lines"));
    assert_eq!(opened.ref_vectors.spec_of("user:발굴도면_5187 (점)").and_then(|s| s.label), Some(DXF_TEXT_LABEL));
    assert_eq!(opened.ref_vectors.spec_of("user:발굴도면_5187 (면)").map(|s| s.table.as_str()), Some("polygons"));
    assert!(!opened.ref_vectors.is_raw_local("user:발굴도면_5187 (선)"));
    assert!(opened.ref_vectors.is_raw_local("user:로컬스케치"), "raw_local must survive save/reopen");

    // Pump one synchronous frame so Shapes::Ready + point_labels populate, then verify PDF marks helper.
    opened.home_map.viewport = strata_canvas2d::viewport::ViewportTransform::new([219_850.0, 360_325.0], 0.5, [800.0, 600.0]);
    opened.ref_vectors.run_at_once();
    let ctx = eframe::egui::Context::default();
    let rect = eframe::egui::Rect::from_min_size(eframe::egui::Pos2::ZERO, eframe::egui::vec2(800.0, 600.0));
    ctx.run_pass(eframe::egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| eframe::egui::CentralPanel::default().show(root_ui, |ui| opened.paint_reference_vector_layers(ctx, &ui.painter_at(rect), rect)));
    }).textures_delta.clear();
    let (rings, labels) = opened.ref_vectors.collect_vector_pdf_marks(&|k| k.starts_with("user:발굴도면_5187"), &|_| true);
    assert!(!rings.is_empty(), "expected vector PDF rings for DXF layers");
    assert!(labels.iter().any(|l| l.text == "주거지"), "expected decoded Korean PDF label: {labels:?}");
}
