//! Wave 1 Track 3 regression tests: PERF-08, C-01, C-02, M-01.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use strata_types::buffer::DistanceRing;
use strata_types::crs::WorkCrs;

use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;

fn demo_app(dir: &Path) -> StrataAppState {
    let path = dir.join("demo.gpkg");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"),
        &path,
    )
    .expect("copy demo");
    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&path));
    app
}

fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn walk(s: &Shape, out: &mut Vec<(String, Rect)>) {
        match s {
            Shape::Text(t) => out.push((
                t.galley.text().to_owned(),
                Rect::from_min_size(t.pos, t.galley.size()),
            )),
            Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// PERF-08 & C-01: export modal must cache checklist evaluation across unchanged frames and never
/// overwrite `draw_guide_message` every frame.
#[test]
fn export_modal_caches_checklist_and_preserves_submit_status_message() {
    let dir = tempfile::tempdir().expect("temp");
    let mut app = demo_app(dir.path());
    app.modals.active = Some(ActiveModalDialog::ExportSubmitPackage);
    app.home_map.draw_guide_message = Some("제출 꾸러미를 만들었습니다.".to_owned());

    let ctx = egui::Context::default();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
        ..Default::default()
    };
    for _ in 0..4 {
        ctx.run_pass(raw.clone(), |ctx| {
            let mut open = true;
            crate::modal_export::render_export_submit_package(&mut app, ctx, &mut open);
        }).textures_delta.clear();
    }
    assert_eq!(
        app.home_map.draw_guide_message.as_deref(),
        Some("제출 꾸러미를 만들었습니다."),
        "export modal must not overwrite draw_guide_message every frame"
    );
    assert_eq!(
        app.modals.checklist_eval_count(),
        1,
        "4 unchanged frames must evaluate checklist once, got {}",
        app.modals.checklist_eval_count()
    );

    // Mutating a feature attribute must invalidate cache and re-evaluate once.
    if let Some(t) = app.survey_tables.iter_mut().find(|t| t.table == "feature_poly") {
        if let Some(f) = t.layer.features.first_mut() {
            f.attributes.insert("note".to_owned(), "cache-bust".to_owned());
        }
    }
    ctx.run_pass(raw.clone(), |ctx| {
        let mut open = true;
        crate::modal_export::render_export_submit_package(&mut app, ctx, &mut open);
    }).textures_delta.clear();
    assert_eq!(app.modals.checklist_eval_count(), 2);
}

/// P2-4: in-memory table column schema changes (`t.columns`) must invalidate the checklist cache.
#[test]
fn export_modal_invalidates_checklist_cache_when_table_columns_change() {
    let dir = tempfile::tempdir().expect("temp");
    let mut app = demo_app(dir.path());
    app.modals.active = Some(ActiveModalDialog::ExportSubmitPackage);
    let ctx = egui::Context::default();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
        ..Default::default()
    };
    for _ in 0..2 {
        ctx.run_pass(raw.clone(), |ctx| {
            let mut open = true;
            crate::modal_export::render_export_submit_package(&mut app, ctx, &mut open);
        }).textures_delta.clear();
    }
    assert_eq!(app.modals.checklist_eval_count(), 1);

    let table = app
        .survey_tables
        .iter_mut()
        .find(|t| t.table == "feature_poly")
        .expect("feature_poly table");
    table.columns.push(("custom_meta".to_owned(), "TEXT".to_owned()));
    ctx.run_pass(raw.clone(), |ctx| {
        let mut open = true;
        crate::modal_export::render_export_submit_package(&mut app, ctx, &mut open);
    }).textures_delta.clear();
    assert_eq!(
        app.modals.checklist_eval_count(),
        2,
        "adding a column to t.columns must invalidate checklist_revision_key"
    );

    if let Some(t) = app.survey_tables.iter_mut().find(|t| t.table == "feature_poly") {
        if let Some(last) = t.columns.last_mut() {
            last.1 = "INTEGER".to_owned();
        }
    }
    ctx.run_pass(raw, |ctx| {
        let mut open = true;
        crate::modal_export::render_export_submit_package(&mut app, ctx, &mut open);
    }).textures_delta.clear();
    assert_eq!(
        app.modals.checklist_eval_count(),
        3,
        "changing a column type in t.columns must invalidate checklist_revision_key"
    );
}

