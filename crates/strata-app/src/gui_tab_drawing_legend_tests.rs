//! The rows of the legend of a sheet.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, text::TextFormat, vec2, FontFamily, Pos2, RawInput, Rect};
use strata_types::schema::DomainLayerKey;

use crate::app_state::StrataAppState;
use crate::gui_tab_map::LABEL_FONT_FAMILY;

/// Owner 2026-11-15: 「범례는 레이어가 선택일때 자동으로 배치되게하라」. The legend of a sheet lists the layers that
/// are checked in the legend panel, top to bottom, by the names the panel shows; unchecking a layer takes its
/// row out. The cadastral map is listed (its lines are on the sheet); the picture of a base map has no row,
/// and the rows of the 「유산」 button have none here: their sites are listed one by one.
#[test]
fn the_legend_lists_the_layers_checked_in_the_panel() {
    let mut app = StrataAppState::new_startup();
    app.left_layers.apply_default_basemaps();
    for key in [DomainLayerKey::ControlPoints, DomainLayerKey::FeatureLine, DomainLayerKey::FeaturePoly, DomainLayerKey::SurveyArea] {
        app.left_layers.ensure_domain_layer(key);
    }
    let panel: Vec<String> = app.left_layers.entries.iter().filter(|e| e.group != strata_types::schema::LegendGroup::Basemap).map(|e| e.label_ko.clone()).collect();
    assert_eq!(panel.len(), 5, "four layers of the survey and the cadastral map");
    assert!(app.left_layers.entries.iter().any(|e| e.group == strata_types::schema::LegendGroup::Basemap), "the satellite map is in the panel");
    assert_eq!(app.sheet_legend_layer_names(), panel, "the checked layers in the order of the panel, and no base map");

    // A ring has a row, its distance letters have none (the two rows the 버퍼 button makes, app_state_buffer.rs).
    for (key, name) in [("user:buffer_ring_500", "주변 500m"), ("user:buffer_label_500", "주변 500m 거리")] {
        let mut row = app.left_layers.entries.iter().find(|e| e.group == strata_types::schema::LegendGroup::SurveyData).unwrap().clone();
        (row.layer_key, row.label_ko) = (key.to_owned(), name.to_owned());
        app.left_layers.entries.insert(0, row);
    }
    assert_eq!(app.sheet_legend_layer_names()[..2], ["주변 500m".to_owned(), panel[0].clone()]);
    app.left_layers.entries.retain(|e| !e.layer_key.starts_with("user:buffer_"));

    app.home_map.real_survey.layer_visible.insert(panel[1].clone(), false);
    let checked: Vec<String> = panel.iter().filter(|name| **name != panel[1]).cloned().collect();
    assert_eq!(app.sheet_legend_layer_names(), checked, "an unchecked layer has no row");
}

/// The look of the legend's title as the sheet paints it, with a bold face in the fonts.
fn title_format(app: &mut StrataAppState) -> TextFormat {
    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    fonts.families.insert(FontFamily::Name(LABEL_FONT_FAMILY.into()), vec!["Ubuntu-Light".to_owned()]);
    ctx.set_fonts(fonts);
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))), ..Default::default() };
    let mut found = None;
    // The fonts are taken at the start of the next pass.
    for _ in 0..2 {
        let mut out = ctx.run_pass(raw.clone(), |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_drawing_sheet(ui)));
        }); out.textures_delta.clear();
        let title = app.drawing.sheet.legend_title.clone();
        found = out.shapes.iter().find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == title => Some(text.galley.job.sections[0].format.clone()),
            _ => None,
        });
    }
    found.expect("the legend has its title")
}

/// The 「B」 and 「I」 of the legend set its title as the C++ does (`KaDrawingStudio.cpp:2368-2369, 2372`): bold
/// while 「B」 is on, which it is at first, and slanted while 「I」 is on.
#[test]
fn bold_and_italic_set_the_title_of_the_legend() {
    let mut app = StrataAppState::new_startup();
    let first = title_format(&mut app);
    assert_eq!((first.font_id.family, first.italics), (FontFamily::Name(LABEL_FONT_FAMILY.into()), false));
    app.drawing.sheet.legend_bold = false;
    app.drawing.sheet.legend_italic = true;
    let changed = title_format(&mut app);
    assert_eq!((changed.font_id.family, changed.italics), (FontFamily::Proportional, true));
}

