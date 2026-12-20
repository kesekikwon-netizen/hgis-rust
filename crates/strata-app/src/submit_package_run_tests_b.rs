//! S3-15a TDD tests for submit package sheet PDF when Drawing tab is closed/reopened,
//! rendered reference backdrop in `조사도면.pdf`, and honest `README_submit.txt` metadata.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_refmap::heritage::{CODE_COLUMN, DATASETS, NAME_COLUMN, TABLE};
use strata_refmap::heritage_load::Loaded;

use super::{opened, run_package};
use crate::app_state::{MainTab, StrataAppState};

fn make_heritage_gpkg(dir: &Path, center_5187: [f64; 2]) -> Loaded {
    let file = dir.join("국가지정유산.gpkg");
    let layout = TableLayout {
        table: TABLE,
        epsg: 5187,
        kind: ShapeKind::Polygons,
        columns: &[(NAME_COLUMN, ColumnKind::Text), (CODE_COLUMN, ColumnKind::Text)],
    };
    let (x, y, h) = (center_5187[0], center_5187[1], 40.0);
    let ring = vec![
        [x - h, y - h],
        [x + h, y - h],
        [x + h, y + h],
        [x - h, y + h],
        [x - h, y - h],
    ];
    let row = Row {
        shapes: Shapes::Polygons(vec![vec![ring]]),
        cells: vec![Cell::Text("테스트 유적".to_owned()), Cell::Text("11".to_owned())],
    };
    write_new_table(&file, &layout, &mut std::iter::once(row)).expect("heritage gpkg");
    Loaded {
        title: "국가지정유산".to_owned(),
        file,
        sites: 1,
        kind: ShapeKind::Polygons,
        named: true,
    }
}

/// P0-1: composing a working sheet, closing the Drawing tab `×`, or saving and reopening the
/// survey must STILL emit `조사도면.pdf` (`LayoutService.cpp:1168-1232`).
#[test]
fn composed_sheet_emits_pdf_when_drawing_tab_is_closed_and_after_reopen() {
    let dir = tempfile::tempdir().expect("temp");
    let mut app = opened(dir.path());
    let survey_path = app.survey_path.clone().expect("survey");

    app.open_studio_tab(MainTab::Drawing);
    app.drawing.title_ko = "닫힌탭배치도".to_owned();
    app.pick_sheet_scale(5_000);
    app.close_studio_tab(MainTab::Drawing);
    assert!(!app.open_studio_tabs.contains(&MainTab::Drawing));

    let out_closed_parent = dir.path().join("out_closed");
    std::fs::create_dir(&out_closed_parent).expect("parent");
    let out_closed = run_package(&mut app, &out_closed_parent);
    let pdf_closed = std::fs::read(out_closed.join("조사도면.pdf")).expect("PDF must emit when tab closed");
    assert!(pdf_closed.starts_with(b"%PDF-1.4"));
    let text = strata_layout::sheet_pdf_vector::extracted_text(&pdf_closed);
    assert!(text.contains("닫힌탭배치도"), "{text}");
    assert!(text.contains("축척 1 : 5000"), "{text}");
    let readme_closed =
        String::from_utf8(std::fs::read(out_closed.join("README_submit.txt")).expect("readme")).expect("utf-8");
    assert!(!readme_closed.contains("(unknown)"), "{readme_closed}");
    assert!(readme_closed.contains("위성지도 (VWorld)") && readme_closed.contains("api.vworld.kr"), "{readme_closed}");
    assert!(readme_closed.contains("연속지적도 (VWorld WMS)"), "{readme_closed}");

    // Save `.strata-sheets.json` and reopen in a clean app without opening Drawing tab.
    assert!(app.save_survey_project(), "save survey + sheet sidecar");
    let mut reopened = StrataAppState::new_startup();
    assert!(reopened.open_survey_gpkg(&survey_path));
    assert!(!reopened.open_studio_tabs.contains(&MainTab::Drawing));
    assert!(reopened.drawing.user_composed, "sidecar must restore user_composed");

    let out_reopened_parent = dir.path().join("out_reopened");
    std::fs::create_dir(&out_reopened_parent).expect("parent");
    let out_reopened = run_package(&mut reopened, &out_reopened_parent);
    let pdf_reopened =
        std::fs::read(out_reopened.join("조사도면.pdf")).expect("PDF must emit after reopen");
    assert!(pdf_reopened.starts_with(b"%PDF-1.4"));
    let text2 = strata_layout::sheet_pdf_vector::extracted_text(&pdf_reopened);
    assert!(text2.contains("닫힌탭배치도"), "{text2}");
}

/// P0-2 + P1-1: submit `조사도면.pdf` includes the rendered offscreen map backdrop JPEG when
/// reference layers are loaded (offline, zero HTTP), and `README_submit.txt` lists real
/// `reference_lines` without literal `(unknown)`.
#[test]
fn submit_pdf_includes_reference_backdrop_and_readme_lists_real_refs_without_unknown() {
    let dir = tempfile::tempdir().expect("temp");
    let mut app = opened(dir.path());
    // Turn off default online basemaps so the test proves local reference vectors trigger backdrop
    // rendering cleanly offline without depending on any user tile cache.
    app.home_map.real_survey.layer_visible.insert("위성지도 (VWorld)".to_owned(), false);
    app.home_map.real_survey.layer_visible.insert("연속지적도 (VWorld WMS)".to_owned(), false);

    let center = app.sheet_map_center();
    let heritage = make_heritage_gpkg(dir.path(), center);
    app.show_heritage_layers(&DATASETS[0], &[heritage]);

    app.open_studio_tab(MainTab::Drawing);
    app.drawing.title_ko = "참조배경도면".to_owned();
    app.pick_sheet_scale(5_000);
    app.close_studio_tab(MainTab::Drawing);

    let parent = dir.path().join("out");
    std::fs::create_dir(&parent).expect("parent");
    let out = run_package(&mut app, &parent);

    let pdf = std::fs::read(out.join("조사도면.pdf")).expect("조사도면.pdf");
    assert!(pdf.starts_with(b"%PDF-1.4"));
    assert!(
        pdf.windows(10).any(|w| w == b"/DCTDecode"),
        "submit PDF must embed rendered map backdrop JPEG when reference layers are visible"
    );
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("/Im0 Do"), "backdrop image XObject must be drawn inside map frame");
    assert!(raw.contains(" m") && raw.contains(" l"), "vector survey paths must remain vector");
    let text = strata_layout::sheet_pdf_vector::extracted_text(&pdf);
    assert!(text.contains("참조배경도면"), "{text}");

    let readme =
        String::from_utf8(std::fs::read(out.join("README_submit.txt")).expect("readme")).expect("utf-8");
    assert!(!readme.contains("(unknown)"), "README must not contain literal (unknown):\n{readme}");
    let expected_app = format!("app: Strata {}", env!("CARGO_PKG_VERSION"));
    assert!(readme.contains(&expected_app), "missing {expected_app} in:\n{readme}");
    assert!(
        readme.contains("국가지정유산") && readme.contains("국가유산 공간정보(인트라넷에서 받음)"),
        "README reference_data must describe visible heritage layer:\n{readme}"
    );
    assert!(
        !readme.contains("위성지도 (VWorld)"),
        "unchecked basemap must not appear in reference_data:\n{readme}"
    );
    assert!(
        !readme.contains("- 없음"),
        "README must not say - 없음 when reference layers are visible:\n{readme}"
    );
}
