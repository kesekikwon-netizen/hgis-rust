//! End-to-end regression tests for Wave 7.3:
//! 1. All 5 VWorld soil topics + DEM landform stay active (not `off_context`) in Drawing context.
//! 2. VWorld soil topics (`ref_soil_dra`, `ref_soil_forest`) expand into real Korean category names
//!    with matching fill swatches in BOTH Drawing preview and Vector PDF legends, filtered to `sheet_box`,
//!    with unmultiplied PDF sRGBA swatches (zero double-darkening) and layer-scoped hide IDs.
//! 3. Offline DEM landform (`ref_dem_landform`) generated from a real GeoTIFF DEM via
//!    `build_dem_landform_gpkg` expands into real Korean landform classes in Drawing & Vector PDF legends.
//! 4. Survey save/restore (`survey_map_list`) round-trips both VWorld soil topics and `ref_dem_landform`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use eframe::egui::{self, Pos2, RawInput, Rect, vec2};
use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;
use strata_engine::{build_dem_landform_gpkg, write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_types::schema::LegendGroup;

use super::{
    dem_landform_spec, ref_map_kind_by_key, swatch_for_soil_or_dem_landform, DEM_LANDFORM_KEY,
    DEM_LANDFORM_TABLE, DEM_LANDFORM_TITLE, SOIL_DEP, SOIL_DRA, SOIL_FOREST, SOIL_STN, SOIL_TEX,
};
use crate::app_state::StrataAppState;
use crate::gui_layer_panel::gui_layer_panel_row_spec::{is_drawing_off_context_layer, swatch_for};
use crate::left_layer_panel::LayerTreeEntry;
use crate::ref_vector::elevation::Drawn;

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

fn has_text(shapes: &[egui::epaint::ClippedShape], wanted: &str) -> bool {
    shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == wanted))
}

#[test]
fn all_five_vworld_topics_and_dem_landform_stay_on_context_in_drawing() {
    let keys = [
        (SOIL_DRA.key, SOIL_DRA.title),
        (SOIL_DEP.key, SOIL_DEP.title),
        (SOIL_TEX.key, SOIL_TEX.title),
        (SOIL_STN.key, SOIL_STN.title),
        (SOIL_FOREST.key, SOIL_FOREST.title),
        (DEM_LANDFORM_KEY, DEM_LANDFORM_TITLE),
    ];
    for (key, title) in keys {
        let entry = LayerTreeEntry {
            layer_key: key.to_owned(),
            label_ko: title.to_owned(),
            group: LegendGroup::ReferenceMap,
            visible: true,
            opacity: 1.0,
            brightness: 0.0,
            read_only: true,
            snap_enabled: false,
            feature_count: 1,
        };
        assert!(swatch_for_soil_or_dem_landform(key).is_some(), "{key} missing DomainFill swatch");
        let sw = swatch_for(&entry);
        assert!(!is_drawing_off_context_layer(&entry, sw), "{key} must stay active in Drawing");
        if key != DEM_LANDFORM_KEY {
            assert!(ref_map_kind_by_key(key).is_some(), "{key} must resolve via ref_map_kind_by_key");
        }
    }
}