/// C++ `LayoutService.cpp:1369-1394`, `GeologyMapService.cpp:358-362`, `BasemapOps.cpp:2087`
/// omit rules while preserving OC4 (`vworld_cadastral_wms`) and vector reference layers.
#[test]
fn cpp_legend_omit_rules_preserve_oc4_cadastral_and_vector_reference_layers() {
    use crate::left_layer_panel::LayerTreeEntry;
    use strata_types::schema::LegendGroup;

    let mut app = StrataAppState::new_startup();
    app.left_layers.apply_default_basemaps();
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);

    let entry = |key: &str, name: &str, group: LegendGroup| LayerTreeEntry {
        layer_key: key.to_owned(),
        label_ko: name.to_owned(),
        group,
        visible: true,
        opacity: 1.0,
        brightness: 0.0,
        read_only: true,
        snap_enabled: false,
        feature_count: 1,
    };
    for row in [
        entry("ref_geology", "지질도(KIGAM 1:5만)", LegendGroup::ReferenceMap),
        entry("ref_soil", "토양도", LegendGroup::ReferenceMap),
        entry("ref_river", "수계도", LegendGroup::ReferenceMap),
        entry("ref_topo", "수치지형도", LegendGroup::ReferenceMap),
        entry("ref_dem_relief", "지형 음영", LegendGroup::ReferenceMap),
        entry("ref_dem", "DEM", LegendGroup::ReferenceMap),
        entry("picture:scan", "도면사진", LegendGroup::ReferenceMap),
        entry("ref_geology_struct", "단층추정", LegendGroup::ReferenceMap),
        entry("ref_soil_pic", "흙토람 그림", LegendGroup::ReferenceMap),
        entry("ref_geo_shade", "지질 음영", LegendGroup::ReferenceMap),
        entry("cadastral_near", "지적도 · 조사 주변 5km", LegendGroup::Cadastral),
        entry("ref_heritage:designated_heritage:국가지정유산", "국가지정유산", LegendGroup::ReferenceMap),
        entry("user:buffer_label_500", "주변 500m 거리", LegendGroup::SurveyData),
    ] {
        app.left_layers.entries.push(row);
    }

    let names = app.sheet_legend_layer_names();
    assert_eq!(
        names,
        vec![
            "연속지적도 (VWorld WMS)",
            "조사구역",
            "지질도(KIGAM 1:5만)",
            "토양도",
            "수계도",
            "수치지형도",
        ],
        "OC4 vworld_cadastral_wms and vector reference layers stay; C++ omitted / raster / heritage / label rows drop"
    );

    // Direct name-predicate coverage (`LayoutService.cpp:1369-1379`, `GeologyMapService.cpp:358-362`).
    for omitted in [
        "",
        "   ",
        "layout_blank",
        "도면번호",
        "흙토람 그림",
        "지질 음영",
        "지형 음영",
        "위성",
        "VWorld 위성",
        "Google 위성 하이브리드",
        "지적 본번",
        "지적 부번",
        "부정합",
        "주향경사",
        "지질경계",
        "단층추정",
    ] {
        assert!(super::sheet_legend_omits_layer_name(omitted), "must omit {omitted:?}");
    }

    // Backed survey table with 0 features is omitted; once populated with >=1 feature it appears.
    let dir = tempfile::tempdir().unwrap();
    let gpkg = dir.path().join("legend_empty.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&gpkg, strata_types::crs::WorkCrs::Epsg5187).unwrap();
    let mut backed = StrataAppState::new_startup();
    backed.start_new_survey_project_with_path("범례시험", &gpkg, strata_types::crs::WorkCrs::Epsg5187);
    backed.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    backed.left_layers.ensure_domain_layer(DomainLayerKey::ControlPoints);
    if let Some(table) = backed.survey_tables.iter_mut().find(|t| t.table == "control_points") {
        table.layer.add_unsaved_feature("POINT (200000 400000)".to_owned(), Default::default());
    }
    let backed_names = backed.sheet_legend_layer_names();
    assert!(!backed_names.contains(&"조사구역".to_owned()), "empty backed survey_area table omitted");
    assert!(backed_names.contains(&"기준점".to_owned()), "populated backed control_points table included");
    assert!(backed_names.contains(&"연속지적도 (VWorld WMS)".to_owned()), "OC4 kept on opened survey");
}

