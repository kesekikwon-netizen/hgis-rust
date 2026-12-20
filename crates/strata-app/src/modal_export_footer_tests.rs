//! 「제출 꾸러미 만들기…」는 실물 꾸러미로 가고(WU-06), 「레이어 5179 변환…」은 선택된 벡터 레이어를
//! PROJ로 EPSG:5179 SHP로 저장한다(`KaSubmitDialog.cpp:89-91, 139-145`).
//! 화면 없는 egui 한 프레임의 accesskit 나무에서 단추 이름·흐림 여부·실제 클릭 흐름을 검사한다.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
use gdal::vector::LayerAccess;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;
use crate::submit_package_run::convert_layer_tooltip;

fn buttons(app: &mut StrataAppState) -> Vec<(String, bool)> {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut last = Vec::new();
    for _ in 0..3 {
        let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))), ..RawInput::default() };
        let mut out = ctx.run_pass(raw, |ctx| {
            let mut open = true;
            crate::modal_export::render_export_submit_package(app, ctx, &mut open);
        }); out.textures_delta.clear();
        if let Some(update) = out.platform_output.accesskit_update {
            last = update.nodes.iter().filter_map(|(_, n)| n.label().map(|l| (l.to_owned(), n.is_disabled()))).collect();
        }
    }
    last
}

fn button_center(app: &mut StrataAppState, ctx: &egui::Context, target_label: &str) -> Pos2 {
    ctx.enable_accesskit();
    let mut found = None;
    for _ in 0..3 {
        let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))), ..RawInput::default() };
        let mut out = ctx.run_pass(raw, |ctx| {
            let mut open = true;
            crate::modal_export::render_export_submit_package(app, ctx, &mut open);
        }); out.textures_delta.clear();
        if let Some(update) = out.platform_output.accesskit_update {
            for (_, node) in update.nodes {
                if node.label() == Some(target_label) {
                    if let Some(b) = node.bounds() {
                        found = Some(Pos2::new(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32));
                    }
                }
            }
        }
    }
    found.expect("button bounds")
}

fn click_button(app: &mut StrataAppState, target_label: &str) {
    let ctx = egui::Context::default();
    let pos = button_center(app, &ctx, target_label);
    for pressed in [true, false] {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1680.0, 960.0))),
            events: vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
            ..RawInput::default()
        };
        ctx.run_pass(raw, |ctx| {
            let mut open = true;
            crate::modal_export::render_export_submit_package(app, ctx, &mut open);
        }).textures_delta.clear();
    }
}

fn demo_copy(dir: &std::path::Path) -> std::path::PathBuf {
    let gpkg = dir.join("demo.gpkg");
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"),
        &gpkg,
    )
    .expect("demo copy");
    gpkg
}

#[test]
fn submit_button_is_enabled_and_convert_stays_off() {
    let mut app = StrataAppState::new_startup();
    let found = buttons(&mut app);
    let state = |name: &str| found.iter().find(|(l, _)| l == name).map(|(_, d)| *d);
    assert_eq!(state("제출 꾸러미 만들기…"), Some(false), "{found:?}");
    assert_eq!(state("레이어 5179 변환…"), Some(true), "{found:?}");
    assert_eq!(state("닫기"), Some(false), "{found:?}");
}

#[test]
fn convert_button_enables_for_selected_vector_layer_and_disables_for_basemap() {
    let dir = tempfile::tempdir().expect("temp");
    let gpkg = dir.path().join("demo.gpkg");
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/demo_survey/demo.gpkg"),
        &gpkg,
    )
    .expect("demo copy");
    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg));

    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    let found = buttons(&mut app);
    let state = |rows: &[(String, bool)], name: &str| {
        rows.iter().find(|(l, _)| l == name).map(|(_, d)| *d)
    };
    assert_eq!(state(&found, "레이어 5179 변환…"), Some(false), "{found:?}");
    assert_eq!(
        convert_layer_tooltip(app.convert_layer_name().as_deref()),
        "「조사구역」만 EPSG:5179 SHP 파일로 저장합니다. 검수·PDF·MANIFEST는 없습니다."
    );

    app.right_inspector.selected_layer_key = Some("위성지도 (VWorld)".to_owned());
    let found_basemap = buttons(&mut app);
    assert_eq!(
        state(&found_basemap, "레이어 5179 변환…"),
        Some(true),
        "{found_basemap:?}"
    );
    assert_eq!(
        convert_layer_tooltip(app.convert_layer_name().as_deref()),
        "지도 목록에서 레이어 하나를 고르면 그 레이어만 EPSG:5179 SHP 파일로 바꿉니다."
    );
}

#[test]
fn clicking_convert_button_writes_5179_shp_via_proj_without_mutating_survey_or_map() {
    let dir = tempfile::tempdir().expect("temp");
    let gpkg = demo_copy(dir.path());
    let original_bytes = std::fs::read(&gpkg).expect("orig");

    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg));
    let before_layers: Vec<String> = app
        .left_layers
        .entries
        .iter()
        .map(|e| e.layer_key.clone())
        .collect();
    let out_shp = dir.path().join("survey_area_5179.shp");
    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    app.convert_5179_target_override = Some(out_shp.clone());
    app.modals.active = Some(ActiveModalDialog::ExportSubmitPackage);

    click_button(&mut app, "레이어 5179 변환…");

    assert!(out_shp.is_file(), "5179 SHP must be written");
    assert!(app.modals.active.is_none(), "modal closes after conversion");
    assert_eq!(std::fs::read(&gpkg).expect("after"), original_bytes, "source survey untouched");
    assert_eq!(
        app.left_layers
            .entries
            .iter()
            .map(|e| e.layer_key.clone())
            .collect::<Vec<_>>(),
        before_layers,
        "addToMap=false: map layers unchanged"
    );
    let msg = app.home_map.draw_guide_message.clone().unwrap_or_default();
    assert!(msg.contains("5179 파일만 저장:"), "{msg}");
    assert!(
        msg.contains("이 레이어만 파일로 저장했습니다. 지도에는 올리지 않았고, 검수·PDF·MANIFEST는 없습니다."),
        "{msg}"
    );

    let ds = gdal::Dataset::open(&out_shp).expect("reopen 5179 shp");
    let layer = ds.layer(0).expect("layer 0");
    let mut srs = layer.spatial_ref().expect("srs");
    let code = if srs.auth_name().as_deref() == Some("EPSG") {
        srs.auth_code().ok()
    } else {
        srs.auto_identify_epsg().expect("identify");
        srs.auth_code().ok()
    };
    assert_eq!(code, Some(5179));
    assert!(layer.feature_count() > 0);
}

