//! Regression tests for S3-6-FIX1: P0-1 (`SheetScene` cache swap & live async Drawing slot),
//! P0-2 (offline picture-only PDF backdrop & submit README), P1-2 (overview/XY density),
//! P1-3 (SurveyData stacking guard & unified offscreen ink rendering), P1-5 (CRS retention,
//! EPSG:4326 meter sizing, fail-closed mesh).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, RawInput, Rect, Vec2};
use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;
use strata_canvas2d::viewport::ViewportTransform;
use strata_engine::PictureInfo;
use strata_types::crs::WorkCrs;
use strata_types::schema::DomainLayerKey;

use super::paint::{paint_picture_mesh, serves_slot};
use super::{picture_layer_of, PictureLayer, Wanted};
use crate::app_state::StrataAppState;
use crate::gui_tab_drawing::sheet_raster::Textures;
use crate::gui_tab_drawing::sheet_scene::SheetScene;
use crate::dialogs_modal::map_offscreen_render::{render_map_rgb888, MapRenderSnapshot, PictureRenderItem};

fn make_rgb_tif(dir: &Path, name: &str, size: [usize; 2], gt: [f64; 6], epsg: Option<u32>, fill: impl Fn(usize, usize) -> [u8; 3]) -> PathBuf {
    let mut mem = DriverManager::get_driver_by_name("MEM").unwrap().create_with_band_type::<u8, _>("", size[0], size[1], 3).unwrap();
    let mut bands = [Vec::with_capacity(size[0] * size[1]), Vec::with_capacity(size[0] * size[1]), Vec::with_capacity(size[0] * size[1])];
    for r in 0..size[1] {
        for c in 0..size[0] {
            let rgb = fill(c, r);
            for b in 0..3 {
                bands[b].push(rgb[b]);
            }
        }
    }
    for (idx, data) in bands.into_iter().enumerate() {
        mem.rasterband(idx + 1).unwrap().write((0, 0), (size[0], size[1]), &mut Buffer::new((size[0], size[1]), data)).unwrap();
    }
    mem.set_geo_transform(&gt).unwrap();
    if let Some(code) = epsg {
        mem.set_spatial_ref(&SpatialRef::from_epsg(code).unwrap()).unwrap();
    }
    let path = dir.join(name);
    mem.create_copy(&DriverManager::get_driver_by_name("GTiff").unwrap(), &path, &Default::default()).unwrap();
    path
}

fn offline_survey(dir: &Path) -> StrataAppState {
    let path = dir.join("현장.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&path, WorkCrs::Epsg5187).unwrap();
    let mut app = StrataAppState::new_startup();
    app.start_new_survey_project_with_path("현장", &path, WorkCrs::Epsg5187);
    app.home_map.real_survey.layer_visible.insert("위성지도 (VWorld)".to_owned(), false);
    app.home_map.real_survey.layer_visible.insert("연속지적도 (VWorld WMS)".to_owned(), false);
    app
}

/// P0-1: Live Drawing Studio (`CentralPanel`, which inherits `LayerId::background()`) must use
/// its own async `SLOT_DRAWING` without blocking frame 0 or clobbering `SLOT_MAP`, and
/// `sheet_raster::Textures::apply` must honor `delta.free` on the subsequent pass.
#[test]
fn live_drawing_slot_is_async_isolated_from_map_and_textures_honor_free() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = offline_survey(dir.path());
    let tif = make_rgb_tif(dir.path(), "live.tif", [64, 64], [219_000.0, 1.0, 0.0, 360_064.0, 0.0, -1.0], Some(5187), |_, _| [80, 120, 160]);
    app.activate_drawer_file(&tif);
    app.drawing.sheet_center = Some([219_032.0, 360_032.0]);
    app.drawing.sheet.scale_denominator = 1_000;

    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 297.0));
    // First live Drawing Studio pass spawns async worker into SLOT_DRAWING (not synchronous!).
    ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            let f = app.sheet_frame_for(rect, rect, 1.0, ui.painter_at(rect), false);
            app.paint_sheet_reference_layers(&f);
        }));
    }).textures_delta.clear();
    assert!(app.pictures.layers[0].shown().is_none(), "live Drawing Studio must not touch SLOT_MAP");

    let deadline = Instant::now() + Duration::from_secs(10);
    while app.pictures.layers[0].drawing_shown().is_none() && Instant::now() < deadline {
        ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
                let f = app.sheet_frame_for(rect, rect, 1.0, ui.painter_at(rect), false);
                app.paint_sheet_reference_layers(&f);
            }));
        }).textures_delta.clear();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.pictures.layers[0].drawing_shown().is_some(), "live Drawing slot must load asynchronously");
    assert!(app.pictures.layers[0].shown().is_none(), "SLOT_MAP remains completely isolated");

    // Verify `Textures::apply` honors `delta.free` on the next pass (no unbounded leak).
    let mut textures = Textures::default();
    let mut out1 = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        let h = ctx.load_texture("ephemeral", egui::ColorImage::filled([4, 4], Color32::RED), egui::TextureOptions::NEAREST);
        ctx.layer_painter(egui::LayerId::background()).image(h.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    });
    textures.apply(&mut out1.textures_delta);
    let len_after_drop_pass = textures.len();
    let mut out2 = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |_| {});
    textures.apply(&mut out2.textures_delta);
    assert!(textures.len() < len_after_drop_pass, "delta.free must evict retired textures on next pass");
}

