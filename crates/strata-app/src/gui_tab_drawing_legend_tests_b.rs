//! Regression tests for geology/soil/DEM layout legends, heritage badge size,
//! heritage shape-colored legend text, independent heritage font size, and 1:5,000 name default.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use eframe::egui::{self, Color32, Pos2, RawInput, Rect, vec2};
use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_types::schema::{DomainLayerKey, LegendGroup};

use crate::app_state::StrataAppState;
use crate::gui_layer_panel::gui_layer_panel_row_spec::{is_drawing_off_context_layer, SwatchKind};
use crate::left_layer_panel::LayerTreeEntry;
use crate::ref_vector::data::{HeightRamp, LoadSpec, Look};
use crate::ref_vector::elevation::Drawn;
use crate::ref_vector::map::{GEOLOGY, SOIL};

fn square_poly(cx: f64, cy: f64, half: f64) -> Vec<Vec<[f64; 2]>> {
    vec![vec![
        [cx - half, cy - half],
        [cx + half, cy - half],
        [cx + half, cy + half],
        [cx - half, cy + half],
        [cx - half, cy - half],
    ]]
}

fn paint_shapes(app: &mut StrataAppState) -> Vec<egui::epaint::ClippedShape> {
    let ctx = egui::Context::default();
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 900.0))), ..Default::default() };
    let mut out = ctx.run_pass(raw, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_drawing_sheet(ui)));
    });
    out.textures_delta.clear();
    out.shapes
}

fn find_text<'a>(shapes: &'a [egui::epaint::ClippedShape], wanted: &str) -> Option<&'a egui::epaint::TextShape> {
    shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text() == wanted => Some(t),
        _ => None,
    })
}

#[test]
fn geology_and_soil_legends_expand_to_real_formation_and_soil_names_in_frame() {
    let dir = tempfile::tempdir().unwrap();
    let geo_gpkg = dir.path().join("지질도_KIGAM.gpkg");
    let geo_layout = TableLayout {
        table: "geology_map",
        epsg: 5187,
        kind: ShapeKind::Polygons,
        columns: &[
            ("기호", ColumnKind::Text),
            ("지층", ColumnKind::Text),
            ("시대", ColumnKind::Text),
            ("era_class", ColumnKind::Text),
            ("ka_color", ColumnKind::Text),
        ],
    };
    let geo_rows = vec![
        Row {
            shapes: Shapes::Polygons(vec![square_poly(200_000.0, 400_000.0, 40.0)]),
            cells: vec![
                Cell::Text("Kbg".into()),
                Cell::Text("불국사화강암".into()),
                Cell::Text("백악기".into()),
                Cell::Text("백악기".into()),
                Cell::Text("#7FC64E".into()),
            ],
        },
        Row {
            shapes: Shapes::Polygons(vec![square_poly(200_020.0, 400_000.0, 30.0)]),
            cells: vec![
                Cell::Text("Qa".into()),
                Cell::Text("충적층".into()),
                Cell::Text("제4기".into()),
                Cell::Text("제4기".into()),
                Cell::Text("#F9F97F".into()),
            ],
        },
        Row {
            shapes: Shapes::Polygons(vec![square_poly(250_000.0, 450_000.0, 30.0)]),
            cells: vec![
                Cell::Text("Jgr".into()),
                Cell::Text("화면밖화강암".into()),
                Cell::Text("쥐라기".into()),
                Cell::Text("쥐라기".into()),
                Cell::Text("#34B2C9".into()),
            ],
        },
    ];
    write_new_table(&geo_gpkg, &geo_layout, &mut geo_rows.into_iter()).unwrap();

    let soil_gpkg = dir.path().join("토양도_흙토람.gpkg");
    let soil_layout = TableLayout {
        table: "soil_map",
        epsg: 5187,
        kind: ShapeKind::Polygons,
        columns: &[("soil_type_geo", ColumnKind::Text), ("ka_color", ColumnKind::Text), ("ka_label", ColumnKind::Text)],
    };
    let soil_rows = vec![
        Row {
            shapes: Shapes::Polygons(vec![square_poly(200_000.0, 400_000.0, 50.0)]),
            cells: vec![Cell::Text("01".into()), Cell::Text("#8B7355".into()), Cell::Text("산악".into())],
        },
        Row {
            shapes: Shapes::Polygons(vec![square_poly(200_010.0, 400_010.0, 40.0)]),
            cells: vec![Cell::Text("04".into()), Cell::Text("#A4B876".into()), Cell::Text("곡간".into())],
        },
    ];
    write_new_table(&soil_gpkg, &soil_layout, &mut soil_rows.into_iter()).unwrap();

    let mut app = StrataAppState::new_startup();
    app.drawing.sheet_center = Some([200_000.0, 400_000.0]);
    app.drawing.sheet.scale_denominator = 5_000;
    app.drawing.legend_size_mm = Some([70.0, 90.0]);
    let geo_spec = app.load_spec(&GEOLOGY, geo_gpkg);
    let soil_spec = app.load_spec(&SOIL, soil_gpkg);
    let geo_data = crate::ref_vector::data::load(&geo_spec).unwrap();
    let soil_data = crate::ref_vector::data::load(&soil_spec).unwrap();
    app.show_reference_vector_layer(GEOLOGY.key, GEOLOGY.title, geo_spec);
    app.show_reference_vector_layer(SOIL.key, SOIL.title, soil_spec);
    app.ref_vectors.set_ready(GEOLOGY.key, Drawn::Shapes(Arc::new(geo_data)));
    app.ref_vectors.set_ready(SOIL.key, Drawn::Shapes(Arc::new(soil_data)));

    let shapes = paint_shapes(&mut app);
    assert!(find_text(&shapes, "충적층").is_some(), "geology Quaternary unit missing");
    assert!(find_text(&shapes, "불국사화강암").is_some(), "geology Cretaceous unit missing");
    assert!(find_text(&shapes, "화면밖화강암").is_none(), "out-of-frame geology unit leaked");
    assert!(find_text(&shapes, "산악지").is_some(), "soil official name 산악지 missing");
    assert!(find_text(&shapes, "곡간지/선상지").is_some(), "soil official name 곡간지/선상지 missing");

    let pdf = app.vector_sheet_pdf(None, [0, 0]).unwrap();
    let pdf_text = strata_layout::sheet_pdf_vector::extracted_text(&pdf);
    for wanted in ["충적층", "불국사화강암", "산악지", "곡간지/선상지"] {
        assert!(pdf_text.contains(wanted), "PDF legend missing {wanted}: {pdf_text}");
    }
    assert!(!pdf_text.contains("화면밖화강암"), "PDF legend leaked out-of-frame unit");
}

