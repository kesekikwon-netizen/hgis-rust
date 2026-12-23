//! Tests for the left layer-panel `표시 설정` card (`KaLayerInformationPanel.cpp`, `LayerLabelControls.cpp`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::WorkCrs;
use strata_types::schema::{DomainLayerKey, LegendGroup};

use super::{is_display_settings_open, set_display_settings_open};
use crate::app_state::{MainTab, StrataAppState};
use crate::gui_layer_panel::UX_LAYER_CARD_HEIGHT;
use crate::left_layer_panel::LayerTreeEntry;
use crate::real_survey::LabelView;
use crate::ref_vector::data::{Item, LabelLook, LoadSpec, Look, PolygonFill, RefVectorData};
use crate::ref_vector::elevation::Drawn;
use crate::survey_style::{LabelRule, LABEL_HALO_MM};

fn make_table(key: DomainLayerKey, name: &str, wkt: &str, cols: &[&str], attrs: &[(&str, &str)]) -> SurveyFileTable {
    let mut layer = LayerEditBuffer::new(key);
    let map: BTreeMap<String, String> = attrs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    layer.add_unsaved_feature(wkt.to_owned(), map);
    let baseline = layer.features.to_vec();
    let columns = cols.iter().map(|c| ((*c).to_owned(), "TEXT".to_owned())).collect();
    SurveyFileTable { table: name.to_owned(), srs_id: 5186, geometry_type: "POLYGON".to_owned(), columns, layer, baseline }
}

fn app_with_two_survey_layers() -> StrataAppState {
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5186;
    app.left_layers.ensure_domain_layer(DomainLayerKey::FeaturePoly);
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    app.survey_tables.push(make_table(DomainLayerKey::FeaturePoly, "feature_poly", "POLYGON ((200000 500000, 200020 500000, 200020 500020, 200000 500020, 200000 500000))", &["feature_no", "kind", "period"], &[("feature_no", "1호"), ("kind", "주거지")]));
    app.survey_tables.push(make_table(DomainLayerKey::SurveyArea, "survey_area", "POLYGON ((200060 500000, 200080 500000, 200080 500020, 200060 500020, 200060 500000))", &["survey_name"], &[("survey_name", "월성북편")]));
    for name in ["유구_면", "조사구역"] {
        app.home_map.real_survey.layer_visible.insert(name.to_owned(), true);
        app.home_map.real_survey.label_visible.insert(name.to_owned(), true);
    }
    app.is_dirty = false;
    app
}

fn ref_spec(table: &str, label: Option<LabelLook>) -> LoadSpec {
    LoadSpec {
        file: PathBuf::from(format!("nonexistent_{table}.gpkg")),
        table: table.to_owned(),
        work_epsg: 5187,
        look: Look::Polygons { stroke: [80, 80, 80, 130], width_mm: 0.12, fill: PolygonFill::None },
        label,
    }
}

fn collect_card_texts(app: &mut StrataAppState, open: bool) -> Vec<String> {
    let ctx = egui::Context::default();
    set_display_settings_open(&ctx, open);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 320.0));
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_layer_display_settings(ui)));
    }); out.textures_delta.clear();
    assert_eq!(is_display_settings_open(&ctx), open);
    out.shapes.into_iter().filter_map(|s| match s.shape { Shape::Text(t) => Some(t.galley.text().to_owned()), _ => None }).collect()
}

