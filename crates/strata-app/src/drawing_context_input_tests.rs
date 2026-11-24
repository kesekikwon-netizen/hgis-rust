//! Menu inputs from target/cpp-ref/src/app/KaDrawingStudio.cpp:318-350,3476-3531.
use super::popup_input_harness::Harness;
use crate::app_state::MainTab;
use crate::tab_drawing::SheetItem;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, Vec2};

#[path = "drawing_undo_input_tests.rs"]
mod undo;

fn start() -> Harness {
    let directory = tempfile::tempdir().expect("owned temporary survey");
    let file = directory.path().join("demo.gpkg");
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../samples/demo_survey/demo.gpkg"),
        &file,
    )
    .expect("tracked demo copy");
    let mut app = crate::app_state::StrataAppState::new_startup();
    app.vworld_api_key = crate::basemap_cadastral_jobs::CachedApiKey::with_reader_and_clock(
        std::sync::Arc::new(String::new),
        std::sync::Arc::new(std::time::Instant::now),
    );
    app.history_gis_key_reader = String::new;
    assert!(app.open_survey_gpkg(&file));
    assert_eq!(app.work_crs.auth_id(), "EPSG:5187");
    app.active_tab = MainTab::Map;
    app.home_map.viewport.meters_per_pixel = 0.05;
    app.start_edit_feature_poly();
    let c = app.home_map.viewport.center_xy;
    // A ten-metre square in work CRS EPSG:5187, target/cpp-ref/src/app/MainWindowUndo.cpp:325-363.
    for p in [
        c,
        [c[0] + 10.0, c[1]],
        [c[0] + 10.0, c[1] + 10.0],
        [c[0], c[1] + 10.0],
    ] {
        app.sketch_press(p);
    }
    assert_eq!(
        app.draw_sketch.points.len(),
        4,
        "fixture vertices exceed the 10-pixel capture tolerance"
    );
    app.sketch_finish();
    app.skip_feature_form();
    let mut h = Harness::new(app, directory);
    assert!(!h.app.undo_tables.is_empty(), "actual map edit history");
    h.app.active_tab = MainTab::Drawing;
    for _ in 0..4 {
        h.frame(vec![]);
    }
    h
}

fn map(h: &Harness) -> Rect {
    h.app.drawing.paper_on_screen.expect("painted sheet")[1]
}

fn item(h: &Harness, item: SheetItem) -> Rect {
    let (_, placed, moved) = h
        .app
        .drawing
        .item_rects
        .iter()
        .find(|(which, ..)| *which == item)
        .expect("painted item");
    placed.translate(*moved)
}

fn click_text(h: &mut Harness, title: &str) {
    let at = h.point_at(title);
    h.press(at, PointerButton::Primary);
}

fn click_menu(h: &mut Harness, title: &str) {
    let output = h.frame(vec![]);
    let at = output
        .shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == title => Some(t.pos + t.galley.size() * 0.5),
            _ => None,
        })
        .unwrap_or_else(|| panic!("visible menu action missing: {title}"));
    h.press(at, PointerButton::Primary);
}

fn text(h: &mut Harness, wanted: &str) -> bool {
    h.frame(vec![])
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == wanted))
}

fn key(h: &mut Harness, key: Key, modifiers: Modifiers) {
    for pressed in [true, false] {
        h.frame_with_modifiers(
            vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }],
            modifiers,
        );
    }
}

fn drag(h: &mut Harness, from: Pos2, by: Vec2) {
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    }]);
    h.frame(vec![Event::PointerMoved(from + by * 0.5)]);
    h.frame(vec![Event::PointerMoved(from + by)]);
    h.frame(vec![Event::PointerButton {
        pos: from + by,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]);
    h.frame(vec![]);
}

fn map_history(h: &Harness) -> (String, Vec<u8>) {
    let edits = format!(
        "{:?}|{:?}|{:?}",
        h.app.undo_tables,
        h.app.redo_tables,
        h.app
            .survey_tables
            .iter()
            .map(|t| &t.layer.features)
            .collect::<Vec<_>>()
    );
    (
        edits,
        std::fs::read(h.app.survey_path.as_ref().expect("owned survey")).expect("survey bytes"),
    )
}

#[test]
fn drawing_context_menu_map_actions_are_available_and_reentrant() {
    let mut h = start();
    let before = map_history(&h);
    for size in [[1680, 960], [800, 600]] {
        h.size = size;
        for _ in 0..3 {
            h.frame(vec![]);
        }
        let at = map(&h).center();
        h.press(at, PointerButton::Secondary);
        assert!(text(&mut h, "그린 것 가운데로"));
        assert!(!text(&mut h, "지도조정끝"));
        assert!(!text(&mut h, "점찍기 끝"));
        h.save(&format!("wu14-context-{}", size[0]));
        click_menu(&mut h, "지도 조정");
        assert!(h.app.drawing.map_adjust_active);
        h.press(at, PointerButton::Secondary);
        click_menu(&mut h, "지도 조정");
        assert!(
            h.app.drawing.map_adjust_active,
            "menu begins adjustment rather than toggling it off"
        );
        let scale = h.app.drawing.sheet.scale_denominator;
        h.app.drawing.sheet_center = Some([1.0, 2.0]); // EPSG:5187 metres, deliberately away from the survey.
        h.press(at, PointerButton::Secondary);
        click_menu(&mut h, "그린 것 가운데로");
        assert_ne!(h.app.drawing.sheet_center, Some([1.0, 2.0]));
        assert_eq!(h.app.drawing.sheet.scale_denominator, scale);
        assert!(h.app.drawing.map_adjust_active);
        h.press(at, PointerButton::Secondary);
        assert!(text(&mut h, "지도조정끝"));
        click_menu(&mut h, "지도조정끝");
        assert!(!h.app.drawing.map_adjust_active);
        assert_eq!(
            h.app.status_left_message(),
            "항목을 눌러 옮기거나, 모서리를 끌어 가로·세로를 바꾸세요."
        );
        assert_eq!(map_history(&h), before);
    }
}

