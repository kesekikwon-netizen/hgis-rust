//! Vector/CAD alignment workflow tests (S3-7).
//! Ported from `target/cpp-ref/tests/test_georef.cpp` (twoPointRaster/vector flip, vectorAffine)
//! and `target/cpp-ref/tests/test_align_tool.cpp` (vectorSave_keepsAnOlderAlignedFile).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
use strata_engine::{read_table, table_facts, write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_types::crs::WorkCrs;

use crate::app_state::user_files::dxf::DxfCrsChoice;
use crate::app_state::StrataAppState;
use crate::gui_ribbon_bar::AlignPair;

/// Synthetic local-coordinate CAD square: (0,0)-(100,0)-(100,50)-(0,50)-(0,0).
fn write_local_square_dxf(path: &Path) {
    let text = concat!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n9\n$DWGCODEPAGE\n3\nUTF-8\n0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n경계\n90\n5\n70\n0\n",
        "10\n0.0\n20\n0.0\n10\n100.0\n20\n0.0\n10\n100.0\n20\n50.0\n10\n0.0\n20\n50.0\n10\n0.0\n20\n0.0\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    std::fs::write(path, text).expect("write local dxf");
}

/// Known affine from local CAD coords to EPSG:5187 metres (scale + rotation + translation).
fn target_5187([x, y]: [f64; 2]) -> [f64; 2] {
    [200_100.0 + 2.0 * x - 0.5 * y, 450_200.0 + 0.5 * x + 2.0 * y]
}

fn square_gcps_5187() -> Vec<AlignPair> {
    [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]
        .into_iter()
        .map(|src| AlignPair { src, map: target_5187(src) })
        .collect()
}

fn settle_vector(app: &mut StrataAppState, done: impl Fn(&StrataAppState) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let ctx = egui::Context::default();
    while !done(app) && Instant::now() < deadline {
        app.poll_align_vector_task(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(done(app), "vector alignment worker did not settle: {}", app.status_left_message());
}

fn read_first_line_points(gpkg: &Path, table: &str) -> Vec<[f64; 2]> {
    let mut pts = Vec::new();
    read_table(gpkg, table, &[], &mut |row| {
        if let Shapes::Lines(lines) = row.shapes {
            if let Some(first) = lines.into_iter().next() {
                pts = first;
                return false;
            }
        }
        true
    })
    .expect("read aligned gpkg");
    pts
}

#[test]
fn align_vector_dxf_square_affine_apply_restore_and_save_gpkg() {
    let temp = tempfile::tempdir().expect("temp survey dir");
    let dxf_path = temp.path().join("site_cad.dxf");
    write_local_square_dxf(&dxf_path);
    let orig_dxf_bytes = std::fs::read(&dxf_path).expect("original dxf bytes");

    let mut app = StrataAppState::new_startup();
    assert_eq!(app.work_crs, WorkCrs::Epsg5187);
    app.survey_path = Some(temp.path().join("survey.gpkg"));
    assert!(app.add_user_dxf(&dxf_path, DxfCrsChoice::NoCoordinates).is_ok());

    let key = "user:site_cad";
    let orig_spec = app.ref_vectors.spec_of(key).expect("dxf spec").clone();
    app.right_inspector.selected_layer_key = Some(key.to_owned());
    app.handle_ribbon_click("정합");

    assert!(app.align_split_shown(), "vector align split must be active");
    assert!(!app.align.source_y_down(), "vector/CAD align must set source_y_down = false");
    assert!(!app.left_layers.entries.iter().find(|e| e.layer_key == key).unwrap().visible);

    app.align.pairs = square_gcps_5187();
    let report = app.align.report();
    let fit = report.affine.expect("4-pt affine fit");
    // Analytical 6-parameter affine over 4 exact points: residual bound < 1e-6 m (C++ test_georef.cpp).
    assert!(fit.rms_m < 1e-6 && report.max_residual < 1e-6, "residual too large: rms={}", fit.rms_m);
    let mid = fit.apply([50.0, 25.0]);
    let exp_mid = target_5187([50.0, 25.0]);
    assert!((mid[0] - exp_mid[0]).abs() < 1e-6 && (mid[1] - exp_mid[1]).abs() < 1e-6);

    // 1) Apply updates displayed map coordinates & pending view.
    app.apply_align_move().expect("apply vector align");
    settle_vector(&mut app, |a| a.align.applied);
    let applied_spec = app.ref_vectors.spec_of(key).expect("applied spec").clone();
    assert_ne!(applied_spec.file, orig_spec.file, "apply must not overwrite original file");
    assert!(app.left_layers.entries.iter().find(|e| e.layer_key == key).unwrap().visible);
    assert!(app.align.pending_view.is_some(), "apply must schedule map zoom");
    let applied_pts = read_first_line_points(&applied_spec.file, &applied_spec.table);
    assert_eq!(applied_pts.len(), 5);
    for (got, local) in applied_pts.iter().zip([[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0], [0.0, 0.0]]) {
        let exp = target_5187(local);
        assert!((got[0] - exp[0]).abs() < 1e-6 && (got[1] - exp[1]).abs() < 1e-6, "applied mismatch: {got:?} vs {exp:?}");
    }

    // 2) Restore reverts cleanly to original unaligned spec and clears pairs.
    let (ok, msg) = app.restore_align_originals();
    assert!(ok, "restore failed: {msg}");
    assert!(!app.align.applied && app.align.pairs.is_empty());
    assert_eq!(app.ref_vectors.spec_of(key), Some(&orig_spec), "restore must revert to original spec");

    // 3) Save writes <stem>_aligned.gpkg with valid EPSG:5187 WKT/SRS while original DXF stays untouched.
    app.align.pairs = square_gcps_5187();
    let _ = app.save_align_result();
    settle_vector(&mut app, |a| a.align.target_layer.is_none());

    let saved = temp.path().join("site_cad_aligned.gpkg");
    assert!(saved.is_file(), "expected {} to be written", saved.display());
    assert_eq!(app.ref_vectors.file_of(key), Some(saved.as_path()), "saved layer must stay mounted");
    assert!(app.left_layers.entries.iter().find(|e| e.layer_key == key).unwrap().visible);

    let saved_spec = app.ref_vectors.spec_of(key).unwrap();
    let facts = table_facts(&saved, &saved_spec.table).expect("read back saved gpkg facts");
    assert_eq!(facts.epsg, Some(5187), "output GPKG must be tagged with active work_crs EPSG:5187");
    assert_eq!(facts.rows, 1);
    let conn = rusqlite::Connection::open(&saved).expect("open gpkg sqlite");
    let wkt: String = conn
        .query_row("SELECT definition FROM gpkg_spatial_ref_sys WHERE srs_id = 5187", [], |r| r.get(0))
        .expect("EPSG:5187 row in gpkg_spatial_ref_sys");
    assert!(wkt.contains("5187") && wkt.contains("PROJCS"), "invalid EPSG:5187 WKT: {wkt}");

    let saved_pts = read_first_line_points(&saved, &saved_spec.table);
    for (got, local) in saved_pts.iter().zip([[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0], [0.0, 0.0]]) {
        let exp = target_5187(local);
        assert!((got[0] - exp[0]).abs() < 1e-6 && (got[1] - exp[1]).abs() < 1e-6, "saved mismatch: {got:?} vs {exp:?}");
    }
    assert_eq!(std::fs::read(&dxf_path).unwrap(), orig_dxf_bytes, "original DXF bytes must never change");
}

#[test]
fn align_vector_save_keeps_older_aligned_file_and_tags_5186_in_chosen_dir() {
    // Ported from target/cpp-ref/tests/test_align_tool.cpp:vectorSave_keepsAnOlderAlignedFile.
    let temp = tempfile::tempdir().expect("temp dir");
    let src_gpkg = temp.path().join("cad.gpkg");
    let cols = [("name", ColumnKind::Text), ("code", ColumnKind::Integer)];
    let layout = TableLayout { table: "cad", epsg: 5186, kind: ShapeKind::Lines, columns: &cols };
    let row = Row {
        shapes: Shapes::Lines(vec![vec![[0.0, 0.0], [10.0, 5.0]]]),
        cells: vec![Cell::Text("유구1".to_owned()), Cell::Integer(42)],
    };
    write_new_table(&src_gpkg, &layout, &mut std::iter::once(row)).expect("seed gpkg");
    let orig_bytes = std::fs::read(&src_gpkg).expect("orig gpkg bytes");

    let out_dir = temp.path().join("exports");
    std::fs::create_dir_all(&out_dir).expect("exports dir");
    let older = out_dir.join("cad_aligned.gpkg");
    std::fs::write(&older, b"older result").expect("seed older file");

    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.open_vector_file(&src_gpkg);
    app.start_align_session("user:cad");
    app.align.pairs = vec![
        AlignPair { src: [0.0, 0.0], map: [200_000.0, 450_000.0] },
        AlignPair { src: [10.0, 0.0], map: [200_100.0, 450_000.0] },
    ];
    let _ = app.save_align_vector_to_dir(Some(out_dir.clone()));
    settle_vector(&mut app, |a| a.align.target_layer.is_none());

    let saved = out_dir.join("cad_aligned_2.gpkg");
    assert!(saved.is_file(), "must allocate numbered sibling when _aligned.gpkg exists");
    assert_eq!(std::fs::read(&older).unwrap(), b"older result");
    assert_eq!(std::fs::read(&src_gpkg).unwrap(), orig_bytes, "original user GPKG must stay untouched");

    let facts = table_facts(&saved, "cad").expect("facts");
    assert_eq!(facts.epsg, Some(5186));
    let (mut got_cells, mut got_pt) = (Vec::new(), [0.0; 2]);
    read_table(&saved, "cad", &["name", "code"], &mut |r| {
        if let Shapes::Lines(ls) = r.shapes {
            got_pt = ls[0][1];
        }
        got_cells = r.cells;
        false
    })
    .expect("read attrs");
    // 2-pt Helmert (scale 10, no Y flip because source_y_down = false): (10,5) -> (200100, 450050).
    assert!((got_pt[0] - 200_100.0).abs() < 1e-6 && (got_pt[1] - 450_050.0).abs() < 1e-6, "2-pt Y-up mismatch: {got_pt:?}");
    assert_eq!(got_cells, vec![Cell::Text("유구1".to_owned()), Cell::Integer(42)]);
}

#[test]
fn align_vector_source_pane_renders_cad_header_and_picks_y_up_source_coords() {
    let temp = tempfile::tempdir().expect("temp dir");
    let dxf = temp.path().join("cad_pane.dxf");
    write_local_square_dxf(&dxf);

    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(temp.path().join("survey.gpkg"));
    app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).ok().expect("load dxf");
    app.start_align_session("user:cad_pane");

    let ctx = egui::Context::default();
    crate::gui_theme_fonts::configure_korean_fonts_and_theme(&ctx, &Default::default());
    let run_frame = |app: &mut StrataAppState, events: Vec<Event>| {
        { let mut out = ctx.run_pass(
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 700.0))), events, ..Default::default() },
            |ctx| {
                ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.render_map_tab_ui(ctx, ui)));
            },
        ); out.textures_delta.clear(); out }
    };
    let click = |app: &mut StrataAppState, at: Pos2| {
        run_frame(app, vec![Event::PointerMoved(at), Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() }]);
        run_frame(app, vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::default() }])
    };

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_cad_header = false;
    while Instant::now() < deadline {
        let out = run_frame(&mut app, vec![]);
        saw_cad_header |= out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("왼쪽 · CAD")));
        if saw_cad_header && app.align.vector.as_ref().is_some_and(|v| v.view.is_ready()) && app.align.ui_ref().is_some_and(|u| u.source_rect.is_some() && u.map_rect.is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(saw_cad_header, "vector source pane must display C++ CAD caption");
    let ui = app.align.ui_ref().expect("active vector ui");
    let (srect, mrect) = (ui.source_rect.expect("source rect"), ui.map_rect.expect("map rect"));

    // Clicking higher on screen (smaller screen Y) must produce strictly larger cartesian Y (Y-up).
    click(&mut app, Pos2::new(srect.center().x, srect.center().y - 40.0));
    let p_upper = app.align.pending_source.expect("upper source pick");
    click(&mut app, Pos2::new(srect.center().x, srect.center().y + 40.0));
    let p_lower = app.align.pending_source.expect("lower source pick");
    assert!(p_upper[1] > p_lower[1], "source pane must be cartesian Y-up: upper={p_upper:?} lower={p_lower:?}");

    app.home_map.viewport.center_xy = [200_000.0, 450_000.0];
    app.home_map.viewport.meters_per_pixel = 1.0;
    click(&mut app, mrect.center() + egui::vec2(25.0, -15.0));
    assert_eq!(app.align.pairs.len(), 1, "right map click must pair with pending vector source");
    assert_eq!(app.align.pairs[0].map, [200_025.0, 450_015.0]);
}

