//! Tests for the left layer-panel `표시 설정` card (`KaLayerInformationPanel.cpp`, `LayerLabelControls.cpp`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Color32, Pos2, RawInput, Rect, Shape, Vec2};
use strata_canvas2d::viewport::ViewportTransform;
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::WorkCrs;
use strata_types::schema::{DomainLayerKey, LegendGroup};

use super::{is_display_settings_open, set_display_settings_open};
use crate::app_state::{MainTab, StrataAppState};
use crate::left_layer_panel::LayerTreeEntry;
use crate::real_survey::LabelView;
use crate::ref_vector::data::{LabelLook, LoadSpec, Look, PolygonFill};
use crate::survey_style::LabelRule;

fn make_table(key: DomainLayerKey, name: &str, wkt: &str, cols: &[&str], attrs: &[(&str, &str)]) -> SurveyFileTable {
    let mut layer = LayerEditBuffer::new(key);
    let map: BTreeMap<String, String> = attrs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    layer.add_unsaved_feature(wkt.to_owned(), map);
    let baseline = layer.features.to_vec();
    SurveyFileTable {
        table: name.to_owned(),
        srs_id: 5186,
        geometry_type: "POLYGON".to_owned(),
        columns: cols.iter().map(|c| ((*c).to_owned(), "TEXT".to_owned())).collect(),
        layer,
        baseline,
    }
}

fn app_with_two_survey_layers() -> StrataAppState {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    app.survey_tables.push(make_table(
        DomainLayerKey::FeaturePoly,
        "feature_poly",
        "POLYGON ((200000 500000, 200020 500000, 200020 500020, 200000 500020, 200000 500000))",
        &["feature_no", "kind", "period"],
        &[("feature_no", "1호"), ("kind", "주거지")],
    ));
    app.survey_tables.push(make_table(
        DomainLayerKey::SurveyArea,
        "survey_area",
        "POLYGON ((200060 500000, 200080 500000, 200080 500020, 200060 500020, 200060 500000))",
        &["survey_name"],
        &[("survey_name", "월성북편")],
    ));
    for name in ["유구_면", "조사구역"] {
        app.home_map.real_survey.layer_visible.insert(name.to_owned(), true);
        app.home_map.real_survey.label_visible.insert(name.to_owned(), true);
    }
    app.is_dirty = false;
    app
}

fn collect_card_texts(app: &mut StrataAppState, open: bool) -> Vec<String> {
    let ctx = egui::Context::default();
    set_display_settings_open(&ctx, open);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 320.0));
    let out = ctx.run(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| app.paint_layer_display_settings(ui));
    });
    assert_eq!(is_display_settings_open(&ctx), open);
    out.shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn selecting_feature_poly_shows_real_columns_and_edits_only_selected_layer_label_view() {
    let mut app = app_with_two_survey_layers();
    app.right_inspector.selected_layer_key = Some("유구_면".to_owned());

    let state = app.layer_label_card_state();
    assert_eq!(state.key.as_deref(), Some("feature_poly"));
    assert_eq!(state.title, "유구_면 · 표시 설정");
    assert_eq!(state.toggle_label, "면적 표시");
    assert!(state.toggle_checked && state.toggle_enabled && state.field_editable && state.area_editable && state.styled);
    assert_eq!(state.fields, vec!["fid", "feature_no", "kind", "period"]);
    assert_eq!((state.active_field.as_str(), state.size_pt, state.color_rgb, state.halo), ("", 8.0, [15, 23, 42], true));

    // Edit field, area, size, color, halo on feature_poly only.
    assert!(app.layer_label_field("feature_poly", "feature_no"));
    assert!(app.layer_label_area("feature_poly"));
    assert!(app.layer_label_set_size("feature_poly", 14.5));
    assert!(app.layer_label_set_color("feature_poly", [153, 27, 27]));
    assert!(app.layer_label_set_halo("feature_poly", false));
    assert!(app.is_dirty);

    let fp_view = app.home_map.real_survey.label_views.get("feature_poly").unwrap();
    assert_eq!(fp_view.rule, Some(LabelRule::Field("feature_no".to_owned())));
    assert_eq!((fp_view.size_tenths, fp_view.color_rgb, fp_view.halo), (Some(145), Some([153, 27, 27]), Some(false)));
    assert!(!app.home_map.real_survey.label_views.contains_key("survey_area"), "must not touch survey_area");

    // Card renders real Korean field title & custom ink preset when expanded.
    let card_texts = collect_card_texts(&mut app, true);
    assert!(card_texts.iter().any(|t| t.contains("유구 번호")));
    assert!(card_texts.iter().any(|t| t.contains("진한 빨강")));

    // Switching selection reflects survey_area's own columns and defaults.
    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    let sa_state = app.layer_label_card_state();
    assert_eq!((sa_state.title.as_str(), sa_state.size_pt, sa_state.color_rgb, sa_state.halo), ("조사구역 · 표시 설정", 8.0, [15, 23, 42], true));
    assert_eq!(sa_state.fields, vec!["fid", "survey_name"]);

    // End-to-end map paint: feature_poly uses custom RGB + halo=false; survey_area keeps default dark ink + white halo.
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 300.0));
    let vp = ViewportTransform::new([200_040.0, 500_010.0], 0.25, [600.0, 300.0]);
    let ctx = egui::Context::default();
    let out = ctx.run(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| app.paint_survey_tables_in(ctx, &ui.painter_at(rect), rect, &vp, 1.0));
    });
    let texts: Vec<_> = out.shapes.into_iter().filter_map(|s| match s.shape {
        Shape::Text(t) => Some((t.galley.text().to_owned(), t.override_text_color)),
        _ => None,
    }).collect();
    let fp_texts: Vec<_> = texts.iter().filter(|(t, _)| t == "1호").collect();
    let sa_texts: Vec<_> = texts.iter().filter(|(t, _)| t == "400.00 ㎡").collect();
    assert_eq!(fp_texts.len(), 1);
    assert_eq!(fp_texts[0].1, Some(Color32::from_rgb(153, 27, 27)));
    assert_eq!(sa_texts.len(), 9);
    assert_eq!(sa_texts.last().unwrap().1, Some(Color32::from_rgb(15, 23, 42)));
}

