//! TDD tests for `WU-D4-05` (`W-H1`) buffer nearby heritage Excel export E2E.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Read;
use std::path::Path;

use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_refmap::heritage::{DATASETS, TABLE};
use strata_types::crs::CrsCode;

use crate::app_state::{MainTab, StrataAppState};
use crate::ref_vector::data::{LoadSpec, Look, PolygonFill};

fn opened_demo(dir: &Path) -> StrataAppState {
    let path = dir.join("demo.gpkg");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"),
        &path,
    )
    .expect("copy demo");
    let mut app = StrataAppState::new_startup();
    app.open_survey_gpkg(&path);
    app.active_tab = MainTab::Map;
    app
}

fn attach_heritage_layer(app: &mut StrataAppState, dir: &Path) {
    // Place one point 200 m north of demo survey area centroid in work CRS (EPSG:5187).
    let work_epsg = CrsCode::from(app.work_crs).epsg_number();
    let area = app
        .survey_tables
        .iter()
        .find(|t| t.table == "survey_area")
        .expect("survey_area");
    let parts = strata_storage::gpkg_wkt::wkt_to_parts(&area.layer.features[0].wkt_geom).expect("wkt");
    let tr = strata_engine::Transformer::new(area.srs_id as u32, work_epsg).expect("proj");
    let raw_pt = match &parts[0] {
        strata_storage::wkb_codec::WkbGeometry::Polygon(rings) => rings[0][0],
        other => panic!("expected polygon, got {other:?}"),
    };
    let first_pt = tr.transform(raw_pt).expect("transform");

    let gpkg = dir.join("heritage_buried.gpkg");
    let layout = TableLayout {
        table: TABLE,
        epsg: work_epsg,
        kind: ShapeKind::Points,
        columns: &[
            ("유적명", ColumnKind::Text),
            ("유산코드", ColumnKind::Text),
            ("보고서명", ColumnKind::Text),
            ("시대", ColumnKind::Text),
        ],
    };
    let rows = vec![Row {
        shapes: Shapes::Points(vec![[first_pt[0], first_pt[1] + 250.0]]),
        cells: vec![
            Cell::Text("테스트 <유적> & 1호".to_owned()),
            Cell::Text("HC-77".to_owned()),
            Cell::Text("테스트 보고서".to_owned()),
            Cell::Text("삼국시대".to_owned()),
        ],
    }];
    write_new_table(&gpkg, &layout, &mut rows.into_iter()).expect("write heritage gpkg");

    let dataset = &DATASETS[2]; // 매장유산유존지역
    let key = format!("{}{}:테스트유존", crate::heritage_run::KEY_PREFIX, dataset.key);
    app.show_reference_vector_layer(
        &key,
        "매장유산유존지역 · 테스트",
        LoadSpec {
            file: gpkg,
            table: TABLE.to_owned(),
            work_epsg,
            look: Look::Polygons {
                stroke: [46, 134, 193, 255],
                width_mm: 0.35,
                fill: PolygonFill::None,
            },
            label: None,
        },
    );
}

#[test]
fn buffer_excel_collects_and_exports_valid_xlsx_and_updates_status() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = opened_demo(dir.path());
    attach_heritage_layer(&mut app, dir.path());
    app.run_site_buffer(500);
    assert_eq!(app.active_nearby_max_radius_m(), 500.0);

    let out = dir.path().join("out_nearby.xlsx");
    let ok = app.export_nearby_heritage_excel_with(|_title, _dir, _suggest| Some(out.clone()));
    assert!(ok, "export should succeed");
    assert!(out.exists(), "xlsx file should be written");
    assert!(app.field_error.is_none());
    assert!(app.status_left_message().contains("엑셀 저장 완료"));

    let mut arch = zip::ZipArchive::new(std::fs::File::open(&out).expect("open")).expect("zip");
    let mut sheet = String::new();
    arch.by_name("xl/worksheets/sheet1.xml")
        .expect("sheet1")
        .read_to_string(&mut sheet)
        .expect("read");
    assert!(sheet.contains("테스트 &lt;유적&gt; &amp; 1호"));
    assert!(sheet.contains("HC-77"));
    assert!(sheet.contains("삼국시대"));
}

#[test]
fn buffer_excel_cancel_leaves_state_and_files_untouched() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = opened_demo(dir.path());
    attach_heritage_layer(&mut app, dir.path());
    let prev_status = app.status_left_message().to_owned();

    let ok = app.export_nearby_heritage_excel_with(|_, _, _| None);
    assert!(!ok);
    assert!(app.field_error.is_none());
    assert_eq!(app.status_left_message(), prev_status);
}

#[test]
fn buffer_excel_without_heritage_shows_three_part_field_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut app = opened_demo(dir.path());
    let ok = app.export_nearby_heritage_excel_to(&dir.path().join("never.xlsx"));
    assert!(!ok);
    assert!(!dir.path().join("never.xlsx").exists());
    let err = app.field_error.as_ref().expect("FieldError must be shown");
    assert_eq!(err.title, "주변유적 엑셀 내보내기");
    assert!(err.why.contains("주변유적(유산) 레이어가 없습니다"));
}

#[test]
fn buffer_excel_subtoolbar_button_is_enabled() {
    use eframe::egui::{self, Pos2, RawInput, Rect};
    let mut app = StrataAppState::new_startup();
    app.ribbon.sub_mode = crate::ribbon::SubToolsMode::Buffer;
    app.ribbon.sub_toolbar_visible = true;
    app.ribbon.sub_toolbar_origin = Some(Rect::from_min_size(Pos2::new(10.0, 10.0), egui::vec2(60.0, 24.0)));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut disabled = None;
    for _ in 0..2 {
        let mut out = ctx.run_pass(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 200.0))),
                ..RawInput::default()
            },
            |ctx| {
                ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
                    app.paint_ribbon_sub_toolbar(ctx, ui);
                }));
            },
        ); out.textures_delta.clear();
        if let Some(update) = out.platform_output.accesskit_update {
            for (_, node) in &update.nodes {
                if node.label() == Some("엑셀 내보내기") {
                    disabled = Some(node.is_disabled());
                }
            }
        }
    }
    assert_eq!(disabled, Some(false), "버퍼 엑셀 내보내기 버튼이 활성화되어야 합니다");
}
