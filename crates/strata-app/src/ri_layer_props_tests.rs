//! Tests for the right inspector selected-layer properties, scrollable file drawer, and panel splitter.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Pos2, RawInput, Rect, Shape, Vec2};
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;

use crate::app_state::{MainTab, StrataAppState};

fn app_with_survey_area() -> StrataAppState {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.work_crs = WorkCrs::Epsg5187;
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    let mut layer = LayerEditBuffer::new(DomainLayerKey::SurveyArea);
    let mut attrs = BTreeMap::new();
    attrs.insert("survey_name".to_owned(), "방촌동 조사".to_owned());
    layer.add_unsaved_feature(
        "POLYGON ((200000 350000, 200100 350000, 200100 350100, 200000 350100, 200000 350000))".to_owned(),
        attrs,
    );
    let baseline = layer.features.to_vec();
    app.survey_tables.push(SurveyFileTable {
        table: "survey_area".to_owned(),
        srs_id: 5187,
        geometry_type: "POLYGON".to_owned(),
        columns: vec![("survey_name".to_owned(), "TEXT".to_owned())],
        layer,
        baseline,
    });
    app.home_map.real_survey.layer_visible.insert("조사구역".to_owned(), true);
    app.home_map.real_survey.label_visible.insert("조사구역".to_owned(), true);
    app
}

fn collect_texts(out: &egui::FullOutput) -> Vec<String> {
    out.shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn selecting_layer_populates_right_inspector_with_metadata_and_controls() {
    let mut app = app_with_survey_area();
    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());

    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 900.0));
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| app.render_ri_body(ui));
        });
    });
    out.textures_delta.clear();
    let texts = collect_texts(&out).join("\n");
    for expected in [
        "조사구역",
        "레이어 정보",
        "EPSG:5187",
        "표시 · 투명도 · 이동",
        "라벨 · 글자 설정",
        "스타일 · 색",
        "편집 · 도구",
        "내보내기 · 관리",
        "조사구역 병합 5179 내보내기…",
    ] {
        assert!(texts.contains(expected), "missing {expected:?} in right inspector:\n{texts}");
    }
}

#[test]
fn file_drawer_renders_more_than_five_entries_in_tall_panel() {
    let mut app = app_with_survey_area();
    app.home_map.files_open = true;
    app.home_map.real_survey.file_browser_dir = PathBuf::from("C:/survey_data");
    app.home_map.real_survey.file_browser_entries = (1..=12)
        .map(|i| (format!("file_{i:02}.shp"), PathBuf::from(format!("C:/survey_data/file_{i:02}.shp")), false))
        .collect();

    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(351.0, 960.0));
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(root_ui, |ui| {
                app.paint_file_drawer(ui, 351.0, 420.0);
            });
        });
    });
    out.textures_delta.clear();
    let texts = collect_texts(&out).join("\n");
    assert!(texts.contains("12개"), "expected count badge: {texts}");
    assert!(texts.contains("file_01.shp") && texts.contains("file_10.shp"), "must render >5 items without truncation:\n{texts}");
}

#[test]
fn right_inspector_fits_single_screen_without_scroll_and_never_wraps_rename_button() {
    let mut app = app_with_survey_area();
    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());

    let ctx = egui::Context::default();
    for width in [220.0_f32, 300.0] {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 640.0));
        let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
            ctx.root_ui(|root_ui| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(root_ui, |ui| {
                    app.render_ri_body(ui);
                });
            });
        });
        out.textures_delta.clear();
        let max_glyph_bottom = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => Some(t.galley.rect.translate(t.pos.to_vec2()).bottom()),
                _ => None,
            })
            .fold(0.0_f32, f32::max);
        assert!(
            max_glyph_bottom <= 638.0,
            "width={width}: right inspector overflowed single 640px desktop viewport: max_glyph_bottom={max_glyph_bottom}"
        );
        let halo_r = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "테두리" => Some(t.galley.rect.translate(t.pos.to_vec2())),
                _ => None,
            })
            .expect("label halo checkbox must render");
        assert!(halo_r.right() <= width + 1.0, "width={width}: halo checkbox clipped at right edge: {halo_r:?}");
        let rename_galley = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == "변경" => Some(&t.galley),
                _ => None,
            })
            .expect("inline rename button 「변경」 must render");
        assert_eq!(rename_galley.rows.len(), 1, "「변경」 button must stay single-line, got {} rows", rename_galley.rows.len());
    }
}

#[test]
fn workspace_tab_bar_centers_home_map_drawing_tabs_on_wide_desktop() {
    let mut app = app_with_survey_area();
    app.survey_path = Some(PathBuf::from("C:/surveys/대구 방촌동 표본.gpkg"));
    app.open_studio_tabs = vec![MainTab::Drawing];

    let ctx = egui::Context::default();
    let width = 1600.0_f32;
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 60.0));
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(root_ui, |ui| {
                app.paint_ribbon_tab_bar(ctx, ui);
            });
        });
    });
    out.textures_delta.clear();
    let find_x = |needle: &str| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == needle => Some(t.galley.rect.translate(t.pos.to_vec2())),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing tab label {needle:?}"))
    };
    let home_r = find_x("홈");
    let map_r = find_x("지도");
    let draw_r = find_x("도면");
    let badge_r = find_x("저장됨");
    let strip_center_x = (home_r.left() + draw_r.right()) * 0.5;
    assert!(
        (strip_center_x - width * 0.5).abs() < 45.0,
        "tabs should be centered around {:.1}, got strip_center_x={strip_center_x:.1} (home={home_r:?}, map={map_r:?}, draw={draw_r:?})",
        width * 0.5
    );
    assert!(draw_r.right() + 20.0 < badge_r.left(), "centered tabs must not collide with survey badge");
}
