//! Tests (part B) for right-click `layer.export5179`: external 5186 CP949 SHP (no `.cpg`),
//! external GPKG, 4326 GeoJSON, 5186 DXF, `ref_geology`, contour lines & points (`survey_points`),
//! fail-closed refusal on `NoCoordinates` DXF, and `S3-EXP5179-FIX1` P0-3/P1-3/P1-5/P1-9 checks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use gdal::spatial_ref::{AxisMappingStrategy, SpatialRef};
use gdal::vector::{Feature, FieldDefn, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType};
use gdal::DriverManager;
use strata_engine::{read_shapefile, write_contour_package, write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer};
use strata_types::schema::LegendGroup;

use crate::app_state::user_files::dxf::DxfCrsChoice;
use crate::left_layer_panel::LayerTreeEntry;
use crate::ref_vector::data::{LoadSpec, Look, PolygonFill};

use super::export5179_tests::{opened_demo, run_export_and_wait};

fn write_cp949_5186_shp(path: &Path) {
    let drv = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap();
    let mut ds = drv.create_vector_only(path).unwrap();
    let mut srs = SpatialRef::from_epsg(5186).unwrap();
    srs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    let layer = ds.create_layer(LayerOptions { name: "ext_cp949", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPoint, options: Some(&["ENCODING=949"]) }).unwrap();
    FieldDefn::new("name", OGRFieldType::OFTString).unwrap().add_to_layer(&layer).unwrap();
    let mut feat = Feature::new(layer.defn()).unwrap();
    feat.set_field_string(0, "가야 고분군").unwrap();
    feat.set_geometry(Geometry::from_wkt("POINT(200250 550350)").unwrap()).unwrap();
    feat.create(&layer).unwrap();
}