/// P0-2: Offline picture-only `SheetScene::new_backdrop` and `sheet_pdf_map_jpeg` render the
/// aligned scan, and `submit_reference_lines_with` lists aligned pictures while omitting pending ones.
#[test]
fn offline_picture_only_backdrop_and_submit_readme_include_aligned_picture() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = offline_survey(dir.path());
    let tif = make_rgb_tif(dir.path(), "조사도.tif", [64, 64], [219_000.0, 1.0, 0.0, 360_064.0, 0.0, -1.0], Some(5187), |_, _| [30, 140, 60]);
    app.activate_drawer_file(&tif);
    // Add a second unreferenced (align_pending) picture to prove README omits unaligned layers.
    let raw_png = dir.path().join("미정합.png");
    image::save_buffer(&raw_png, &vec![240_u8; 32 * 32 * 3], 32, 32, image::ColorType::Rgb8).unwrap();
    app.activate_drawer_file(&raw_png);
    app.drawing.sheet_center = Some([219_032.0, 360_032.0]);
    app.drawing.sheet.scale_denominator = 1_000;

    assert!(app.has_visible_sheet_pictures(), "aligned visible picture must trigger sheet backdrop");
    let mut scene = SheetScene::new_backdrop([297.0, 210.0], 1.5, 72.0);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !scene.settled_local() && Instant::now() < deadline {
        scene.pass(&mut app);
        if !scene.is_quiet() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert!(scene.settled_local());
    assert!(app.has_rendered_sheet_backdrop(&scene));
    let pic = scene.raster().paint();
    assert_eq!(pic.unknown_pictures, 0);
    let chrome = app.drawing.sheet.standard_chrome().map;
    let cx = ((chrome.x_mm + chrome.width_mm * 0.5) / 25.4 * 72.0) as usize;
    let cy = ((chrome.y_mm + chrome.height_mm * 0.5) / 25.4 * 72.0) as usize;
    assert_eq!(pic.at([cx, cy]), [30, 140, 60], "backdrop-only SheetScene must render aligned picture");

    let (jpeg, [jw, jh]) = app.sheet_pdf_map_jpeg().expect("offline picture-only sheet_pdf_map_jpeg must produce JPEG");
    assert!(jw > 0 && jh > 0 && !jpeg.is_empty());
    let decoded = image::load_from_memory(&jpeg).unwrap().to_rgb8();
    let mid = decoded.get_pixel(jw / 2, jh / 2).0;
    // JPEG compression tolerance +-12 around [30, 140, 60].
    assert!(mid[0] < 50 && mid[1] > 120 && mid[2] < 80, "decoded backdrop JPEG center should be green scan, got {mid:?}");
}

/// P1-2: `serves_slot` checks unpadded visibility and BOTH X and Y densities.
#[test]
fn serves_slot_checks_unpadded_window_and_both_xy_densities() {
    let ctx = egui::Context::default();
    let tex = ctx.load_texture("t", egui::ColorImage::filled([4, 4], Color32::WHITE), egui::TextureOptions::NEAREST);
    let shown = (Wanted { window: [10, 10, 100, 100], size: [100, 50] }, tex, 0);
    let visible = [20, 20, 50, 50];
    // Padded want extends outside shown.window, yet visible is covered and X/Y density matches (1.0 & 0.5).
    let padded_same = Wanted { window: [0, 0, 120, 120], size: [120, 60] };
    assert!(serves_slot(Some(&shown), visible, &padded_same, 0), "unpadded visible coverage must suffice");
    // Require higher Y density (1.0): X matches (1.0 >= 0.8), Y fails (0.5 < 0.8) -> must reject!
    let finer_y = Wanted { window: [0, 0, 120, 120], size: [120, 120] };
    assert!(!serves_slot(Some(&shown), visible, &finer_y, 0), "Y-axis under-sampling must not pass serves_slot");
}