#[test]
fn selecting_raster_or_basemap_disables_controls_with_honest_korean_reason() {
    let mut app = StrataAppState::new_startup();
    app.left_layers.entries.push(LayerTreeEntry {
        layer_key: "vworld_satellite".to_owned(),
        label_ko: "VWorld 위성".to_owned(),
        group: LegendGroup::Basemap,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: true,
        snap_enabled: false,
        feature_count: 0,
    });
    app.home_map.real_survey.layer_visible.insert("VWorld 위성".to_owned(), true);

    // Unselected state (`KaLayerInformationPanel.cpp:139`).
    let none_state = app.layer_label_card_state();
    assert_eq!((none_state.title.as_str(), none_state.toggle_label.as_str()), ("도면을 선택하면 표시 설정이 나옵니다.", "글자 표시"));
    assert!(!none_state.toggle_enabled && !none_state.styled && !none_state.field_editable && none_state.reason.is_empty());

    // Basemap raster selected (`LayerLabelControls.cpp:91`).
    app.right_inspector.selected_layer_key = Some("VWorld 위성".to_owned());
    let raster_state = app.layer_label_card_state();
    assert_eq!((raster_state.title.as_str(), raster_state.toggle_label.as_str()), ("VWorld 위성 · 표시 설정", "글자 표시"));
    assert!(!raster_state.toggle_enabled && !raster_state.styled && !raster_state.field_editable && !raster_state.area_editable);
    assert_eq!(raster_state.reason, "이미지에 포함된 글자는 따로 숨길 수 없습니다. 색상 범례는 도면에서 설정합니다.");

    let texts = collect_card_texts(&mut app, true);
    assert!(texts.iter().any(|t| t.contains("VWorld 위성 · 표시 설정")));
    assert!(texts.iter().any(|t| t.contains("이미지에 포함된 글자는 따로 숨길 수 없습니다")));
}