#[test]
fn export5179_external_cp949_shp_gpkg_geojson_and_dxf_without_mutating_originals() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo.gpkg");
    let tr_5186 = Transformer::new(5186, 5179).unwrap();
    let tr_4326 = Transformer::new(4326, 5179).unwrap();

    // 1) External 5186 CP949 SHP without `.cpg`.
    let shp = dir.path().join("ext_cp949.shp");
    write_cp949_5186_shp(&shp);
    let _ = std::fs::remove_file(shp.with_extension("cpg"));
    let (orig_shp, orig_dbf) = (std::fs::read(&shp).unwrap(), std::fs::read(shp.with_extension("dbf")).unwrap());
    app.open_vector_file(&shp);
    let shp_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:ext_cp949")).unwrap().layer_key.clone();
    let shp_out = dir.path().join("ext_cp949_5179.shp");
    run_export_and_wait(&mut app, &shp_key, &shp_out);
    assert!(app.field_error.is_none(), "{:?}", app.field_error);
    assert_eq!(std::fs::read(&shp).unwrap(), orig_shp);
    assert_eq!(std::fs::read(shp.with_extension("dbf")).unwrap(), orig_dbf);
    let (mut names, mut pts) = (Vec::new(), Vec::new());
    let f = read_shapefile(&shp_out, "UTF-8", &["name"], &mut |row| {
        if let Some(Cell::Text(s)) = row.cells.first() { names.push(s.clone()); }
        if let Shapes::Points(ps) = row.shapes { pts.extend(ps); }
        true
    }).unwrap();
    assert_eq!((f.epsg, f.rows, names), (Some(5179), 1, vec!["가야 고분군".to_owned()]));
    let exp = tr_5186.transform([200_250.0, 550_350.0]).unwrap();
    assert!((pts[0][0] - exp[0]).hypot(pts[0][1] - exp[1]) < 1e-6);

    // 2) External 5186 GPKG.
    let ext_gpkg = dir.path().join("ext_lines.gpkg");
    let layout = TableLayout { table: "roads", epsg: 5186, kind: ShapeKind::Lines, columns: &[("nm", ColumnKind::Text)] };
    let row = Row { shapes: Shapes::Lines(vec![vec![[200_000.0, 550_000.0], [200_080.0, 550_040.0]]]), cells: vec![Cell::Text("옛길".to_owned())] };
    write_new_table(&ext_gpkg, &layout, &mut std::iter::once(row)).unwrap();
    let orig_gpkg = std::fs::read(&ext_gpkg).unwrap();
    app.open_vector_file(&ext_gpkg);
    let gpkg_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:roads")).unwrap().layer_key.clone();
    let gpkg_out = dir.path().join("ext_gpkg_5179.shp");
    run_export_and_wait(&mut app, &gpkg_key, &gpkg_out);
    assert!(app.field_error.is_none() && std::fs::read(&ext_gpkg).unwrap() == orig_gpkg);
    let mut lines = Vec::new();
    let gf = read_shapefile(&gpkg_out, "UTF-8", &[], &mut |r| { if let Shapes::Lines(ls) = r.shapes { lines.extend(ls); } true }).unwrap();
    assert_eq!((gf.epsg, gf.rows), (Some(5179), 1));
    let exp_l = tr_5186.transform([200_080.0, 550_040.0]).unwrap();
    assert!((lines[0][1][0] - exp_l[0]).hypot(lines[0][1][1] - exp_l[1]) < 1e-6);

    // 3) External EPSG:4326 GeoJSON.
    let geojson = dir.path().join("site_wgs84.geojson");
    let gj_text = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[129.2247,35.8562]},"properties":{}}]}"#;
    std::fs::write(&geojson, gj_text).unwrap();
    app.open_vector_file(&geojson);
    let gj_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:site_wgs84")).unwrap().layer_key.clone();
    let gj_out = dir.path().join("gj_5179.shp");
    run_export_and_wait(&mut app, &gj_key, &gj_out);
    assert!(app.field_error.is_none() && std::fs::read_to_string(&geojson).unwrap() == gj_text);
    let mut gj_pts = Vec::new();
    let gjf = read_shapefile(&gj_out, "UTF-8", &[], &mut |r| { if let Shapes::Points(ps) = r.shapes { gj_pts.extend(ps); } true }).unwrap();
    assert_eq!((gjf.epsg, gjf.rows), (Some(5179), 1));
    let exp_gj = tr_4326.transform([129.2247, 35.8562]).unwrap();
    assert!((gj_pts[0][0] - exp_gj[0]).hypot(gj_pts[0][1] - exp_gj[1]) < 1e-3);

    // 4) External EPSG:5186 DXF.
    let dxf = dir.path().join("cad_5186.dxf");
    let dxf_text = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nWALL\n10\n200100.0\n20\n550200.0\n11\n200200.0\n21\n550250.0\n0\nENDSEC\n0\nEOF\n";
    std::fs::write(&dxf, dxf_text).unwrap();
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::Epsg(5186)).is_ok());
    let dxf_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:cad_5186")).unwrap().layer_key.clone();
    let dxf_out = dir.path().join("dxf_5179.shp");
    run_export_and_wait(&mut app, &dxf_key, &dxf_out);
    assert!(app.field_error.is_none() && std::fs::read_to_string(&dxf).unwrap() == dxf_text);
    let mut dxf_lines = Vec::new();
    let df = read_shapefile(&dxf_out, "UTF-8", &[], &mut |r| { if let Shapes::Lines(ls) = r.shapes { dxf_lines.extend(ls); } true }).unwrap();
    assert_eq!((df.epsg, df.rows), (Some(5179), 1));
    let exp_d = tr_5186.transform([200_100.0, 550_200.0]).unwrap();
    assert!((dxf_lines[0][0][0] - exp_d[0]).hypot(dxf_lines[0][0][1] - exp_d[1]) < 1e-3);
}