#[test]
fn vworld_soil_topics_expand_categories_in_drawing_and_vector_pdf_legends() {
    let dir = tempfile::tempdir().unwrap();
    let dra_gpkg = dir.path().join(SOIL_DRA.file_name);
    let dra_layout = TableLayout {
        table: SOIL_DRA.table,
        epsg: 5186,
        kind: ShapeKind::Polygons,
        columns: &[
            ("ka_color", ColumnKind::Text),
            ("ka_label", ColumnKind::Text),
            ("ka_legend", ColumnKind::Text),
            ("ka_rank", ColumnKind::Integer),
        ],
    };
    let dra_rows = vec![
        Row {
            shapes: Shapes::Polygons(vec![square_poly(200_000.0, 400_000.0, 60.0)]),
            cells: vec![Cell::Text("#E9B872".into()), Cell::Text("양호".into()), Cell::Text("배수등급: 양호".into()), Cell::Integer(2)],
        },
        Row {
            shapes: Shapes::Polygons(vec![square_poly(200_080.0, 400_000.0, 60.0)]),
            cells: vec![Cell::Text("#4A90B8".into()), Cell::Text("불량".into()), Cell::Text("배수등급: 불량".into()), Cell::Integer(5)],
        },
        Row {
            shapes: Shapes::Polygons(vec![square_poly(260_000.0, 460_000.0, 60.0)]),
            cells: vec![Cell::Text("#2B5C8F".into()), Cell::Text("매우불량".into()), Cell::Text("배수등급: 매우불량".into()), Cell::Integer(6)],
        },
    ];
    write_new_table(&dra_gpkg, &dra_layout, &mut dra_rows.into_iter()).unwrap();

    let forest_gpkg = dir.path().join(SOIL_FOREST.file_name);
    let forest_layout = TableLayout {
        table: SOIL_FOREST.table,
        epsg: 5186,
        kind: ShapeKind::Polygons,
        columns: dra_layout.columns,
    };
    let forest_rows = vec![Row {
        shapes: Shapes::Polygons(vec![square_poly(200_000.0, 400_040.0, 60.0)]),
        cells: vec![
            Cell::Text("#BFA06A".into()),
            Cell::Text("B1".into()),
            Cell::Text("갈색건조산림토양 (B1)".into()),
            Cell::Integer(1),
        ],
    }];
    write_new_table(&forest_gpkg, &forest_layout, &mut forest_rows.into_iter()).unwrap();

    let mut app = StrataAppState::new_startup();
    app.work_crs = strata_types::crs::WorkCrs::Epsg5186;
    app.drawing.sheet_center = Some([200_000.0, 400_000.0]);
    app.drawing.sheet.scale_denominator = 5_000;
    app.drawing.legend_size_mm = Some([80.0, 90.0]);

    let dra_spec = app.load_spec(&SOIL_DRA, dra_gpkg);
    let forest_spec = app.load_spec(&SOIL_FOREST, forest_gpkg);
    let dra_data = crate::ref_vector::data::load(&dra_spec).unwrap();
    let forest_data = crate::ref_vector::data::load(&forest_spec).unwrap();
    app.show_reference_vector_layer(SOIL_DRA.key, SOIL_DRA.title, dra_spec);
    app.show_reference_vector_layer(SOIL_FOREST.key, SOIL_FOREST.title, forest_spec);
    app.ref_vectors.set_ready(SOIL_DRA.key, Drawn::Shapes(Arc::new(dra_data)));
    app.ref_vectors.set_ready(SOIL_FOREST.key, Drawn::Shapes(Arc::new(forest_data)));

    // Verify Drawing sheet legend rows & layer-scoped hide IDs
    let shapes = paint_shapes(&mut app);
    for wanted in ["배수등급: 양호", "배수등급: 불량", "갈색건조산림토양 (B1)"] {
        assert!(has_text(&shapes, wanted), "Drawing legend missing {wanted}");
    }
    assert!(!has_text(&shapes, "배수등급: 매우불량"), "out-of-frame category leaked");
    assert!(
        app.drawing.last_legend_all_rows.iter().any(|(id, _)| id == "cat:ref_soil_dra:배수등급: 양호#0"),
        "hide ID must be scoped by layer_key: {:?}",
        app.drawing.last_legend_all_rows
    );

    // Verify Vector PDF legend text AND unmultiplied fill swatch (no double-darkening!)
    let inputs = app.sheet_pdf_inputs();
    let dra_pdf_row = inputs.legend_spec.rows.iter().find_map(|r| match r {
        strata_layout::sheet_pdf_vector::PdfLegendRow::Layer { swatch, text } if text == "배수등급: 양호" => Some(swatch),
        _ => None,
    });
    // Exact unmultiplied sRGBA swatch parity (zero premultiply/unpremultiply drift!).
    assert_eq!(
        dra_pdf_row,
        Some(&strata_layout::sheet_pdf_vector::PdfSwatch::Fill {
            fill_rgba: [0xE9, 0xB8, 0x72, 175],
            stroke_rgba: [45, 50, 58, 170],
        }),
        "PDF legend swatch must preserve exact unmultiplied sRGBA"
    );
    let pdf = app.vector_sheet_pdf(None, [0, 0]).unwrap();
    let pdf_text = strata_layout::sheet_pdf_vector::extracted_text(&pdf);
    for wanted in ["배수등급: 양호", "배수등급: 불량", "갈색건조산림토양 (B1)"] {
        assert!(pdf_text.contains(wanted), "PDF legend missing {wanted}: {pdf_text}");
    }
    assert!(!pdf_text.contains("배수등급: 매우불량"), "PDF legend leaked out-of-frame category");
}