#[test]
fn dem_legend_is_active_in_drawing_and_paints_elevation_ramp() {
    let mut app = StrataAppState::new_startup();
    let entry = LayerTreeEntry {
        layer_key: crate::topo_download::dem::DEM_KEY.to_owned(),
        label_ko: "국토지리원 DEM".to_owned(),
        group: LegendGroup::ReferenceMap,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: true,
        snap_enabled: false,
        feature_count: 0,
    };
    assert!(!is_drawing_off_context_layer(&entry, SwatchKind::RasterChecker), "DEM must stay active in Drawing");
    app.show_reference_vector_layer(
        crate::topo_download::dem::DEM_KEY,
        "국토지리원 DEM",
        LoadSpec {
            file: std::path::PathBuf::from("dummy-dem"),
            table: String::new(),
            work_epsg: 5187,
            look: Look::Heights { ramp: HeightRamp::Lowland },
            label: None,
        },
    );
    app.drawing.legend_size_mm = Some([65.0, 90.0]);
    let shapes = paint_shapes(&mut app);
    assert!(find_text(&shapes, "해발높이 (m)").is_some(), "DEM header missing in sheet legend");
    assert!(find_text(&shapes, "비선형 눈금").is_some(), "DEM note missing in sheet legend");
    let pdf = app.vector_sheet_pdf(None, [0, 0]).unwrap();
    let pdf_text = strata_layout::sheet_pdf_vector::extracted_text(&pdf);
    assert!(pdf_text.contains("해발높이 (m)") && pdf_text.contains("2000"), "PDF DEM legend missing: {pdf_text}");
}