/// `sheet_legend_pdf_names()` matches painted legend rows: numbered `"<N> <name>"` sites at small
/// scales and heritage kind names at `<= 1:5,000` with `show_site_names_under_5000` (`HeritageLayoutNumbers.cpp:1237-1316`).
#[test]
fn sheet_legend_pdf_names_switches_between_numbered_sites_and_kinds() {
    use std::sync::Arc;
    use crate::left_layer_panel::LayerTreeEntry;
    use crate::sheet_numbers::Badge;
    use strata_types::schema::LegendGroup;

    let mut app = StrataAppState::new_startup();
    app.left_layers.apply_default_basemaps();
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    for (key, title) in [
        ("ref_heritage:designated_heritage:국가지정유산", "국가지정유산"),
        ("ref_heritage:buried_heritage_area:매장유산유존지역", "매장유산유존지역"),
    ] {
        app.left_layers.entries.push(LayerTreeEntry {
            layer_key: key.to_owned(),
            label_ko: title.to_owned(),
            group: LegendGroup::ReferenceMap,
            visible: true,
            opacity: 1.0,
            brightness: 0.0,
            read_only: true,
            snap_enabled: false,
            feature_count: 2,
        });
    }
    let mk_badge = |key: &str, kind: &'static str, name: &str, number: u32, colour: [u8; 3]| Badge {
        layer_key: key.to_owned(),
        kind,
        name: name.to_owned(),
        number,
        colour,
        at: [200_000.0, 400_000.0],
        placed: [200_000.0, 400_000.0],
        ground: Vec::new(),
    };
    app.drawing.legend_badges = Arc::from(vec![
        mk_badge("ref_heritage:designated_heritage:국가지정유산", "지정유산", "가 산성", 1, [0x8E, 0x44, 0xAD]),
        mk_badge("ref_heritage:designated_heritage:국가지정유산", "지정유산", "나 고분", 2, [0x8E, 0x44, 0xAD]),
        mk_badge("ref_heritage:buried_heritage_area:매장유산유존지역", "매장유산유존지역", "다 산포지", 1, [0x2E, 0x86, 0xC1]),
    ]);

    app.drawing.sheet.scale_denominator = 10_000;
    app.drawing.sheet.show_site_names_under_5000 = false;
    assert_eq!(
        app.sheet_legend_pdf_names(),
        vec!["연속지적도 (VWorld WMS)", "조사구역", "1 가 산성", "2 나 고분", "1 다 산포지"]
    );

    // At 1:5,000 with site names enabled, legend switches to unique kind names.
    app.drawing.sheet.scale_denominator = 5_000;
    app.drawing.sheet.show_site_names_under_5000 = true;
    assert_eq!(
        app.sheet_legend_pdf_names(),
        vec!["연속지적도 (VWorld WMS)", "조사구역", "지정유산", "매장유산유존지역"]
    );

    // Turning off layout numbers for one heritage row immediately removes it from PDF legend names.
    app.toggle_sheet_numbers("국가지정유산");
    assert_eq!(
        app.sheet_legend_pdf_names(),
        vec!["연속지적도 (VWorld WMS)", "조사구역", "매장유산유존지역"]
    );
}

/// Preserves Owner Customization OC1: 6.0pt rounded white legend frame with 0.9pt ink stroke inside paper.
#[test]
fn oc1_legend_frame_keeps_6pt_rounded_corners_on_white_sheet() {
    let mut app = StrataAppState::new_startup();
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    let ctx = egui::Context::default();
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))), ..Default::default() };
    let mut out = ctx.run_pass(raw, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_drawing_sheet(ui)));
    }); out.textures_delta.clear();
    let fill_rect = out.shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Rect(r) if r.fill == egui::Color32::from_rgba_unmultiplied(255, 255, 255, 245) => Some(r.clone()),
        _ => None,
    }).expect("OC1 white translucent legend fill");
    assert_eq!(fill_rect.corner_radius, egui::CornerRadius::same(6), "OC1 6.0pt rounded fill");
    let stroke_rect = out.shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Rect(r) if r.rect == fill_rect.rect && (r.stroke.width - 0.9).abs() < 1e-3 => Some(r.clone()),
        _ => None,
    }).expect("OC1 0.9pt legend stroke");
    assert_eq!(stroke_rect.corner_radius, egui::CornerRadius::same(6), "OC1 6.0pt rounded stroke");
}