#[test]
fn convert_selected_layer_exports_unsaved_edits_without_writing_source_gpkg() {
    let dir = tempfile::tempdir().expect("temp");
    let gpkg = demo_copy(dir.path());
    let original_bytes = std::fs::read(&gpkg).expect("orig");

    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg));
    // Mutate real geometry (CW square in EPSG:5187) and attribute in the unsaved edit buffer.
    let edited_ring = [
        [220_300.0, 360_100.0],
        [220_300.0, 360_200.0],
        [220_400.0, 360_200.0],
        [220_400.0, 360_100.0],
        [220_300.0, 360_100.0],
    ];
    let edited_wkt = "POLYGON((220300 360100,220300 360200,220400 360200,220400 360100,220300 360100))";
    let table = app
        .survey_tables
        .iter_mut()
        .find(|t| t.table == "survey_area")
        .expect("survey_area table");
    let src_epsg = u32::try_from(table.srs_id).expect("epsg");
    let feat = table.layer.features.first_mut().expect("survey_area feature");
    feat.wkt_geom = edited_wkt.to_owned();
    feat.attributes.insert("survey_name".to_owned(), "미저장편집조사".to_owned());
    app.is_dirty = true;
    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    let out_shp = dir.path().join("dirty_5179");
    app.convert_5179_target_override = Some(out_shp.clone());

    let written = app.convert_selected_to_5179().expect("convert");
    assert_eq!(written, dir.path().join("dirty_5179.shp"));
    assert!(written.is_file());
    assert!(app.is_dirty, "conversion must leave dirty flag untouched");
    assert_eq!(
        std::fs::read(&gpkg).expect("after"),
        original_bytes,
        "source survey file must not be written"
    );

    // Verify exported SHP carries the unsaved attribute and PROJ-transformed edited coordinates.
    let tr = strata_engine::Transformer::new(src_epsg, 5179).expect("proj");
    let want: Vec<[f64; 2]> = edited_ring.iter().map(|p| tr.transform(*p).expect("pt")).collect();
    let ds = gdal::Dataset::open(&written).expect("reopen dirty shp");
    let mut layer = ds.layer(0).expect("layer 0");
    let mut names = Vec::new();
    for f in layer.features() {
        for i in 0..f.field_count() {
            if let Ok(Some(s)) = f.field_as_string(i) {
                names.push(s);
            }
        }
    }
    assert!(names.iter().any(|s| s == "미저장편집조사"), "edited attribute missing: {names:?}");
    let mut got_rings = Vec::new();
    strata_engine::read_shapefile(&written, "UTF-8", &[], &mut |row| {
        if let strata_engine::Shapes::Polygons(polys) = row.shapes {
            got_rings.extend(polys.into_iter().flatten());
        }
        false
    })
    .expect("read shp");
    assert_eq!(got_rings.len(), 1);
    for (g, e) in got_rings[0].iter().zip(&want) {
        let err = (g[0] - e[0]).hypot(g[1] - e[1]);
        assert!(err < 1e-6, "edited geometry mismatch: got={g:?} want={e:?} err={err}");
    }
}

#[test]
fn clicking_convert_button_surfaces_snapshot_failure_message() {
    let dir = tempfile::tempdir().expect("temp");
    let gpkg = demo_copy(dir.path());

    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&gpkg));
    // Force a deterministic snapshot failure in `copy_for_unsaved_export` -> `save_survey`.
    let table = app
        .survey_tables
        .iter_mut()
        .find(|t| t.table == "survey_area")
        .expect("survey_area table");
    table.layer.features[0].wkt_geom = "NOT_A_VALID_WKT".to_owned();
    app.is_dirty = true;
    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    let out_shp = dir.path().join("should_not_exist.shp");
    app.convert_5179_target_override = Some(out_shp.clone());
    app.modals.active = Some(ActiveModalDialog::ExportSubmitPackage);

    click_button(&mut app, "레이어 5179 변환…");

    assert!(!out_shp.exists(), "failed snapshot must not write output SHP");
    assert!(app.modals.active.is_none(), "modal closes so failure notice is visible");
    let msg = app.home_map.draw_guide_message.clone().unwrap_or_default();
    assert!(msg.contains("저장하지 못했습니다."), "snapshot error must be surfaced, got: {msg}");
    assert!(app.status_left_message().contains("저장하지 못했습니다."), "status bar must show error, got: {}", app.status_left_message());
    let field_err = app.field_error.as_ref().expect("KaUserError dialog must open on snapshot failure");
    assert_eq!(field_err.title, "레이어 5179 변환");
    assert_eq!(field_err.what, "저장하지 못했습니다.");
    assert!(!field_err.why.trim().is_empty());
}
