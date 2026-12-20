//! Tests (part A) for right-click `layer.export5179`: menu gating/tooltips, sanitized filename,
//! live survey tables (5187 with unsaved edits + card draft, 5186 clean `is_dirty`), and distance
//! buffer rings/labels -> EPSG:5179 SHP readback (`< 1e-6 m` vs PROJ, far tighter than `< 1 mm`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, RawInput, Rect};
use gdal::vector::LayerAccess;
use strata_engine::{read_shapefile, Cell, Shapes, Transformer};
use strata_types::crs::WorkCrs;

use crate::app_state::{MainTab, StrataAppState};
use crate::layer_menu_model::{layer_menu_entries, MenuEntry, MenuRow};
use crate::menu_popup::MenuPick;

use super::export5179::{default_export5179_filename, is_export5179_running};
use super::ui_state::reset_ui_state_for_test;

pub(super) fn opened_demo(dir: &Path, name: &str) -> StrataAppState {
    reset_ui_state_for_test();
    let path = dir.join(name);
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"), &path).expect("copy demo.gpkg");
    let mut app = StrataAppState::new_startup();
    app.open_survey_gpkg(&path);
    app.active_tab = MainTab::Map;
    app
}

fn seed_survey(dir: &Path, name: &str, crs: WorkCrs, table: &str, wkt: &str, attrs: BTreeMap<String, String>) -> (StrataAppState, PathBuf) {
    reset_ui_state_for_test();
    let gpkg = dir.join(name);
    strata_storage::gpkg::GpkgRepository::create_new_survey(&gpkg, crs).unwrap();
    let mut app = StrataAppState::new_startup();
    app.work_crs = crs;
    assert!(app.open_survey_gpkg(&gpkg));
    app.survey_tables.iter_mut().find(|t| t.table == table).unwrap().layer.add_unsaved_feature(wkt.to_owned(), attrs);
    assert!(app.save_survey_project());
    assert!(app.open_survey_gpkg(&gpkg));
    app.active_tab = MainTab::Map;
    (app, gpkg)
}

fn poly_wkt(ring: &[[f64; 2]]) -> String {
    format!("POLYGON(({}))", ring.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(","))
}

pub(super) fn run_export_and_wait(app: &mut StrataAppState, key: &str, out: &Path) {
    app.convert_5179_target_override = Some(out.to_path_buf());
    app.run_layer_menu_action(Some(key), &MenuPick { id: "layer.export5179", value: String::new() });
    let ctx = egui::Context::default();
    let step = |app: &mut StrataAppState| {
        let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))), ..Default::default() };
        ctx.run_pass(raw, |ctx| app.render_layer_context_menu(ctx)).textures_delta.clear();
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    while is_export5179_running(app) && Instant::now() < deadline {
        step(app);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(!is_export5179_running(app), "export worker timed out for {key}");
    step(app);
}

pub(super) fn find_export_row(app: &StrataAppState, key: &str) -> MenuRow {
    let input = app.layer_menu_input(key).unwrap_or_else(|| panic!("missing menu input for {key}"));
    layer_menu_entries(&input)
        .into_iter()
        .find_map(|e| match e {
            MenuEntry::Row(r) if r.id == "layer.export5179" => Some(r),
            _ => None,
        })
        .expect("layer.export5179 row must exist")
}

#[test]
fn export5179_sanitized_default_filename() {
    assert_eq!(default_export5179_filename("조사구역"), "조사구역_5179.shp");
    assert_eq!(default_export5179_filename("지질도: 1/5만 * ?"), "지질도_ 1_5만 _ __5179.shp");
    assert_eq!(default_export5179_filename("  ...  "), "layer_5179.shp");
}