/// C-02: Home tab status bar must show `draw_guide_message` when set, falling back to the default
/// prompt when unset.
#[test]
fn home_tab_status_bar_prefers_draw_guide_message_over_static_prompt() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Home;
    let ctx = egui::Context::default();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        ..Default::default()
    };
    let mut out_default = ctx.run_pass(raw.clone(), |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out_default.textures_delta.clear();
    let texts_default = collect_texts(&out_default.shapes);
    assert!(
        texts_default.iter().any(|(t, _)| t.contains("먼저 「새 조사」로 오늘 현장을 만드세요.")),
        "default Home prompt missing"
    );

    app.home_map.draw_guide_message = Some("홈 상태줄 알림 테스트".to_owned());
    let mut out_custom = ctx.run_pass(raw, |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out_custom.textures_delta.clear();
    let texts_custom = collect_texts(&out_custom.shapes);
    assert!(
        texts_custom.iter().any(|(t, _)| t.contains("홈 상태줄 알림 테스트")),
        "Home status bar ignored draw_guide_message: {:?}",
        texts_custom.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
}

/// M-01: clicking the status-bar CRS chip (`5187 <-> 5186`) must reproject `home_map.viewport`
/// center and `distance_rings` through `strata_engine::Transformer`.
#[test]
fn status_bar_crs_switch_reprojects_viewport_and_distance_rings_via_proj() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.home_map.korea_view_pending = false;
    app.work_crs = WorkCrs::Epsg5187;
    let center_5187 = [219_850.0, 360_120.0];
    let ring_pt_5187 = [220_350.0, 360_120.0];
    let label_pt_5187 = [219_850.0, 360_620.0];
    app.home_map.viewport.center_xy = center_5187;
    app.home_map.real_survey.distance_rings.insert(
        500,
        DistanceRing {
            crs: WorkCrs::Epsg5187,
            lines: vec![vec![center_5187, ring_pt_5187]],
            labels: vec![label_pt_5187],
        },
    );

    let ctx = egui::Context::default();
    let mut time = 0.0;
    let mut run = |events: Vec<Event>| {
        time += 0.05;
        { let mut out = ctx.run_pass(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
            },
        ); out.textures_delta.clear(); out }
    };
    let out = run(vec![]);
    let texts = collect_texts(&out.shapes);
    let crs_pos = texts
        .iter()
        .find(|(t, _)| t.contains("작업 5187"))
        .map(|(_, r)| r.center())
        .expect("status bar CRS button");

    let _ = run(vec![Event::PointerMoved(crs_pos)]);
    let _ = run(vec![Event::PointerButton {
        pos: crs_pos,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]);
    let _ = run(vec![Event::PointerButton {
        pos: crs_pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]);

    assert_eq!(app.work_crs, WorkCrs::Epsg5186);
    let tr = strata_engine::Transformer::new(5187, 5186).expect("PROJ 5187->5186");
    let want_center = tr.transform(center_5187).expect("center");
    let want_ring = tr.transform(ring_pt_5187).expect("ring");
    let want_label = tr.transform(label_pt_5187).expect("label");

    let got_center = app.home_map.viewport.center_xy;
    assert!(
        (got_center[0] - want_center[0]).hypot(got_center[1] - want_center[1]) < 1e-6,
        "viewport center was not reprojected: got={got_center:?} want={want_center:?}"
    );
    let ring = app.home_map.real_survey.distance_rings.get(&500).expect("500m ring");
    assert_eq!(ring.crs, WorkCrs::Epsg5186, "distance ring CRS tag must update");
    assert!(
        (ring.lines[0][1][0] - want_ring[0]).hypot(ring.lines[0][1][1] - want_ring[1]) < 1e-6,
        "distance ring line was not reprojected"
    );
    assert!(
        (ring.labels[0][0] - want_label[0]).hypot(ring.labels[0][1] - want_label[1]) < 1e-6,
        "distance ring label was not reprojected"
    );
}