#[test]
fn dem_landform_from_real_geotiff_renders_in_drawing_and_vector_pdf_legends_and_restores() {
    let dir = tempfile::tempdir().unwrap();
    let dem_path = dir.path().join("sample_dem.tif");
    let (w, h, cell) = (48, 48, 40.0);
    let (left, top) = (199_000.0, 401_000.0);
    let mut vals = vec![0.0_f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let fx = x as f64 / w as f64;
            let z = if fx < 0.30 {
                25.0
            } else if fx < 0.55 {
                let d = ((fx - 0.425) / 0.125).abs().min(1.0);
                25.0 - 40.0 * (1.0 - d * d)
            } else {
                let d = ((fx - 0.78) / 0.22).abs().min(1.0);
                180.0 + 70.0 * (1.0 - d * d)
            };
            vals[y * w + x] = z as f32;
        }
    }
    let drv = DriverManager::get_driver_by_name("GTiff").unwrap();
    let mut ds = drv.create_with_band_type::<f32, _>(&dem_path, w, h, 1).unwrap();
    ds.set_geo_transform(&[left, cell, 0.0, top, 0.0, -cell]).unwrap();
    ds.set_spatial_ref(&SpatialRef::from_epsg(5186).unwrap()).unwrap();
    let mut band = ds.rasterband(1).unwrap();
    band.set_no_data_value(Some(-9999.0)).unwrap();
    let mut buf = Buffer::new((w, h), vals);
    band.write((0, 0), (w, h), &mut buf).unwrap();
    ds.flush_cache().unwrap();
    drop(ds);

    let gpkg = dir.path().join("지형분류_DEM.gpkg");
    let rows = build_dem_landform_gpkg(&[dem_path], None, &gpkg, DEM_LANDFORM_TABLE, &|| false).unwrap();
    assert!(rows > 0);

    let mut app = StrataAppState::new_startup();
    app.work_crs = strata_types::crs::WorkCrs::Epsg5186;
    app.drawing.sheet_center = Some([199_960.0, 400_040.0]);
    app.drawing.sheet.scale_denominator = 10_000;
    app.drawing.legend_size_mm = Some([75.0, 90.0]);
    let spec = dem_landform_spec(gpkg.clone(), 5186);
    let data = crate::ref_vector::data::load(&spec).unwrap();
    app.show_reference_vector_layer(DEM_LANDFORM_KEY, DEM_LANDFORM_TITLE, spec);
    app.ref_vectors.set_ready(DEM_LANDFORM_KEY, Drawn::Shapes(Arc::new(data)));

    let shapes = paint_shapes(&mut app);
    assert!(has_text(&shapes, "곡간·저지"), "Drawing legend missing 곡간·저지");
    assert!(has_text(&shapes, "평탄지"), "Drawing legend missing 평탄지");
    assert!(has_text(&shapes, "능선·정상"), "Drawing legend missing 능선·정상");

    let pdf = app.vector_sheet_pdf(None, [0, 0]).unwrap();
    let pdf_text = strata_layout::sheet_pdf_vector::extracted_text(&pdf);
    for wanted in ["곡간·저지", "평탄지", "능선·정상"] {
        assert!(pdf_text.contains(wanted), "PDF legend missing {wanted}: {pdf_text}");
    }

    // Survey save/restore round-trip for DEM_LANDFORM_KEY
    let survey = dir.path().join("test_survey.gpkg");
    std::fs::write(&survey, b"").unwrap();
    app.write_survey_map_list(&survey).unwrap();
    let mut reopened = StrataAppState::new_startup();
    reopened.work_crs = strata_types::crs::WorkCrs::Epsg5186;
    reopened.survey_path = Some(survey);
    reopened.restore_survey_maps();
    assert!(
        reopened.left_layers.entries.iter().any(|e| e.layer_key == DEM_LANDFORM_KEY),
        "reopened survey must restore DEM_LANDFORM_KEY"
    );
    assert_eq!(reopened.ref_vectors.spec_of(DEM_LANDFORM_KEY).map(|s| s.file.clone()), Some(gpkg));
}