#[test]
fn selecting_feature_poly_shows_real_columns_and_edits_only_selected_layer_label_view() {
    let mut app = app_with_two_survey_layers();
    app.right_inspector.selected_layer_key = Some("유구_면".to_owned());

    let state = app.layer_label_card_state();
    assert_eq!((state.key.as_deref(), state.title.as_str(), state.toggle_label.as_str()), (Some("feature_poly"), "유구_면 · 표시 설정", "면적 표시"));
    assert!(state.toggle_checked && state.toggle_enabled && state.field_editable && state.area_editable && state.styled);
    assert_eq!(state.fields, vec!["fid", "feature_no", "kind", "period"]);
    assert_eq!((state.active_field.as_str(), state.size_pt, state.color_rgb, state.halo), ("", 8.0, [15, 23, 42], true));

    assert!(app.layer_label_field("feature_poly", "feature_no"));
    assert!(app.layer_label_area("feature_poly"));
    assert!(app.layer_label_set_size("feature_poly", 14.5));
    assert!(app.layer_label_set_color("feature_poly", [153, 27, 27]));
    assert!(app.layer_label_set_halo("feature_poly", false));
    assert!(app.is_dirty);

    let fp_view = app.home_map.real_survey.label_views.get("feature_poly").unwrap();
    assert_eq!(fp_view.rule, Some(LabelRule::Field("feature_no".to_owned())));
    assert_eq!((fp_view.size_tenths, fp_view.color_rgb, fp_view.halo), (Some(145), Some([153, 27, 27]), Some(false)));
    assert!(!app.home_map.real_survey.label_views.contains_key("survey_area"));

    let card_texts = collect_card_texts(&mut app, true);
    assert!(card_texts.iter().any(|t| t.contains("유구 번호")));
    assert!(card_texts.iter().any(|t| t.contains("진한 빨강")));

    app.right_inspector.selected_layer_key = Some("조사구역".to_owned());
    let sa_state = app.layer_label_card_state();
    assert_eq!((sa_state.title.as_str(), sa_state.size_pt, sa_state.color_rgb, sa_state.halo), ("조사구역 · 표시 설정", 8.0, [15, 23, 42], true));
    assert_eq!(sa_state.fields, vec!["fid", "survey_name"]);
}

#[test]
fn selecting_raster_or_basemap_disables_controls_with_honest_korean_reason() {
    let mut app = StrataAppState::new_startup();
    for (key, name, group) in [
        ("vworld_satellite", "VWorld 위성", LegendGroup::Basemap),
        ("picture:plan.png", "도면 사진", LegendGroup::ReferenceMap),
        ("user:opaque_shp", "외부 자료", LegendGroup::SurveyData),
    ] {
        app.left_layers.entries.push(LayerTreeEntry { layer_key: key.to_owned(), label_ko: name.to_owned(), group, visible: true, opacity: 1.0, brightness: 0.0, read_only: true, snap_enabled: false, feature_count: 0 });
        app.home_map.real_survey.layer_visible.insert(name.to_owned(), true);
    }

    let none_state = app.layer_label_card_state();
    assert_eq!((none_state.title.as_str(), none_state.toggle_label.as_str()), ("도면을 선택하면 표시 설정이 나옵니다.", "글자 표시"));
    assert!(!none_state.toggle_enabled && !none_state.styled && !none_state.field_editable && none_state.reason.is_empty());

    let raster_reason = "이미지에 포함된 글자는 따로 숨길 수 없습니다. 색상 범례는 도면에서 설정합니다.";
    for name in ["VWorld 위성", "도면 사진"] {
        app.right_inspector.selected_layer_key = Some(name.to_owned());
        let st = app.layer_label_card_state();
        assert_eq!((st.title.as_str(), st.toggle_label.as_str(), st.reason.as_str()), (format!("{name} · 표시 설정").as_str(), "글자 표시", raster_reason));
        assert!(!st.toggle_enabled && !st.styled && !st.field_editable && !st.area_editable);
    }
    let texts = collect_card_texts(&mut app, true);
    assert!(texts.iter().any(|t| t.contains("이미지에 포함된 글자는 따로 숨길 수 없습니다")));

    // Unconfigured vector uses C++ LayerLabelControls.cpp:136 reason.
    app.right_inspector.selected_layer_key = Some("외부 자료".to_owned());
    let uncfg = app.layer_label_card_state();
    assert_eq!(uncfg.reason, "표시할 내용을 먼저 선택해 주세요.");
    assert!(!uncfg.toggle_enabled && !uncfg.styled);
}