#[test]
fn export5179_ref_geology_contours_and_refuses_no_coordinates_dxf() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo.gpkg");
    let tr_5187 = Transformer::new(5187, 5179).unwrap();

    // 1) `ref_geology` (unloaded / deferred row count).
    let geo_gpkg = dir.path().join("지질도_KIGAM.gpkg");
    let layout = TableLayout { table: "geology_map", epsg: 5187, kind: ShapeKind::Polygons, columns: &[("기호", ColumnKind::Text)] };
    let ring = vec![[219_800.0, 360_100.0], [219_800.0, 360_200.0], [219_900.0, 360_200.0], [219_900.0, 360_100.0], [219_800.0, 360_100.0]];
    let row = Row { shapes: Shapes::Polygons(vec![vec![ring]]), cells: vec![Cell::Text("Qa".to_owned())] };
    write_new_table(&geo_gpkg, &layout, &mut std::iter::once(row)).unwrap();
    app.show_reference_vector_layer("ref_geology", "지질도(KIGAM 1:5만)", LoadSpec {
        file: geo_gpkg, table: "geology_map".to_owned(), work_epsg: 5187,
        look: Look::Polygons { stroke: [80, 80, 80, 255], width_mm: 0.2, fill: PolygonFill::None }, label: None,
    });
    let geo_out = dir.path().join("ref_geology_5179.shp");
    run_export_and_wait(&mut app, "ref_geology", &geo_out);
    assert!(app.field_error.is_none(), "{:?}", app.field_error);
    let mut sym = Vec::new();
    let rf = read_shapefile(&geo_out, "UTF-8", &["기호"], &mut |r| { if let Some(Cell::Text(s)) = r.cells.first() { sym.push(s.clone()); } true }).unwrap();
    assert_eq!((rf.epsg, rf.rows, sym), (Some(5179), 1, vec!["Qa".to_owned()]));

    // 2) Contour lines (`contour:site:lines`) AND contour points (`contour:site:points` -> `survey_points`).
    let contour_dir = dir.path().join("contour_pkg");
    std::fs::create_dir_all(&contour_dir).unwrap();
    let sample_pts = vec![[219_800.0, 360_100.0, 10.0], [219_850.0, 360_100.0, 12.0], [219_800.0, 360_150.0, 14.0], [219_850.0, 360_150.0, 16.0], [219_825.0, 360_125.0, 13.0]];
    let made_out = write_contour_package(&contour_dir, 5187, &sample_pts, 1.0, 5.0, 100.0, &[]).unwrap();
    assert!(made_out.lines > 0 && made_out.points == sample_pts.len());
    app.show_reference_vector_layer("contour:site:lines", "등고선", LoadSpec {
        file: contour_dir.join("contours.gpkg"), table: "contour_lines".to_owned(), work_epsg: 5187,
        look: Look::Lines { stroke: [0x8a, 0x7a, 0x66, 255], width_mm: 0.35 }, label: None,
    });
    app.left_layers.entries.insert(0, LayerTreeEntry {
        layer_key: "contour:site:points".to_owned(), label_ko: "측량점".to_owned(), group: LegendGroup::ReferenceMap,
        visible: true, opacity: 1.0, brightness: 0.0, read_only: true, snap_enabled: false, feature_count: made_out.points,
    });
    let cl_out = dir.path().join("contour_lines_5179.shp");
    run_export_and_wait(&mut app, "contour:site:lines", &cl_out);
    assert!(app.field_error.is_none());
    let clf = read_shapefile(&cl_out, "UTF-8", &[], &mut |_| true).unwrap();
    assert_eq!((clf.epsg, clf.rows as usize), (Some(5179), made_out.lines));
    let cp_out = dir.path().join("contour_points_5179.shp");
    run_export_and_wait(&mut app, "contour:site:points", &cp_out);
    assert!(app.field_error.is_none());
    let mut got_pts = Vec::new();
    let cpf = read_shapefile(&cp_out, "UTF-8", &[], &mut |r| { if let Shapes::Points(ps) = r.shapes { got_pts.extend(ps); } true }).unwrap();
    assert_eq!((cpf.epsg, cpf.rows as usize), (Some(5179), sample_pts.len()));
    let exp_p0 = tr_5187.transform([sample_pts[0][0], sample_pts[0][1]]).unwrap();
    assert!((got_pts[0][0] - exp_p0[0]).hypot(got_pts[0][1] - exp_p0[1]) < 1e-6);

    // 3) NoCoordinates DXF refused cleanly, leaving pre-existing output file untouched.
    let raw_dxf = dir.path().join("nocrs.dxf");
    std::fs::write(&raw_dxf, "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nL1\n10\n0.0\n20\n0.0\n11\n5.0\n21\n5.0\n0\nENDSEC\n0\nEOF\n").unwrap();
    assert!(app.add_user_dxf(&raw_dxf, DxfCrsChoice::NoCoordinates).is_ok());
    let raw_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:nocrs")).unwrap().layer_key.clone();
    let keep_out = dir.path().join("keep_existing.shp");
    std::fs::write(&keep_out, b"KEEP-UNTOUCHED").unwrap();
    run_export_and_wait(&mut app, &raw_key, &keep_out);
    assert_eq!(std::fs::read(&keep_out).unwrap(), b"KEEP-UNTOUCHED");
    assert!(app.status_left_message().contains("좌표계"), "status={}", app.status_left_message());
}