#[test]
fn align_vector_apply_then_save_and_close_without_save_discard_preview() {
    let temp = tempfile::tempdir().expect("temp dir");
    let dxf = temp.path().join("discard_me.dxf");
    write_local_square_dxf(&dxf);
    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(temp.path().join("survey.gpkg"));
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).is_ok());
    let key = "user:discard_me";
    let orig_spec = app.ref_vectors.spec_of(key).unwrap().clone();

    // Apply then Close without saving reverts to original and leaves no _aligned.gpkg.
    app.start_align_session(key);
    app.align.pairs = square_gcps_5187();
    app.apply_align_move().expect("apply");
    settle_vector(&mut app, |a| a.align.applied);
    app.stop_align_session();
    assert_eq!(app.ref_vectors.spec_of(key), Some(&orig_spec), "closing unsaved apply must revert to original");
    assert!(app.left_layers.entries.iter().find(|e| e.layer_key == key).unwrap().visible);
    assert!(!temp.path().join("discard_me_aligned.gpkg").exists());

    // Apply then Save persists _aligned.gpkg and keeps it active after session closes.
    app.start_align_session(key);
    app.align.pairs = square_gcps_5187();
    app.apply_align_move().expect("apply");
    settle_vector(&mut app, |a| a.align.applied);
    let _ = app.save_align_result();
    settle_vector(&mut app, |a| a.align.target_layer.is_none());
    let saved = temp.path().join("discard_me_aligned.gpkg");
    assert!(saved.is_file(), "apply->save must write _aligned.gpkg");
    assert_eq!(app.ref_vectors.file_of(key), Some(saved.as_path()));
}

#[test]
fn align_vector_rejects_singular_target_affine() {
    let temp = tempfile::tempdir().expect("temp dir");
    let dxf = temp.path().join("singular.dxf");
    write_local_square_dxf(&dxf);
    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(temp.path().join("survey.gpkg"));
    assert!(app.add_user_dxf(&dxf, DxfCrsChoice::NoCoordinates).is_ok());
    app.start_align_session("user:singular");
    assert!(app.align.vector.is_some(), "vector align session must be active");
    app.align.pairs = vec![
        AlignPair { src: [0.0, 0.0], map: [200_000.0, 450_000.0] },
        AlignPair { src: [100.0, 0.0], map: [200_000.0, 450_000.0] },
        AlignPair { src: [0.0, 50.0], map: [200_000.0, 450_000.0] },
    ];
    let err = app.apply_align_move().expect_err("singular/collapsed affine must be rejected");
    assert!(err.contains("변환"), "expected singular transform error, got: {err}");
}