#[test]
fn hidden_layer_and_size_clamping_and_noop_dirty_guards() {
    let mut app = app_with_two_survey_layers();
    app.left_layers.add_satellite_basemap_layer();
    app.right_inspector.selected_layer_key = Some("유구_면".to_owned());
    app.home_map.real_survey.layer_visible.insert("유구_면".to_owned(), false);

    let hidden = app.layer_label_card_state();
    assert!(!hidden.layer_visible && !hidden.toggle_enabled);
    assert_eq!(hidden.reason, "도면 또는 상위 그룹이 꺼져 있습니다. 글자 설정은 기억합니다.");

    assert_eq!(LabelView::size_tenths_from_pt(1.0), Some(10));
    assert_eq!(LabelView::size_tenths_from_pt(12.5), Some(125));
    assert_eq!(LabelView::size_tenths_from_pt(72.0), Some(720));
    assert_eq!(LabelView::size_tenths_from_pt(0.4), Some(10));
    assert_eq!(LabelView::size_tenths_from_pt(99.0), Some(720));
    assert_eq!(LabelView::size_tenths_from_pt(0.0), None);
    assert_eq!(LabelView::size_tenths_from_pt(-2.0), None);
    assert_eq!(LabelView::size_tenths_from_pt(f64::NAN), None);
    assert_eq!(LabelView::size_tenths_from_pt(f64::INFINITY), None);

    // No-op edits and raster/unknown targets must not mutate label_views or dirty state (P1-1).
    app.is_dirty = false;
    assert!(!app.layer_label_size("feature_poly", 8.0));
    assert!(!app.layer_label_set_size("feature_poly", f64::NAN));
    assert!(!app.layer_label_set_color("feature_poly", [15, 23, 42]));
    assert!(!app.layer_label_set_halo("feature_poly", true));
    assert!(!app.layer_label_set_visible("feature_poly", "유구_면", true));
    for bad_key in ["vworld_satellite", "no_such_layer"] {
        assert!(!app.layer_label_size(bad_key, 12.0));
        assert!(!app.layer_label_set_color(bad_key, [153, 27, 27]));
        assert!(!app.layer_label_set_halo(bad_key, false));
        assert!(!app.home_map.real_survey.label_views.contains_key(bad_key));
    }
    assert!(!app.is_dirty);

    assert!(app.layer_label_set_visible("feature_poly", "유구_면", false));
    assert!(!app.home_map.real_survey.is_label_visible("유구_면"));
    assert!(app.is_dirty);
}