/// P1-3: `is_underlay_row` never pushes a picture above `SurveyData`, and `map_offscreen_render`
/// unifies ink-scan display vs color aerial GeoTIFF preservation.
#[test]
fn picture_never_jumps_above_survey_data_and_offscreen_matches_ink_and_aerial_rules() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.left_layers.ensure_domain_layer(DomainLayerKey::SurveyArea);
    // Even if a SurveyData entry's label mentions "지적", a ReferenceMap picture must stay below it.
    app.left_layers.entries[0].label_ko = "조사구역 지적경계".to_owned();
    app.left_layers.add_cadastral_wms_layer();
    app.left_layers.add_satellite_basemap_layer();

    let scan_tif = make_rgb_tif(dir.path(), "paper_scan.tif", [32, 32], [219_000.0, 1.0, 0.0, 360_032.0, 0.0, -1.0], Some(5187), |c, _| {
        if c == 16 { [40, 40, 40] } else { [252, 252, 252] }
    });
    let (layer, _) = picture_layer_of(&scan_tif, "picture:paper_scan".to_owned(), 5187).unwrap();
    app.put_picture_row(layer, "paper_scan");
    let pos = |k: &str| app.left_layers.entries.iter().position(|e| e.layer_key == k).unwrap();
    assert!(pos(DomainLayerKey::SurveyArea.id()) < pos("picture:paper_scan"), "picture must stay below SurveyData");
    assert!(pos("picture:paper_scan") < pos("vworld_cadastral_wms"), "picture must stack above cadastral");

    // Offscreen render of paper scan: white paper stays white (transparent over white backdrop), ink col 16 turns black!
    let snap = MapRenderSnapshot {
        width: 32, height: 32, dpi: 96.0, work_epsg: 5187,
        extent: [219_000.0, 360_000.0, 219_032.0, 360_032.0],
        geo_transform: [219_000.0, 1.0, 0.0, 360_032.0, 0.0, -1.0],
        tiles: vec![],
        pictures: vec![PictureRenderItem {
            file: scan_tif, size: [32, 32], transform: [219_000.0, 1.0, 0.0, 360_032.0, 0.0, -1.0],
            source_epsg: Some(5187), knock_out_white: false, brightness: 0, opacity: 1.0,
        }],
        ref_vectors: vec![], survey: vec![], extra: Default::default(), source_rasters: vec![],
    };
    let rgb = render_map_rgb888(&snap, &AtomicBool::new(false)).unwrap();
    let px = |c: usize, r: usize| [rgb[(r * 32 + c) * 3], rgb[(r * 32 + c) * 3 + 1], rgb[(r * 32 + c) * 3 + 2]];
    assert_eq!(px(4, 16), [255, 255, 255], "paper background must knock out cleanly in offscreen render");
    assert_eq!(px(16, 16), [0, 0, 0], "dark ink line [40,40,40] must darken to black in offscreen render");
}

/// P1-5: `picture_layer_of` retains `info.epsg` even when matching `work_epsg`, EPSG:4326 degree
/// rasters size in metres per axis (not 1x1), and `paint_picture_mesh` fails closed on unknown CRS.
#[test]
fn crs_retained_4326_sized_in_metres_and_unknown_crs_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    let tif5187 = make_rgb_tif(dir.path(), "e5187.tif", [16, 16], [219_000.0, 1.0, 0.0, 360_016.0, 0.0, -1.0], Some(5187), |_, _| [100, 100, 100]);
    let (layer5187, _) = picture_layer_of(&tif5187, "picture:e5187".to_owned(), 5187).unwrap();
    assert_eq!(layer5187.source_epsg, Some(5187), "must retain EPSG:5187 for future 5187<->5186 switches");

    // EPSG:4326 raster near Gyeongju (129.2E, 35.85N) with 0.00001 deg/px (~0.90m E, ~1.11m N).
    let info4326 = PictureInfo { width: 200, height: 200, bands: 3, transform: Some([129.2, 0.00001, 0.0, 35.852, 0.0, -0.00001]), epsg: Some(4326) };
    let layer4326 = PictureLayer::new("picture:wgs".to_owned(), PathBuf::from("wgs.tif"), &info4326, info4326.transform.unwrap(), Some(4326), false, false);
    let view5187 = layer4326.work_box(5187).expect("4326 -> 5187 work_box");
    let want = layer4326.wanted(view5187, 1.0, 5187).expect("wanted for EPSG:4326 raster");
    assert!(want.size[0] >= 150 && want.size[1] >= 150, "EPSG:4326 raster must size in metres, not collapse to 1x1: {want:?}");

    // Fail-closed: unknown CRS (EPSG:999999) must paint zero vertices and return false.
    let bad = PictureLayer::new("picture:bad".to_owned(), PathBuf::from("bad.tif"), &info4326, [219_000.0, 1.0, 0.0, 360_016.0, 0.0, -1.0], Some(999_999), false, false);
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 200.0));
    let vp = ViewportTransform::new([219_008.0, 360_008.0], 1.0, [200.0, 200.0]);
    let mut painted = true;
    let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        let tex = ctx.load_texture("b", egui::ColorImage::filled([4, 4], Color32::RED), egui::TextureOptions::NEAREST);
        let p = ctx.layer_painter(egui::LayerId::background());
        painted = paint_picture_mesh(&bad, Wanted { window: [0, 0, 16, 16], size: [16, 16] }, &tex, &p, rect, &vp, (5187, 1.0));
    }); out.textures_delta.clear();
    assert!(!painted, "unknown CRS must fail closed in paint_picture_mesh");
    assert!(out.shapes.is_empty(), "failed CRS transform must emit zero shapes");
}