#[test]
fn heritage_legend_uses_shape_color_readable_badges_and_independent_font_size() {
    let dir = tempfile::tempdir().unwrap();
    let her_gpkg = dir.path().join("buried_heritage_area-00.gpkg");
    let her_layout = TableLayout {
        table: strata_refmap::heritage::TABLE,
        epsg: 5187,
        kind: ShapeKind::Polygons,
        columns: &[(strata_refmap::heritage::NAME_COLUMN, ColumnKind::Text)],
    };
    let her_rows = vec![
        Row {
            shapes: Shapes::Polygons(vec![square_poly(200_000.0, 400_000.0, 40.0)]),
            cells: vec![Cell::Text("대구 동촌 유적추정지".into())],
        },
        Row {
            shapes: Shapes::Polygons(vec![square_poly(200_900.0, 400_000.0, 40.0)]),
            cells: vec![Cell::Text("반경안 페이지안 유적".into())],
        },
        Row {
            // 1,200 m north: inside A4 Portrait 1:10,000 frame (±1,245 m N-S), outside 1 km radius (edge ±50 m)!
            shapes: Shapes::Polygons(vec![square_poly(200_000.0, 401_200.0, 40.0)]),
            cells: vec![Cell::Text("일킬로밖 페이지안 유적".into())],
        },
    ];
    write_new_table(&her_gpkg, &her_layout, &mut her_rows.into_iter()).unwrap();

    let mut app = StrataAppState::new_startup();
    crate::ref_vector::map::tests::draw_survey_area(&mut app, [200_000.0, 400_000.0], 5187);
    app.drawing.sheet_center = Some([200_000.0, 400_000.0]);
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    let key = "ref_heritage:buried_heritage_area:매장유산유존지역";
    let blue = [0x2E, 0x86, 0xC1];
    app.show_reference_vector_layer(
        key,
        "매장유산유존지역",
        LoadSpec {
            file: her_gpkg,
            table: strata_refmap::heritage::TABLE.to_owned(),
            work_epsg: 5187,
            look: Look::Polygons { stroke: [blue[0], blue[1], blue[2], 255], width_mm: 0.45, fill: crate::ref_vector::data::PolygonFill::None },
            label: None,
        },
    );
    // At 1:10,000 (> 5,000), numbered site row appears.
    app.drawing.sheet.scale_denominator = 10_000;
    app.drawing.sheet.legend_font_pt = 9;
    app.drawing.sheet.legend_heritage_font_pt = 9;
    app.drawing.legend_size_mm = Some([95.0, 80.0]);
    let mut s1 = paint_shapes(&mut app);
    for _ in 0..40 {
        if !app.sheet_numbers.is_busy() && !app.drawing.legend_badges.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        s1 = paint_shapes(&mut app);
    }
    let survey_1 = find_text(&s1, "조사구역").expect("survey row").galley.size().y;
    let heritage_1_shape = find_text(&s1, "대구 동촌 유적추정지").expect("heritage row");
    assert!(find_text(&s1, "반경안 페이지안 유적").is_some(), "site 900m away within 1km must appear in legend");
    assert!(find_text(&s1, "일킬로밖 페이지안 유적").is_none(), "site 1.2km away inside page frame must be excluded by 1km limit");
    let heritage_1 = heritage_1_shape.galley.size().y;
    let text_color = heritage_1_shape.galley.job.sections[0].format.color;
    assert_eq!(text_color, Color32::from_rgb(blue[0], blue[1], blue[2]), "heritage legend text must match shape color");

    // Increasing only legend_heritage_font_pt grows heritage row and badge without altering general rows or window size.
    app.drawing.sheet.legend_heritage_font_pt = 16;
    let s2 = paint_shapes(&mut app);
    let survey_2 = find_text(&s2, "조사구역").expect("survey row 2").galley.size().y;
    let heritage_2 = find_text(&s2, "대구 동촌 유적추정지").expect("heritage row 2").galley.size().y;
    assert!((survey_2 - survey_1).abs() < 0.5, "general row height must stay independent of heritage font pt");
    assert!(heritage_2 > heritage_1 * 1.4, "heritage font pt=16 must grow heritage label: {heritage_1} -> {heritage_2}");
    let legend_card = s2.iter().find_map(|c| match &c.shape {
        egui::Shape::Rect(r) if r.fill == Color32::from_rgba_unmultiplied(255, 255, 255, 245) => Some(r.rect),
        _ => None,
    }).expect("legend card rect");
    let badge_radius = s2.iter().find_map(|c| match &c.shape {
        egui::Shape::Circle(circle)
            if circle.fill == Color32::from_rgb(blue[0], blue[1], blue[2]) && legend_card.contains(circle.center) =>
        {
            Some(circle.radius)
        }
        _ => None,
    }).expect("heritage number badge circle inside legend");
    assert!(
        badge_radius * 2.0 >= heritage_2 * 1.1,
        "badge diameter ({}) must be readable relative to heritage text ({heritage_2})",
        badge_radius * 2.0
    );

    // Default DrawingSheet has show_site_names_under_5000 = true: at <= 1:5,000, site name renders on the map
    // while the legend collapses numbered sites to unique kind names in the kind's shape color.
    assert!(app.drawing.sheet.show_site_names_under_5000);
    app.drawing.sheet.scale_denominator = 5_000;
    let mut s3 = paint_shapes(&mut app);
    for _ in 0..40 {
        if !app.sheet_numbers.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        s3 = paint_shapes(&mut app);
    }
    let legend_card_3 = s3.iter().find_map(|c| match &c.shape {
        egui::Shape::Rect(r) if r.fill == Color32::from_rgba_unmultiplied(255, 255, 255, 245) => Some(r.rect),
        _ => None,
    }).expect("legend card rect at 1:5,000");
    let site_in_legend = s3.iter().any(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text() == "대구 동촌 유적추정지" => legend_card_3.contains(t.pos),
        _ => false,
    });
    assert!(!site_in_legend, "numbered site row must collapse out of legend at 1:5,000");
    let site_on_map = s3.iter().any(|c| match &c.shape {
        egui::Shape::Text(t) if t.galley.text() == "대구 동촌 유적추정지" => !legend_card_3.contains(t.pos),
        _ => false,
    });
    assert!(site_on_map, "heritage site name must appear on the map at 1:5,000");
    let kind_shape = find_text(&s3, "매장유산유존지역").expect("kind row at 1:5,000");
    assert_eq!(kind_shape.galley.job.sections[0].format.color, Color32::from_rgb(blue[0], blue[1], blue[2]));
}