#[test]
fn ref_vector_labels_preserve_shapes_halo_mm_and_cpp_captions() {
    let mut app = StrataAppState::new_startup();
    let geo_lbl = LabelLook { column: "기호", size_pt: 8.0, ink: [40, 40, 40], halo_mm: 0.6, halo: [255, 255, 255, 220], bold: false, closest_scale: None, inside_only: false };
    let soil_lbl = LabelLook { column: "ka_label", size_pt: 8.0, ink: [28, 32, 38], halo_mm: 0.7, halo: [255, 255, 255, 235], bold: true, closest_scale: Some(40_000.0), inside_only: true };
    let her_lbl = LabelLook { column: "ka_name", size_pt: 7.0, ink: [31, 35, 40], halo_mm: 0.8, halo: [255, 255, 255, 230], bold: true, closest_scale: Some(10_000.0), inside_only: false };
    let cad_lbl = LabelLook { column: "jibun", size_pt: 8.0, ink: [15, 23, 42], halo_mm: 0.0, halo: [255, 255, 255, 0], bold: false, closest_scale: Some(10_000.0), inside_only: false };
    let hkey = format!("{}designated:국가지정유산", crate::heritage_run::KEY_PREFIX);
    app.show_reference_vector_layer("ref_geology", "지질도(KIGAM 1:5만)", ref_spec("geology", Some(geo_lbl)));
    app.show_reference_vector_layer("ref_soil", "토양도(흙토람)", ref_spec("soil", Some(soil_lbl)));
    app.show_reference_vector_layer(&hkey, "국가지정유산", ref_spec("heritage", Some(her_lbl)));
    app.show_top_vector_layer("cadastral_near", "지적도", ref_spec("cadastral", Some(cad_lbl)));
    let ready = RefVectorData {
        origin: [0.0; 2], bbox: [0.0, 0.0, 10.0, 10.0], coords: vec![], runs: vec![],
        items: vec![Item { first_run: 0, run_count: 1, bbox: [0.0, 0.0, 10.0, 10.0], paint: 0, category: crate::ref_vector::data::NO_CATEGORY }],
        paints: vec![], categories: vec![], closed: true, points: false, rows: 1,
    };
    app.ref_vectors.set_ready("ref_geology", Drawn::Shapes(Arc::new(ready)));
    app.is_dirty = false;

    // P1-2 captions: geology -> 기호, soil -> 지형명, heritage(Map) -> 유적명, heritage(Drawing) -> 번호.
    for (sel, want) in [("지질도(KIGAM 1:5만)", "기호 표시"), ("토양도(흙토람)", "지형명 표시"), ("국가지정유산", "유적명 표시")] {
        app.right_inspector.selected_layer_key = Some(sel.to_owned());
        assert_eq!(app.layer_label_card_state().toggle_label, want);
    }
    app.active_tab = MainTab::Drawing;
    assert_eq!(app.layer_label_card_state().toggle_label, "번호 표시");
    app.active_tab = MainTab::Map;

    // P0-2(a,b,c): set_label keeps Shapes::Ready, source emits halo=None when off, and 0.6 mm survives OFF->ON.
    assert!(app.layer_label_set_color("ref_geology", [30, 58, 138]));
    assert!(app.layer_label_set_halo("ref_geology", false));
    assert!(app.ref_vectors.extent_of("ref_geology").is_some(), "set_label must not reset loaded shapes");
    let spec_off = app.ref_vectors.spec_of("ref_geology").unwrap();
    assert!(crate::ref_vector::labels::source("ref_geology", spec_off, &spec_off.label.unwrap()).look.halo.is_none());
    assert!(app.layer_label_set_halo("ref_geology", true));
    let ll_on = app.ref_vectors.spec_of("ref_geology").unwrap().label.unwrap();
    assert!((ll_on.halo_mm - 0.6).abs() < 1e-6, "custom 0.6 mm halo_mm must survive OFF->ON");
    assert!(!app.home_map.real_survey.label_views.contains_key("ref_geology"));

    // Cadastral starts at halo_mm=0 / alpha=0 -> toggling ON restores LABEL_HALO_MM and non-zero alpha.
    assert!(app.layer_label_set_halo("cadastral_near", true));
    let cad_on = app.ref_vectors.spec_of("cadastral_near").unwrap().label.unwrap();
    assert!((cad_on.halo_mm - LABEL_HALO_MM).abs() < 1e-6 && cad_on.halo[3] > 0);
}

