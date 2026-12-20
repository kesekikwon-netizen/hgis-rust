//! Tests for DEM hillshade menu routing, execution, and `"음영기복"` reference layer loading
//! (`target/cpp-ref/src/app/MainWindow.cpp:1707-1774`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::ActiveModalDialog;

fn write_fixture_dem(path: &Path, epsg: u32, gt: [f64; 6]) {
    let drv = DriverManager::get_driver_by_name("GTiff").unwrap();
    let mut ds = drv.create_with_band_type::<f32, _>(path, 16, 16, 1).unwrap();
    ds.set_geo_transform(&gt).unwrap();
    ds.set_spatial_ref(&SpatialRef::from_epsg(epsg).unwrap()).unwrap();
    let mut data = Vec::with_capacity(256);
    for y in 0..16 {
        for x in 0..16 {
            #[allow(clippy::cast_precision_loss)]
            data.push(100.0 + x as f32 * 4.0 + y as f32 * 2.0);
        }
    }
    let mut band = ds.rasterband(1).unwrap();
    band.set_no_data_value(Some(-9999.0)).unwrap();
    band.write((0, 0), (16, 16), &mut Buffer::new((16, 16), data)).unwrap();
}

#[test]
fn dem_menu_hillshade_opens_hillshade_modal_not_dem_class() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("site.tif");
    write_fixture_dem(&dem, 5187, [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0]);

    let mut app = StrataAppState::new_startup();
    app.modals.dem_hillshade.pick_path_override = Some(dem.clone());
    app.run_dem_menu_action("DEM 파일로 음영 만들기…");
    assert_eq!(app.modals.active, Some(ActiveModalDialog::DemHillshade));
    assert_ne!(app.modals.active, Some(ActiveModalDialog::DemClass));
    assert_eq!(app.modals.dem_hillshade.dem_path, dem);
}

#[test]
fn hillshade_generates_file_and_loads_reference_layer_named_hillshade() {
    let dir = tempfile::tempdir().unwrap();
    let survey = dir.path().join("조사").join("demo.gpkg");
    std::fs::create_dir_all(survey.parent().unwrap()).unwrap();
    std::fs::write(&survey, b"").unwrap();
    let dem = dir.path().join("dem_5187.tif");
    write_fixture_dem(&dem, 5187, [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0]);

    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(survey);
    app.open_dem_hillshade_for_file(dem);
    app.start_dem_hillshade_job();
    for _ in 0..200 {
        if !app.poll_dem_hillshade_job() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let expected_out = dir.path().join("조사").join("지형분석").join("dem_5187_hillshade.tif");
    assert!(expected_out.is_file(), "hillshade file must exist at {}", expected_out.display());
    let row = app
        .left_layers
        .entries
        .iter()
        .find(|e| e.label_ko == "음영기복")
        .expect("음영기복 legend entry");
    assert_eq!(row.group, LegendGroup::ReferenceMap);
    assert!(row.layer_key.starts_with(crate::app_state::picture_layers::PICTURE_PREFIX));
    assert!(app.pictures.layers.iter().any(|l| l.file == expected_out));
    assert_eq!(
        app.home_map.draw_guide_message.as_deref(),
        Some("음영기복을 참조 지도에 올렸습니다.")
    );
}

#[test]
fn survey_switch_during_hillshade_discards_stale_layer() {
    let dir = tempfile::tempdir().unwrap();
    let survey_a = dir.path().join("조사A").join("a.gpkg");
    let survey_b = dir.path().join("조사B").join("b.gpkg");
    std::fs::create_dir_all(survey_a.parent().unwrap()).unwrap();
    std::fs::create_dir_all(survey_b.parent().unwrap()).unwrap();
    std::fs::write(&survey_a, b"").unwrap();
    std::fs::write(&survey_b, b"").unwrap();
    let dem = dir.path().join("dem_5187.tif");
    write_fixture_dem(&dem, 5187, [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0]);

    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(survey_a);
    app.open_dem_hillshade_for_file(dem);
    app.start_dem_hillshade_job();
    // Switch active survey while worker is in flight.
    app.survey_path = Some(survey_b);
    for _ in 0..200 {
        if !app.poll_dem_hillshade_job() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        !app.left_layers.entries.iter().any(|e| e.label_ko == "음영기복"),
        "stale hillshade from survey A must not pollute survey B"
    );
    assert!(app.pictures.layers.is_empty());
}

#[test]
fn escape_key_closes_idle_hillshade_modal() {
    let dir = tempfile::tempdir().unwrap();
    let dem = dir.path().join("dem_esc.tif");
    write_fixture_dem(&dem, 5187, [200_000.0, 1.0, 0.0, 500_000.0, 0.0, -1.0]);

    let mut app = StrataAppState::new_startup();
    app.open_dem_hillshade_for_file(dem);
    let ctx = eframe::egui::Context::default();
    let mut raw = eframe::egui::RawInput {
        screen_rect: Some(eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(1000.0, 700.0),
        )),
        ..Default::default()
    };
    raw.events.push(eframe::egui::Event::Key {
        key: eframe::egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: eframe::egui::Modifiers::NONE,
    });
    let mut open = true;
    ctx.run_pass(raw, |ctx| {
        crate::dialogs_modal::dlg_dem_hillshade::render_dem_hillshade(&mut app, ctx, &mut open);
    }).textures_delta.clear();
    assert!(!open, "Escape key must close idle hillshade modal");
}