#[test]
fn export5179_fix1_lock_saveas_ref_conflict_custom_prj_bom_and_submit_convert() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened_demo(dir.path(), "demo.gpkg");

    // P0-3 / R2-P1-1: Process-wide engine TargetLockGuard blocks concurrent lock on same path and releases on drop.
    let lock_p = dir.path().join("locked.shp");
    {
        let _g = strata_engine::TargetLockGuard::acquire(&lock_p).expect("first lock");
        assert!(strata_engine::TargetLockGuard::acquire(&lock_p).is_none(), "second lock must fail");
    }
    assert!(strata_engine::TargetLockGuard::acquire(&lock_p).is_some(), "re-acquire after drop");

    // P0-3: Save-As (`survey_path` / `project_title` change) must NOT clear an active export5179_job.
    let (_tx, rx) = std::sync::mpsc::channel();
    super::ui_state::with_ui_state(&app, |st| {
        st.export5179_job = Some(super::ui_state::Export5179JobState {
            layer_name: "조사구역".to_owned(),
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            rx,
            handle: None,
        });
    });
    app.survey_path = Some(dir.path().join("renamed_save_as.gpkg"));
    app.project_title = "다른이름저장".to_owned();
    assert!(super::export5179::is_export5179_running(&app), "Save-As must not drop active export job");
    super::ui_state::reset_ui_state_for_test();

    // P1-3: BOM stripping & exact ANSI token matching (no false-match on ANSI 1252).
    let bom_shp = dir.path().join("bom.shp");
    std::fs::write(bom_shp.with_extension("cpg"), "\u{FEFF}UTF-8\r\n").unwrap();
    assert_eq!(super::export5179_source::normalized_shp_encoding(&bom_shp).as_deref(), Some("UTF-8"));
    std::fs::write(bom_shp.with_extension("cpg"), "\u{FEFF}ANSI 949").unwrap();
    assert_eq!(super::export5179_source::normalized_shp_encoding(&bom_shp).as_deref(), Some("CP949"));
    std::fs::write(bom_shp.with_extension("cpg"), "ANSI 1252").unwrap();
    assert_eq!(super::export5179_source::normalized_shp_encoding(&bom_shp).as_deref(), Some("ANSI 1252"));

    // P1-5 + P1-9: External SHP with valid non-KNOWN_EPSG ESRI `.prj` (EPSG:32650) is NOT raw_local,
    // exports cleanly, AND refuses overwriting its own loaded file path when exporting another layer.
    let utm_shp = dir.path().join("utm50_ext.shp");
    {
        let drv = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap();
        let mut ds = drv.create_vector_only(&utm_shp).unwrap();
        let srs = SpatialRef::from_epsg(32650).unwrap();
        srs.morph_to_esri().unwrap();
        let mut layer = ds.create_layer(LayerOptions { name: "utm50_ext", srs: Some(&srs), ty: OGRwkbGeometryType::wkbPoint, options: None }).unwrap();
        layer.create_feature(Geometry::from_wkt("POINT(500000 4000000)").unwrap()).unwrap();
    }
    app.open_vector_file(&utm_shp);
    let utm_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:utm50_ext")).unwrap().layer_key.clone();
    assert!(!app.ref_vectors.is_raw_local(&utm_key), "valid non-KNOWN_EPSG .prj must not be raw_local");
    let utm_out = dir.path().join("utm50_5179.shp");
    run_export_and_wait(&mut app, &utm_key, &utm_out);
    assert!(app.field_error.is_none() && utm_out.is_file(), "{:?}", app.field_error);

    let orig_utm = std::fs::read(&utm_shp).unwrap();
    run_export_and_wait(&mut app, "survey_area", &utm_shp);
    assert_eq!(std::fs::read(&utm_shp).unwrap(), orig_utm);
    assert!(app.field_error.is_some() && app.status_left_message().contains("불러온 원본 레이어"));

    // P1-3: `submit_layer_convert` refuses `NoCoordinates` DXF (`raw_local`) and preserves CP949 SHP Korean text.
    let raw_dxf = dir.path().join("raw_submit.dxf");
    std::fs::write(&raw_dxf, "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nL\n10\n0\n20\n0\n11\n5\n21\n5\n0\nENDSEC\n0\nEOF\n").unwrap();
    assert!(app.add_user_dxf(&raw_dxf, DxfCrsChoice::NoCoordinates).is_ok());
    let raw_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:raw_submit")).unwrap().layer_key.clone();
    app.right_inspector.selected_layer_key = Some(raw_key);
    assert!(app.convert_layer_name().is_none(), "submit convert must disable raw_local layer");
    assert!(app.convert_selected_layer_to_5179(&dir.path().join("raw_sub_out.shp")).is_err());

    let cp_shp = dir.path().join("cp_sub.shp");
    write_cp949_5186_shp(&cp_shp);
    let _ = std::fs::remove_file(cp_shp.with_extension("cpg"));
    app.open_vector_file(&cp_shp);
    let cp_key = app.left_layers.entries.iter().find(|e| e.layer_key.starts_with("user:cp_sub")).unwrap().layer_key.clone();
    app.right_inspector.selected_layer_key = Some(cp_key);
    let cp_out = app.convert_selected_layer_to_5179(&dir.path().join("cp_sub_5179.shp")).expect("cp949 submit convert");
    let mut got = Vec::new();
    read_shapefile(&cp_out, "UTF-8", &["name"], &mut |r| { if let Some(Cell::Text(s)) = r.cells.first() { got.push(s.clone()); } true }).unwrap();
    assert_eq!(got, vec!["가야 고분군".to_owned()]);
}