#[test]
fn export5179_menu_gating_and_tooltips_for_all_layer_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo.gpkg");

    let vec_row = find_export_row(&app, "feature_poly");
    assert_eq!(vec_row.text, "EPSG:5179로 내보내기 (SHP)…");
    assert!(vec_row.enabled, "vector layer should be enabled: {}", vec_row.tooltip);

    let basemap_key = app.left_layers.entries.iter().find(|e| e.group == strata_types::schema::LegendGroup::Basemap).unwrap().layer_key.clone();
    let bm = find_export_row(&app, &basemap_key);
    assert!(!bm.enabled);
    assert_eq!(bm.tooltip, "래스터·배경 지도 레이어는 SHP(EPSG:5179)로 내보낼 수 없습니다.");

    let dem_dir = dir.path().join("DEM");
    std::fs::create_dir_all(&dem_dir).unwrap();
    app.show_dem_layers(&dem_dir);
    for key in [crate::topo_download::dem::DEM_KEY, crate::topo_download::dem::RELIEF_KEY] {
        let r = find_export_row(&app, key);
        assert!(!r.enabled && r.tooltip == "래스터·배경 지도 레이어는 SHP(EPSG:5179)로 내보낼 수 없습니다.", "{key}");
    }

    let pic_path = dir.path().join("scan.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 180, 160, 255])).save(&pic_path).unwrap();
    assert!(app.add_raster_from_path(&pic_path).is_some());
    let pic = find_export_row(&app, &app.pictures.layers[0].key.clone());
    assert!(!pic.enabled && pic.tooltip == "래스터·배경 지도 레이어는 SHP(EPSG:5179)로 내보낼 수 없습니다.");

    let tbl = app.survey_tables.iter_mut().find(|t| t.table == "survey_area").unwrap();
    let fids: Vec<i64> = tbl.layer.features.iter().map(|f| f.fid).collect();
    tbl.layer.change_add_delete(&[], Vec::new(), &fids);
    let empty = find_export_row(&app, "survey_area");
    assert!(!empty.enabled && empty.tooltip == "이 레이어에는 도형이 없습니다.");

    let dxf = dir.path().join("raw.dxf");
    std::fs::write(&dxf, "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nL1\n10\n0.0\n20\n0.0\n11\n10.0\n21\n10.0\n0\nENDSEC\n0\nEOF\n").unwrap();
    assert!(app.add_user_dxf(&dxf, crate::app_state::user_files::dxf::DxfCrsChoice::NoCoordinates).is_ok());
    let dxf_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:raw")).unwrap().layer_key.clone();
    let raw = find_export_row(&app, &dxf_key);
    assert!(!raw.enabled && raw.tooltip == "좌표계가 없는 레이어는 EPSG:5179로 내보낼 수 없습니다.");
}

#[test]
fn export5179_5187_survey_layer_includes_unsaved_edits_and_card_draft_within_1e_6_m() {
    let dir = tempfile::tempdir().unwrap();
    let saved = [[219_700.0, 360_000.0], [219_700.0, 360_040.0], [219_740.0, 360_040.0], [219_740.0, 360_000.0], [219_700.0, 360_000.0]];
    let (mut app, gpkg) = seed_survey(dir.path(), "survey_5187.gpkg", WorkCrs::Epsg5187, "feature_poly", &poly_wkt(&saved), BTreeMap::from([("kind".to_owned(), "수혈".to_owned())]));
    let orig_gpkg_bytes = std::fs::read(&gpkg).unwrap();

    // Unsaved feature (negative temp fid) in EPSG:5187 near Gyeongju + uncommitted right-card draft.
    let ring = [[219_810.0, 360_110.0], [219_810.0, 360_150.0], [219_850.0, 360_150.0], [219_850.0, 360_110.0], [219_810.0, 360_110.0]];
    let temp_fid = {
        let tbl = app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap();
        assert_eq!(tbl.srs_id, 5187);
        tbl.layer.add_unsaved_feature(poly_wkt(&ring), BTreeMap::from([("kind".to_owned(), "주거지".to_owned())]))
    };
    app.set_card_target("feature_poly", temp_fid, false);
    app.card_draft("note", "미저장 카드 메모".to_owned());

    let dirty_before = app.is_dirty;
    let out = dir.path().join("feature_poly_5179.shp");
    run_export_and_wait(&mut app, "feature_poly", &out);
    assert!(app.field_error.is_none(), "unexpected error: {:?}", app.field_error);
    // P0-4: read-only card draft overlay must NOT commit drafts or flip `is_dirty`.
    assert_eq!(app.is_dirty, dirty_before, "export must not flip is_dirty");
    assert_eq!(app.home_map.card_drafts.get("note").map(String::as_str), Some("미저장 카드 메모"));
    for ext in ["shp", "shx", "dbf", "prj", "cpg"] {
        assert!(out.with_extension(ext).is_file(), "missing .{ext}");
    }
    assert_eq!(std::fs::read(&gpkg).unwrap(), orig_gpkg_bytes, "original survey gpkg untouched");

    let (mut notes, mut all_rings) = (Vec::new(), Vec::new());
    let facts = read_shapefile(&out, "UTF-8", &["note"], &mut |row| {
        if let Some(Cell::Text(s)) = row.cells.first() { notes.push(s.clone()); }
        if let Shapes::Polygons(polys) = row.shapes { all_rings.extend(polys.into_iter().flatten()); }
        true
    })
    .expect("read exported 5179 shp");
    assert_eq!((facts.epsg, facts.rows), (Some(5179), 2));
    assert!(notes.iter().any(|n| n == "미저장 카드 메모"), "notes={notes:?}");

    let tr = Transformer::new(5187, 5179).unwrap();
    let expected_ring: Vec<[f64; 2]> = ring.iter().map(|p| tr.transform(*p).unwrap()).collect();
    for (g, e) in all_rings.last().unwrap().iter().zip(&expected_ring) {
        let err = (g[0] - e[0]).hypot(g[1] - e[1]);
        assert!(err < 1e-6, "got={g:?} expected={e:?} err={err}");
    }
}