#[test]
fn hidden_layer_and_size_clamping_and_noop_dirty_guards() {
    let mut app = app_with_two_survey_layers();
    app.right_inspector.selected_layer_key = Some("유구_면".to_owned());
    app.home_map.real_survey.layer_visible.insert("유구_면".to_owned(), false);

    let hidden = app.layer_label_card_state();
    assert!(!hidden.layer_visible && !hidden.toggle_enabled);
    assert_eq!(hidden.reason, "도면 또는 상위 그룹이 꺼져 있습니다. 글자 설정은 기억합니다.");

    // Size conversion & clamping: 1.0..=72.0 pt (10..=720 tenths).
    assert_eq!(LabelView::size_tenths_from_pt(1.0), Some(10));
    assert_eq!(LabelView::size_tenths_from_pt(12.5), Some(125));
    assert_eq!(LabelView::size_tenths_from_pt(72.0), Some(720));
    assert_eq!(LabelView::size_tenths_from_pt(0.4), Some(10));
    assert_eq!(LabelView::size_tenths_from_pt(99.0), Some(720));
    assert_eq!(LabelView::size_tenths_from_pt(0.0), None);
    assert_eq!(LabelView::size_tenths_from_pt(-2.0), None);
    assert_eq!(LabelView::size_tenths_from_pt(f64::NAN), None);
    assert_eq!(LabelView::size_tenths_from_pt(f64::INFINITY), None);

    // No-op edits do not dirty the project.
    app.is_dirty = false;
    assert!(!app.layer_label_set_size("feature_poly", 8.0));
    assert!(!app.layer_label_set_size("feature_poly", f64::NAN));
    assert!(!app.layer_label_set_color("feature_poly", [15, 23, 42]));
    assert!(!app.layer_label_set_halo("feature_poly", true));
    assert!(!app.layer_label_set_visible("feature_poly", "유구_면", true));
    assert!(!app.is_dirty);

    // Real visibility toggle updates label_visible and marks dirty.
    assert!(app.layer_label_set_visible("feature_poly", "유구_면", false));
    assert!(!app.home_map.real_survey.is_label_visible("유구_면"));
    assert!(app.is_dirty);
}

#[test]
fn ref_vector_layer_shows_real_label_column_and_updates_look_without_mirroring_label_views() {
    let mut app = StrataAppState::new_startup();
    let spec = LoadSpec {
        file: PathBuf::from("nonexistent_geology.gpkg"),
        table: "geology".to_owned(),
        work_epsg: 5187,
        look: Look::Polygons { stroke: [80, 80, 80, 130], width_mm: 0.12, fill: PolygonFill::None },
        label: Some(LabelLook { column: "기호", size_pt: 8.0, ink: [40, 40, 40], halo_mm: 0.0, halo: [255, 255, 255, 0], bold: false, closest_scale: None, inside_only: false }),
    };
    app.show_reference_vector_layer("ref_geology", "지질도(KIGAM 1:5만)", spec);
    app.is_dirty = false;
    app.right_inspector.selected_layer_key = Some("지질도(KIGAM 1:5만)".to_owned());

    let state = app.layer_label_card_state();
    assert_eq!((state.title.as_str(), state.toggle_label.as_str()), ("지질도(KIGAM 1:5만) · 표시 설정", "기호 표시"));
    assert!(state.is_ref_vector && state.styled && !state.field_editable && !state.area_editable && !state.toggle_enabled);
    assert_eq!((state.fields, state.color_rgb, state.halo), (vec!["기호".to_owned()], [40, 40, 40], false));

    assert!(app.layer_label_set_color("ref_geology", [30, 58, 138]));
    assert!(app.layer_label_set_halo("ref_geology", true));
    assert!(app.layer_label_set_size("ref_geology", 11.5));
    let updated = app.ref_vectors.spec_of("ref_geology").unwrap().label.unwrap();
    assert_eq!(updated.ink, [30, 58, 138]);
    assert!(updated.halo_mm > 0.0 && updated.halo[3] > 0);
    assert!((updated.size_pt - 11.5).abs() < 1e-5);
    assert!(!app.home_map.real_survey.label_views.contains_key("ref_geology"));

    // Drawing-tab heritage row switches to "번호 표시" and hides detail controls.
    let hkey = format!("{}국가지정유산", crate::heritage_run::KEY_PREFIX);
    app.left_layers.entries.push(LayerTreeEntry {
        layer_key: hkey,
        label_ko: "국가지정유산".to_owned(),
        group: LegendGroup::ReferenceMap,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: true,
        snap_enabled: false,
        feature_count: 2,
    });
    app.home_map.real_survey.layer_visible.insert("국가지정유산".to_owned(), true);
    app.active_tab = MainTab::Drawing;
    app.right_inspector.selected_layer_key = Some("국가지정유산".to_owned());
    let sheet_state = app.layer_label_card_state();
    assert_eq!(sheet_state.toggle_label, "번호 표시");
    assert!(sheet_state.is_sheet_numbers && sheet_state.toggle_enabled && !sheet_state.styled);
}