#[test]
fn drawing_context_menu_coordinate_actions_preserve_points_until_chosen() {
    let mut h = start();
    let at = map(&h).center();
    click_text(&mut h, "좌표점");
    h.press(at, PointerButton::Primary);
    h.press(at + egui::vec2(25.0, 25.0), PointerButton::Primary);
    assert_eq!(h.app.drawing.coord_callouts.len(), 2);
    h.press(at, PointerButton::Secondary);
    assert_eq!(
        h.app.drawing.coord_callouts.len(),
        2,
        "opening the menu must not drop a point"
    );
    assert!(text(&mut h, "마지막 점 지우기"));
    assert!(text(&mut h, "점찍기 끝"));
    assert!(!text(&mut h, "그린 것 가운데로"));
    h.save("wu14-coordinate-menu");
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert_eq!(h.app.drawing.coord_callouts.len(), 2, "popup owns Ctrl+Z");
    click_menu(&mut h, "마지막 점 지우기");
    assert_eq!(h.app.drawing.coord_callouts.len(), 1);
    assert!(h.app.drawing.coord_callout_mode);
    h.press(at, PointerButton::Secondary);
    h.escape();
    assert!(
        h.app.drawing.coord_callout_mode,
        "Escape only closes the menu"
    );
    assert_eq!(h.app.drawing.coord_callouts.len(), 1);
    h.press(at, PointerButton::Secondary);
    click_menu(&mut h, "점찍기 끝");
    assert!(!h.app.drawing.coord_callout_mode);
    assert_eq!(h.app.drawing.coord_callouts.len(), 1);
}

#[test]
fn drawing_context_menu_is_restricted_to_map_and_dismisses_without_editing() {
    let mut h = start();
    let [paper, map] = h.app.drawing.paper_on_screen.expect("paper");
    let bare = Pos2::new(paper.left() + 2.0, paper.top() + 2.0);
    assert!(!map.contains(bare));
    h.press(bare, PointerButton::Secondary);
    assert!(!text(&mut h, "그린 것 가운데로"));
    click_text(&mut h, "좌표점");
    h.press(map.center(), PointerButton::Primary);
    h.press(map.center(), PointerButton::Secondary);
    assert!(text(&mut h, "점찍기 끝"));
    h.press(bare, PointerButton::Primary);
    assert!(!text(&mut h, "점찍기 끝"));
    assert_eq!(h.app.drawing.coord_callouts.len(), 1);
    assert!(h.app.drawing.coord_callout_mode);
}

#[test]
fn drawing_context_menu_empty_coordinate_delete_remains_available() {
    let mut h = start();
    let before = map_history(&h);
    let at = map(&h).center();
    click_text(&mut h, "좌표점");
    for _ in 0..2 {
        h.press(at, PointerButton::Secondary);
        click_menu(&mut h, "마지막 점 지우기");
        assert_eq!(h.app.status_left_message(), "지울 좌표점이 없습니다.");
        assert!(h.app.drawing.coord_callout_mode);
    }
    assert!(
        map_history(&h) == before,
        "empty coordinate action changed map edits or survey bytes"
    );
}

#[test]
fn drawing_context_menu_closes_when_a_modal_interrupts_the_sheet() {
    let mut h = start();
    let before = map_history(&h);
    let at = map(&h).center();
    h.press(at, PointerButton::Secondary);
    assert!(text(&mut h, "그린 것 가운데로"));
    h.app.modals.active = Some(crate::dialogs_modal::ActiveModalDialog::PaperSetup);
    h.frame(vec![]);
    assert!(
        !text(&mut h, "그린 것 가운데로"),
        "a sheet menu must not remain active behind a modal"
    );
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(
        map_history(&h) == before,
        "modal interruption changed map history or survey bytes"
    );
}

#[test]
fn drawing_context_menu_owns_delete_and_backspace_until_closed() {
    let mut h = start();
    let before = map_history(&h);
    let at = map(&h).center();
    click_text(&mut h, "좌표점");
    h.press(at, PointerButton::Primary);
    h.press(at, PointerButton::Secondary);
    for k in [Key::Delete, Key::Backspace] {
        key(&mut h, k, Modifiers::NONE);
        assert_eq!(h.app.drawing.coord_callouts.len(), 1, "menu must own {k:?}");
    }
    h.escape();
    key(&mut h, Key::Delete, Modifiers::NONE);
    assert!(h.app.drawing.coord_callouts.is_empty());
    assert_eq!(map_history(&h), before);
}