#[test]
fn export5179_5186_survey_layer_and_distance_buffer_rings_and_labels() {
    let dir = tempfile::tempdir().unwrap();
    let ring = [[200_000.0, 550_000.0], [200_000.0, 550_100.0], [200_100.0, 550_100.0], [200_100.0, 550_000.0], [200_000.0, 550_000.0]];
    let (mut app, _) = seed_survey(dir.path(), "survey_5186.gpkg", WorkCrs::Epsg5186, "survey_area", &poly_wkt(&ring), BTreeMap::new());
    assert!(!app.is_dirty);

    let area_out = dir.path().join("area_5186_to_5179.shp");
    run_export_and_wait(&mut app, "survey_area", &area_out);
    assert!(!app.is_dirty, "export must never dirty a clean survey");
    assert!(app.field_error.is_none(), "{:?}", app.field_error);
    let tr = Transformer::new(5186, 5179).unwrap();
    let mut got_rings = Vec::new();
    let facts = read_shapefile(&area_out, "UTF-8", &[], &mut |row| {
        if let Shapes::Polygons(ps) = row.shapes { got_rings.extend(ps.into_iter().flatten()); }
        true
    })
    .unwrap();
    assert_eq!((facts.epsg, facts.rows), (Some(5179), 1));
    for (g, orig) in got_rings[0].iter().zip(&ring) {
        let e = tr.transform(*orig).unwrap();
        assert!((g[0] - e[0]).hypot(g[1] - e[1]) < 1e-6);
    }

    app.add_distance_ring(500).expect("500m ring");
    let ring_data = app.home_map.real_survey.distance_rings.get(&500).unwrap().clone();
    assert!(find_export_row(&app, "user:buffer_ring_500").enabled);
    assert!(find_export_row(&app, "user:buffer_label_500").enabled);

    let ring_out = dir.path().join("ring_500_5179.shp");
    run_export_and_wait(&mut app, "user:buffer_ring_500", &ring_out);
    assert!(app.field_error.is_none(), "{:?}", app.field_error);
    let (mut notes, mut lines) = (Vec::new(), Vec::new());
    let rf = read_shapefile(&ring_out, "UTF-8", &["note"], &mut |row| {
        if let Some(Cell::Text(s)) = row.cells.first() { notes.push(s.clone()); }
        if let Shapes::Lines(ls) = row.shapes { lines.extend(ls); }
        true
    })
    .unwrap();
    assert_eq!((rf.epsg, rf.rows as usize, notes[0].as_str()), (Some(5179), ring_data.lines.len(), "주변 500m"));
    let expected_v0 = tr.transform(ring_data.lines[0][0]).unwrap();
    assert!((lines[0][0][0] - expected_v0[0]).hypot(lines[0][0][1] - expected_v0[1]) < 1e-6);

    let lbl_out = dir.path().join("label_500_5179.shp");
    run_export_and_wait(&mut app, "user:buffer_label_500", &lbl_out);
    assert!(app.field_error.is_none(), "{:?}", app.field_error);
    let (mut labels, mut pts) = (Vec::new(), Vec::new());
    let lf = read_shapefile(&lbl_out, "UTF-8", &["label"], &mut |row| {
        if let Some(Cell::Text(s)) = row.cells.first() { labels.push(s.clone()); }
        if let Shapes::Points(ps) = row.shapes { pts.extend(ps); }
        true
    })
    .unwrap();
    assert_eq!((lf.epsg, lf.rows as usize, labels[0].as_str()), (Some(5179), ring_data.labels.len(), "500m"));
    let expected_l0 = tr.transform(ring_data.labels[0]).unwrap();
    assert!((pts[0][0] - expected_l0[0]).hypot(pts[0][1] - expected_l0[1]) < 1e-6);
}

