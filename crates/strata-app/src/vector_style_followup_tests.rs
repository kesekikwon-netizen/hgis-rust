//! Line controls and session ownership, target/cpp-ref/src/app/KaInspectorStyle.cpp:72-79.
#![allow(clippy::unwrap_used)]

use super::{collect_text, Harness};
use crate::feature_style::StyleMode;
use crate::survey_style::{domain_style_for_key, GeomKind};

fn modal_text(h: &mut Harness) -> String {
    let mut text = String::new();
    for _ in 0..3 {
        for shape in h.frame(Vec::new()) {
            collect_text(&shape.shape, &mut text);
        }
    }
    text
}

#[test]
fn line_dialog_keeps_stroke_controls_without_an_invisible_line_toggle() {
    let mut h = Harness::new();
    let mut invisible = Vec::new();
    let mut exposed = Vec::new();
    for table in ["feature_line", "section_line"] {
        h.app.open_vector_style(table, table, GeomKind::Line);
        let text = modal_text(&mut h);
        assert!(!text.contains("채우기 없음"));
        for label in ["점선", "선 색", "선 굵기"] {
            assert!(text.contains(label), "missing {label}: {text}");
        }
        h.click("점선");
        if text.contains("외곽선 없음") {
            exposed.push(table);
            h.click("외곽선 없음");
        }
        h.click("적용");
        let style = h.app.home_map.real_survey.layer_styles[table];
        assert!(style.dashed);
        if style.stroke[3] == 0 {
            invisible.push(table);
        } else {
            assert_eq!(style.casing, domain_style_for_key(table).casing);
        }
    }
    assert!(
        invisible.is_empty(),
        "applied invisible lines: {invisible:?}"
    );
    assert!(
        exposed.is_empty(),
        "line-only toggle was exposed: {exposed:?}"
    );
}

#[test]
fn hidden_line_can_be_repaired_but_cancel_preserves_its_original_style() {
    let mut h = Harness::new();
    for table in ["feature_line", "section_line"] {
        let mut hidden = domain_style_for_key(table);
        hidden.stroke = [0; 4];
        hidden.casing = None;
        h.app
            .home_map
            .real_survey
            .layer_styles
            .insert(table.into(), hidden);
        h.app.is_dirty = false;
        h.app.open_vector_style(table, table, GeomKind::Line);
        assert!(
            modal_text(&mut h).contains("선 색"),
            "hidden line has no recovery control"
        );
        assert_eq!(h.app.home_map.real_survey.layer_styles[table], hidden);
        h.click("취소");
        assert_eq!(h.app.home_map.real_survey.layer_styles[table], hidden);
        assert!(!h.app.is_dirty);
        h.app.open_vector_style(table, table, GeomKind::Line);
        modal_text(&mut h);
        h.click("적용");
        let repaired = h.app.home_map.real_survey.layer_styles[table];
        assert!(repaired.stroke[3] > 0, "line remains invisible after apply");
        assert_eq!(repaired.casing, domain_style_for_key(table).casing);
        assert!(h.app.is_dirty);
    }
}

#[test]
fn consecutive_style_open_rolls_back_the_previous_preview() {
    let mut h = Harness::new();
    for next in ["feature_poly", "survey_area"] {
        h.app.is_dirty = false;
        h.open();
        h.click("시대색·종류 무늬");
        assert_eq!(h.style().unwrap().mode, StyleMode::Preset);
        h.app.open_vector_style(next, next, GeomKind::Polygon);
        h.app.finish_vector_style(false);
        assert_eq!(
            h.style(),
            None,
            "opening {next} adopted a preview as saved style"
        );
        assert!(!h
            .app
            .home_map
            .real_survey
            .layer_styles
            .contains_key("survey_area"));
        assert!(!h.app.is_dirty);
    }
}

#[test]
fn opening_another_survey_discards_the_old_style_session() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    let next = dir.path().join("next.gpkg");
    std::fs::copy(h.app.survey_path.as_ref().unwrap(), &next).unwrap();
    let mut original = domain_style_for_key("feature_poly");
    original.stroke = [1, 2, 3, 255];
    h.app
        .home_map
        .real_survey
        .layer_styles
        .insert("feature_poly".into(), original);
    h.open();
    h.click("시대색·종류 무늬");
    #[derive(Debug)]
    struct TestDrop(std::path::PathBuf);
    impl eframe::egui::DroppedFile for TestDrop {
        fn path(&self) -> &std::path::Path { &self.0 }
        fn bytes(&self) -> Result<Vec<u8>, String> { std::fs::read(&self.0).map_err(|e| e.to_string()) }
    }
    h.ctx.run_pass(
        eframe::egui::RawInput {
            dropped_files: vec![std::sync::Arc::new(TestDrop(next.clone()))],
            ..Default::default()
        },
        |ctx| h.app.handle_dropped_files(ctx),
    ).textures_delta.clear();
    assert_eq!(h.app.survey_path.as_ref(), Some(&next));
    assert!(
        h.app.modals.vector_style.is_none(),
        "session outlived its survey"
    );
    assert_ne!(
        h.app.modals.active,
        Some(crate::dialogs_modal::ActiveModalDialog::VectorStyle)
    );
    h.app.finish_vector_style(false);
    assert_eq!(
        h.style(),
        None,
        "late cancel wrote the old style into the new survey"
    );
    assert!(!h.app.is_dirty);
}

#[test]
fn new_survey_discards_the_old_style_session() {
    let mut h = Harness::new();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("next.gpkg");
    let crs = strata_types::crs::WorkCrs::Epsg5187;
    strata_storage::gpkg::GpkgRepository::create_new_survey(&path, crs).unwrap();
    h.open();
    h.click("시대색·종류 무늬");
    h.app.request_new_survey();
    h.app.start_new_survey_project_with_path("next", &path, crs);
    assert!(h.app.modals.vector_style.is_none());
    h.app.finish_vector_style(false);
    assert_eq!(h.style(), None);
    assert!(!h.app.is_dirty);
}