#[test]
fn ref_vector_drag_value_shows_live_draft_and_commits_only_on_release() {
    let mut app = app_with_two_survey_layers();
    let geo_lbl = LabelLook { column: "기호", size_pt: 8.0, ink: [40, 40, 40], halo_mm: 0.6, halo: [255, 255, 255, 220], bold: false, closest_scale: None, inside_only: false };
    app.show_reference_vector_layer("ref_geology", "지질도(KIGAM 1:5만)", ref_spec("geology", Some(geo_lbl)));
    app.right_inspector.selected_layer_key = Some("지질도(KIGAM 1:5만)".to_owned());

    let ctx = egui::Context::default();
    set_display_settings_open(&ctx, true);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 320.0));
    let step = |app: &mut StrataAppState, events: Vec<Event>| {
        { let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), events, ..Default::default() }, |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_layer_display_settings(ui)));
        }); out.textures_delta.clear(); out }
    };

    let out0 = step(&mut app, vec![]);
    // egui 0.37.0 `DragValue::atoms` (`drag_value.rs:398-403`) paints value and suffix as separate text shapes.
    let drag_pos = out0.shapes.windows(2).find_map(|w| match (&w[0].shape, &w[1].shape) {
        (Shape::Text(val), Shape::Text(suf)) if val.galley.text() == "8.0" && suf.galley.text() == " pt" => Some(val.pos + val.galley.size() * 0.5),
        _ => None,
    }).expect("DragValue 8.0 pt text");

    // Press & drag +30 px: live preview moves off 8.0 pt while spec.label stays 8.0 pt until release.
    let _ = step(&mut app, vec![
        Event::PointerMoved(drag_pos),
        Event::PointerButton { pos: drag_pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    let drag_end = drag_pos + Vec2::new(30.0, 0.0);
    let _ = step(&mut app, vec![Event::PointerMoved(drag_end)]);
    let mid_out = step(&mut app, vec![Event::PointerMoved(drag_end)]);
    let mid_pt = mid_out.shapes.windows(2).find_map(|w| match (&w[0].shape, &w[1].shape) {
        (Shape::Text(val), Shape::Text(suf)) if suf.galley.text() == " pt" => Some(format!("{}{}", val.galley.text(), suf.galley.text())),
        _ => None,
    }).expect("live draft pt text");
    assert_ne!(mid_pt, "8.0 pt", "DragValue must display live draft during drag");
    assert!((app.ref_vectors.spec_of("ref_geology").unwrap().label.unwrap().size_pt - 8.0).abs() < 1e-5, "must not commit mid-drag");

    // Release commits and clears draft; layer switch also clears any stale draft.
    let _ = step(&mut app, vec![Event::PointerButton { pos: drag_end, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    assert!(app.ref_vectors.spec_of("ref_geology").unwrap().label.unwrap().size_pt > 8.5, "release must commit dragged pt");
    assert!(ctx.data(|d| d.get_temp::<(String, f64)>(egui::Id::unique("ka_layer_label_size_draft"))).is_none());
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("ka_layer_label_size_draft"), ("ref_geology".to_owned(), 25.0_f64)));
    app.right_inspector.selected_layer_key = Some("유구_면".to_owned());
    let _ = step(&mut app, vec![]);
    assert!(ctx.data(|d| d.get_temp::<(String, f64)>(egui::Id::unique("ka_layer_label_size_draft"))).is_none());
}

#[test]
fn expanded_display_settings_stays_inside_layer_card_above_file_drawer() {
    let mut app = app_with_two_survey_layers();
    app.right_inspector.selected_layer_key = Some("유구_면".to_owned());
    let ctx = egui::Context::default();
    set_display_settings_open(&ctx, true);
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(351.0, 683.0));
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().frame(egui::Frame::NONE).show(root_ui, |ui| app.paint_layer_pane_body(ui, false)));
    }); out.textures_delta.clear();
    // Use the bottom file-drawer heading (not the top header toggle button also labeled "파일함").
    let file_top = out.shapes.iter().rev().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == "파일함" => Some(t.pos.y),
        _ => None,
    }).expect("file drawer title");
    let card_bottom = out.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Text(t) if matches!(t.galley.text(), "유구_면 · 표시 설정" | "면적 표시" | "내용" | "크기" | "글자 색" | "흰 테두리 (위성·지적 위에서 읽기)") => Some(t.pos.y + t.galley.size().y),
        _ => None,
    }).fold(0.0_f32, f32::max);
    assert!(file_top >= UX_LAYER_CARD_HEIGHT, "expected bottom file drawer >= {UX_LAYER_CARD_HEIGHT}, got {file_top}");
    assert!(card_bottom > 0.0 && card_bottom <= UX_LAYER_CARD_HEIGHT && card_bottom < file_top, "card bottom {card_bottom} must stay inside layer card and above file drawer {file_top}");
}