#[test]
fn export5179_card_draft_cancel_other_layer_isolation_and_int64_strict_cells() {
    let dir = tempfile::tempdir().unwrap();
    let ring = [[219_700.0, 360_000.0], [219_700.0, 360_040.0], [219_740.0, 360_040.0], [219_740.0, 360_000.0], [219_700.0, 360_000.0]];
    let (mut app, gpkg) = seed_survey(dir.path(), "clean_5187.gpkg", WorkCrs::Epsg5187, "survey_area", &poly_wkt(&ring), BTreeMap::new());
    app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap()
        .layer.add_unsaved_feature(poly_wkt(&ring), BTreeMap::from([("kind".to_owned(), "수혈".to_owned())]));
    assert!(app.save_survey_project());
    assert!(app.open_survey_gpkg(&gpkg));
    assert!(!app.is_dirty);

    // P0-4(a): Save-dialog cancel leaves card_drafts uncommitted and `is_dirty == false`.
    let area_fid = app.survey_tables.iter().find(|t| t.table == "survey_area").unwrap().layer.features[0].fid;
    app.set_card_target("survey_area", area_fid, false);
    app.card_draft("note", "취소된 초안".to_owned());
    app.convert_5179_target_override = None;
    app.run_layer_menu_action(Some("survey_area"), &MenuPick { id: "layer.export5179", value: String::new() });
    assert!(!is_export5179_running(&app));
    assert!(!app.is_dirty, "save cancel must not flip is_dirty");
    assert_eq!(app.home_map.card_drafts.get("note").map(String::as_str), Some("취소된 초안"));

    // P0-4(b): Exporting layer A (`feature_poly`) leaves uncommitted card draft on layer B (`survey_area`) untouched.
    let fp_out = dir.path().join("fp_only_5179.shp");
    run_export_and_wait(&mut app, "feature_poly", &fp_out);
    assert!(app.field_error.is_none(), "{:?}", app.field_error);
    assert!(!app.is_dirty, "exporting feature_poly must not dirty survey");
    assert_eq!(app.home_map.card_drafts.get("note").map(String::as_str), Some("취소된 초안"));

    // P1-6: SQLite `INT` column exports 64-bit integer without i32 overflow; unparseable cell fails cleanly.
    let tbl = app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap();
    tbl.columns.push(("big_cnt".to_owned(), "INT".to_owned()));
    tbl.layer.features[0].attributes.insert("big_cnt".to_owned(), "5000000000".to_owned());
    let big_out = dir.path().join("big_int64_5179.shp");
    run_export_and_wait(&mut app, "feature_poly", &big_out);
    assert!(app.field_error.is_none(), "64-bit int should export: {:?}", app.field_error);
    let ds = gdal::Dataset::open(&big_out).unwrap();
    let mut layer = ds.layer(0).unwrap();
    let idx = layer.defn().field_index("big_cnt").unwrap();
    let vals: Vec<i64> = layer.features().map(|f| f.field_as_integer64(idx).unwrap().unwrap()).collect();
    assert_eq!(vals, vec![5_000_000_000_i64]);

    app.survey_tables.iter_mut().find(|t| t.table == "feature_poly").unwrap()
        .layer.features[0].attributes.insert("big_cnt".to_owned(), "not-an-int".to_owned());
    let bad_out = dir.path().join("bad_int_5179.shp");
    run_export_and_wait(&mut app, "feature_poly", &bad_out);
    assert!(!bad_out.exists(), "invalid numeric cell must not silently write NULL");
    assert!(app.field_error.is_some() && app.status_left_message().contains("big_cnt"));
}
