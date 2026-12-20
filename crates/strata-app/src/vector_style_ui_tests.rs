//! WU-15 routing regression from target/cpp-ref/src/app/MainWindowEditing.cpp:434-610.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::{app_state::StrataAppState, menu_popup::MenuPick};
use eframe::egui::{self, Event, Key, Modifiers, Pos2, RawInput, Rect, Vec2};

#[test]
fn survey_polygon_style_opens_vector_controls() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.gpkg");
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../samples/demo_survey/demo.gpkg"),
        &path,
    )
    .unwrap();
    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&path));
    app.run_layer_menu_action(
        Some("feature_poly"),
        &MenuPick {
            id: "layer.style",
            value: String::new(),
        },
    );
    let ctx = egui::Context::default();
    let mut text = String::new();
    for _ in 0..3 {
        let mut out = ctx.run_pass(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 850.0))),
                ..Default::default()
            },
            |ctx| {
                crate::dialogs_modal::render_active_modal_dialogs(&mut app, ctx);
            },
        ); out.textures_delta.clear();
        for shape in &out.shapes {
            collect_text(&shape.shape, &mut text);
        }
    }
    for label in [
        "도형 색",
        "채우기 없음 (외곽선만)",
        "외곽선 없음",
        "점선",
        "종류별 자동 색",
        "시대색·종류 무늬",
    ] {
        assert!(
            text.contains(label),
            "missing vector control {label:?}: {text}"
        );
    }
    let row = app
        .left_layers
        .entries
        .iter_mut()
        .find(|e| e.layer_key == "feature_poly")
        .unwrap();
    row.layer_key = "reference_line".into();
    row.group = strata_types::schema::LegendGroup::ReferenceMap;
    app.run_layer_menu_action(
        Some("reference_line"),
        &MenuPick {
            id: "layer.style",
            value: String::new(),
        },
    );
    assert_eq!(
        app.modals.active,
        Some(crate::dialogs_modal::ActiveModalDialog::LineColor)
    );
}

fn collect_text(s: &egui::Shape, out: &mut String) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, out)),
        egui::Shape::Text(t) => {
            out.push_str(t.galley.text());
            out.push('\n');
        }
        _ => {}
    }
}

#[path = "vector_style_test_harness.rs"]
mod harness;
use harness::Harness;

#[test]
fn repeated_live_modes_cancel_escape_and_close_restore_exact_previous_style() {
    let mut h = Harness::new();
    let original = crate::survey_style::domain_style_for_key("feature_poly");
    h.app
        .home_map
        .real_survey
        .layer_styles
        .insert("feature_poly".into(), original);
    h.app.is_dirty = false;
    h.open();
    h.click("시대색·종류 무늬");
    let preset = h.style();
    assert_ne!(
        preset,
        Some(original),
        "live preview must change the actual layer style"
    );
    h.click("종류별 자동 색");
    assert_ne!(h.style(), preset);
    h.click("시대색·종류 무늬");
    assert_eq!(
        h.style(),
        preset,
        "repeated toggles converge to the same exclusive mode"
    );
    h.click("적용");
    assert!(h.app.modals.active.is_none());
    assert!(h.app.is_dirty);
    for exit in ["취소", "Escape", "×"] {
        h.open();
        h.click("종류별 자동 색");
        if exit == "Escape" {
            h.frame(vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        } else {
            h.click(exit);
        }
        assert!(h.app.modals.active.is_none(), "exit {exit}");
        assert_eq!(
            h.style(),
            preset,
            "exit {exit} restores the remembered automatic look"
        );
        assert!(h.app.is_dirty);
    }
}

#[test]
fn cancelled_preview_does_not_create_a_saved_override_or_dirty_the_survey() {
    let mut h = Harness::new();
    h.app.is_dirty = false;
    assert_eq!(h.style(), None);
    h.open();
    h.app.right_inspector.selected_layer_key = Some("조사구역".into());
    h.click("점선");
    assert!(h.style().unwrap().dashed);
    assert!(!h
        .app
        .home_map
        .real_survey
        .layer_styles
        .contains_key("survey_area"));
    h.click("종류별 자동 색");
    h.click("취소");
    assert_eq!(h.style(), None);
    assert!(!h.app.is_dirty);
}

#[test]
fn period_look_reaches_real_map_and_reclassifies_changed_attributes() {
    let mut h = Harness::new();
    {
        let t = h
            .app
            .survey_tables
            .iter_mut()
            .find(|t| t.table == "feature_poly")
            .unwrap();
        assert!(t.layer.features.len() >= 2);
        for (f, (kind, period)) in t
            .layer
            .features
            .iter_mut()
            .zip([("주거지", "청동기"), ("수혈", "삼국")])
        {
            f.attributes.insert("kind".into(), kind.into());
            f.attributes.insert("period".into(), period.into());
        }
    }
    h.open();
    h.click("시대색·종류 무늬");
    crate::test_mods::ui_snapshot_support::render([1100, 850], |ctx| {
        let _ = ctx.root_ui(|ui| h.app.render_workspace_egui(ui));
    })
    .save_if_requested("wu15-preset-dialog");
    h.click("적용");
    let colours = |h: &Harness| {
        let mut output = h.ctx.run_pass(RawInput::default(), |ctx| {
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 500.0));
            h.app
                .paint_survey_tables(ctx, &ctx.layer_painter(egui::LayerId::background()), rect);
        }); output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(m) => m.vertices.first().map(|v| v.color.to_array()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let colors = colours(&h);
    assert!(
        colors.contains(&[91, 65, 41, 190]),
        "bronze fill must reach the mesh: {colors:?}"
    );
    assert!(
        colors.contains(&[127, 123, 84, 190]),
        "three kingdoms fill must reach the mesh: {colors:?}"
    );
    let t = h
        .app
        .survey_tables
        .iter_mut()
        .find(|t| t.table == "feature_poly")
        .unwrap();
    t.layer.features[0]
        .attributes
        .insert("period".into(), "조선".into());
    let colors = colours(&h);
    assert!(
        colors.contains(&[157, 185, 146, 190]),
        "edited period must invalidate the existing attribute cache: {colors:?}"
    );
    assert!(!colors.contains(&[91, 65, 41, 190]));
    harness::assert_hatch_hole_and_opacity(&mut h.app);
    h.app.style_tab_pick_color(
        "feature_poly",
        crate::survey_style::GeomKind::Polygon,
        [1, 2, 3],
    );
    assert_eq!(
        h.style().unwrap().mode,
        crate::feature_style::StyleMode::Single
    );
}

#[path = "vector_style_followup_tests.rs"]
mod followup;
