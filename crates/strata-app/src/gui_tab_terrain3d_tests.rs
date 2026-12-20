//! Terrain 3D tab tests (`target/cpp-ref/src/app/KaTerrain3dStudio.cpp:84-149`, `:425-482`, `:541-548`;
//! `target/cpp-ref/tests/test_terrain_3d.cpp`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::AtomicBool;

use eframe::egui::{self, Color32, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;
use strata_terrain3d::terrain3d_camera::visible_width_at_target;
use strata_types::crs::WorkCrs;

use super::gui_tab_terrain3d_export::{
    compose_export_rgb888, dem_world_rect, export_rendered_to_path, north_azimuth_deg,
    scale_bar_segment_m,
};
use super::gui_tab_terrain3d_render::{build_scene_sync, NO_DEM_MSG};
use super::{capture_scene_build_request, discover_dem_source};
use crate::app_state::{MainTab, StrataAppState};

#[derive(Default)]
struct FrameOut {
    texts: Vec<String>,
    nodes: Vec<(String, bool, Option<Rect>)>,
    shapes: Vec<egui::epaint::ClippedShape>,
}

fn collect_texts(shapes: &[Shape], out: &mut Vec<String>) {
    for s in shapes {
        match s {
            Shape::Text(t) => out.push(t.galley.job.text.clone()),
            Shape::Vec(v) => collect_texts(v, out),
            _ => {}
        }
    }
}

fn run_frame(ctx: &egui::Context, time: f64, events: Vec<Event>, mut paint: impl FnMut(&egui::Context)) -> FrameOut {
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 900.0))), time: Some(time), events, ..RawInput::default() };
    let mut out = ctx.run_pass(raw, &mut paint); out.textures_delta.clear();
    let mut texts = Vec::new();
    for cs in &out.shapes { collect_texts(std::slice::from_ref(&cs.shape), &mut texts); }
    let nodes = out.platform_output.accesskit_update.map_or_else(Vec::new, |u| {
        u.nodes.iter().filter_map(|(_, n)| {
            let b = n.bounds().map(|b| Rect::from_min_max(Pos2::new(b.x0 as f32, b.y0 as f32), Pos2::new(b.x1 as f32, b.y1 as f32)));
            n.label().map(|l| (l.to_owned(), n.is_disabled(), b))
        }).collect()
    });
    FrameOut { texts, nodes, shapes: out.shapes }
}

fn run_tab(app: &mut StrataAppState, ctx: &egui::Context, t: f64, events: Vec<Event>) -> FrameOut {
    run_frame(ctx, t, events, |ctx| { ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.render_terrain3d_tab_ui(ctx, ui))); })
}

fn wait_idle(app: &mut StrataAppState, ctx: &egui::Context, mut t: f64) -> FrameOut {
    for _ in 0..120 {
        let _ = run_tab(app, ctx, t, vec![]);
        t += 0.05;
        if !app.home_map.terrain3d.is_busy() { break; }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!app.home_map.terrain3d.is_busy(), "worker must finish without hanging");
    run_tab(app, ctx, t, vec![])
}

fn click_workspace_btn(app: &mut StrataAppState, ctx: &egui::Context, base_t: f64, label: &str) -> FrameOut {
    let mut last = FrameOut::default();
    for step in 0..3 { last = run_frame(ctx, base_t + f64::from(step) * 0.1, vec![], |ctx| { let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui)); }); }
    let at = last.nodes.iter().find(|(l, _, _)| l == label).and_then(|(_, _, b)| *b).expect("button bounds").center();
    let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::default() };
    for (dt, ev) in [(0.4, Event::PointerMoved(at)), (0.5, press(true)), (0.6, press(false))] {
        let _ = run_frame(ctx, base_t + dt, vec![ev], |ctx| { let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui)); });
    }
    run_frame(ctx, base_t + 0.7, vec![], |ctx| { let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui)); })
}

fn assert_plain_white_right_view(shapes: &[egui::epaint::ClippedShape]) {
    fn walk(shape: &Shape, whites: &mut usize) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, whites)),
            Shape::Rect(r) if r.rect.left() > 190.0 => {
                assert!(r.fill == Color32::WHITE || r.fill == Color32::TRANSPARENT, "non-white rect: {:?}", r.fill);
                if r.fill == Color32::WHITE && r.rect.width() > 400.0 { *whites += 1; }
            }
            Shape::Text(t) => assert!(t.pos.x <= 270.0, "unexpected text in right view: {:?}", t.galley.job.text),
            Shape::Mesh(m) => assert!(m.vertices.iter().all(|v| v.pos.x <= 270.0), "unexpected mesh in right view"),
            _ => {}
        }
    }
    let mut whites = 0usize;
    shapes.iter().for_each(|cs| walk(&cs.shape, &mut whites));
    assert!(whites >= 1, "right view must paint a plain white rect");
}

fn write_ramp_dem(path: &Path, epsg: Option<u32>, gt: [f64; 6]) {
    let drv = DriverManager::get_driver_by_name("GTiff").expect("GTiff");
    let mut ds = drv.create_with_band_type::<f32, _>(path, 16, 16, 1).expect("create tif");
    ds.set_geo_transform(&gt).expect("gt");
    if let Some(code) = epsg { ds.set_spatial_ref(&SpatialRef::from_epsg(code).expect("epsg")).expect("srs"); }
    let vals: Vec<f32> = (0..256).map(|i| 30.0 + ((i % 16) * 3 + (i / 16) * 2) as f32).collect();
    let mut buf = gdal::raster::Buffer::new((16, 16), vals);
    ds.rasterband(1).expect("band").write((0, 0), (16, 16), &mut buf).expect("write");
}

#[test]
fn empty_state_cpp_order_white_view_enabled_autofill_and_no_scene_guards() {
    let dir = tempfile::tempdir().unwrap();
    let gpkg = dir.path().join("demo.gpkg");
    std::fs::write(&gpkg, b"").unwrap();
    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(gpkg);
    app.open_studio_tab(MainTab::Terrain3d);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();

    let out = wait_idle(&mut app, &ctx, 0.0);
    let expected = [
        "입체지형",
        "지금 지도에 보이는 화면을 고해상 입체로 만듭니다. 탭을 열면 자동으로 시작합니다.",
        "화면을 입체로", "이미지 저장", "입체지형 도면출력", "높이 과장", "2.0", " 배", NO_DEM_MSG,
    ];
    let mut prev = None;
    for exp in expected {
        let start = prev.map_or(0, |i: usize| i + 1);
        let rel = out.texts[start..].iter().position(|t| t == exp).unwrap_or_else(|| panic!("missing {exp:?} in {:?}", out.texts));
        prev = Some(start + rel);
    }
    assert!(!out.texts.iter().any(|t| t.contains("지시 W-56")), "DEFERRED_W56 must be removed");
    let (_, disabled, _) = out.nodes.iter().find(|(l, _, _)| l == "화면을 입체로").cloned().expect("autofill node");
    assert!(!disabled, "화면을 입체로 must be enabled");
    for forbidden in ["표면에 입힐 그림", "시점 프리셋", "DEM 160×160", "굴착 토량", "드레이핑", "DEM 열기", "파일함"] {
        assert!(!out.texts.iter().any(|t| t.contains(forbidden)), "unexpected {forbidden:?}");
    }
    assert_plain_white_right_view(&out.shapes);

    // Drag/wheel over empty right view change nothing.
    let p = Pos2::new(760.0, 450.0);
    let _ = run_tab(&mut app, &ctx, 1.0, vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() }]);
    let after = run_tab(&mut app, &ctx, 1.1, vec![Event::PointerMoved(Pos2::new(820.0, 490.0)), Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: Vec2::new(0.0, 3.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::default() }]);
    assert_plain_white_right_view(&after.shapes);

    // No-scene save image and export sheet show exact C++ message and write nothing.
    let msg = "먼저 지도 화면을 입체로 만드세요.";
    let after_img = click_workspace_btn(&mut app, &ctx, 2.0, "이미지 저장");
    assert_eq!(app.home_map.draw_guide_message.as_deref(), Some(msg));
    assert!(after_img.texts.iter().any(|t| t.contains(msg)));
    let after_sheet = click_workspace_btn(&mut app, &ctx, 3.0, "입체지형 도면출력");
    assert_eq!(app.home_map.draw_guide_message.as_deref(), Some(msg));
    assert!(after_sheet.texts.iter().any(|t| t.contains(msg)));
    assert_eq!(app.active_tab, MainTab::Terrain3d);
    assert!(!app.drawing.terrain3d_layout_active);
}

#[test]
fn export_math_rotated_bbox_north_azimuth_and_scale_bar() {
    let gt_rot = [1000.0, 10.0, 4.0, 2000.0, -3.0, -10.0];
    let rect = dem_world_rect(10, 8, &gt_rot).expect("rotated bbox");
    assert!(rect[0] <= 1000.0 + 1e-9 && rect[2] >= 1132.0 - 1e-9 && rect[1] <= 1890.0 + 1e-9 && rect[3] >= 2000.0 - 1e-9);
    assert!(north_azimuth_deg(&[0.0, 10.0, 0.0, 0.0, 0.0, -10.0]).abs() < 1e-6);
    assert!((north_azimuth_deg(&[0.0, 0.0, -10.0, 0.0, 10.0, 0.0]) - 90.0).abs() < 1.0);
    let far = visible_width_at_target(200.0, 1280, 800);
    let near = visible_width_at_target(80.0, 1280, 800);
    assert!(far > near * 1.5 && scale_bar_segment_m(far) > scale_bar_segment_m(near));
}

#[test]
fn dem_loading_fails_closed_on_unknown_crs_and_reprojects_cross_crs_via_proj() {
    let dir = tempfile::tempdir().unwrap();
    let unknown_tif = dir.path().join("nocrs.tif");
    write_ramp_dem(&unknown_tif, None, [200_000.0, 10.0, 0.0, 450_160.0, 0.0, -10.0]);
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.home_map.terrain3d.allow_tile_cache = false;
    app.show_dem_layers(&unknown_tif);
    app.home_map.viewport.center_xy = [200_080.0, 450_080.0];
    app.home_map.viewport.meters_per_pixel = 0.25;
    let req = capture_scene_build_request(&app).expect("request");
    let err = build_scene_sync(&req, &AtomicBool::new(false)).unwrap_err();
    assert!(err.contains("좌표계"), "unknown CRS must fail closed: {err}");

    // Cross-CRS: EPSG:5186 DEM loaded into EPSG:5187 work CRS via PROJ.
    let tif_5186 = dir.path().join("ramp_5186.tif");
    write_ramp_dem(&tif_5186, Some(5186), [200_000.0, 10.0, 0.0, 450_160.0, 0.0, -10.0]);
    app.show_dem_layers(&tif_5186);
    let tr = strata_engine::Transformer::new(5186, 5187).expect("proj 5186->5187");
    let center_5187 = tr.transform([200_080.0, 450_080.0]).expect("center");
    app.home_map.viewport.center_xy = center_5187;
    let req2 = capture_scene_build_request(&app).expect("cross-crs req");
    let scene = build_scene_sync(&req2, &AtomicBool::new(false)).expect("PROJ reprojected scene");
    assert_eq!(scene.crs_label, "EPSG:5187");
    assert!((scene.extent_w_m - 160.0).abs() < 12.0 && (scene.extent_h_m - 160.0).abs() < 12.0, "ground m: {}x{}", scene.extent_w_m, scene.extent_h_m);
    assert!(scene.z_max > scene.z_min + 20.0);

    // Disjoint viewport fails closed cleanly.
    app.home_map.viewport.center_xy = [900_000.0, 900_000.0];
    let req_far = capture_scene_build_request(&app).expect("far req");
    assert!(build_scene_sync(&req_far, &AtomicBool::new(false)).unwrap_err().contains("DEM이 없습니다"));
}

#[test]
fn autofill_orbit_zoom_z_exag_export_and_survey_reset_work_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let dem_tif = dir.path().join("site_dem.tif");
    write_ramp_dem(&dem_tif, Some(5187), [200_000.0, 10.0, 0.0, 450_160.0, 0.0, -10.0]);

    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    app.home_map.terrain3d.allow_tile_cache = false;
    app.show_dem_layers(&dem_tif);
    app.home_map.viewport.center_xy = [200_080.0, 450_080.0];
    app.home_map.viewport.meters_per_pixel = 0.25;
    app.home_map.real_survey.survey_rings.push(vec![
        [200_030.0, 450_030.0], [200_130.0, 450_030.0], [200_130.0, 450_130.0], [200_030.0, 450_130.0], [200_030.0, 450_030.0],
    ]);
    assert!(discover_dem_source(&app).is_some());

    app.open_studio_tab(MainTab::Terrain3d);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let built = wait_idle(&mut app, &ctx, 0.0);
    assert!(app.home_map.terrain3d.has_scene());
    assert!(app.home_map.terrain3d.texture.is_some());
    assert!(!built.texts.iter().any(|t| t.contains("탭을 열면 자동으로")), "hint must hide once scene exists");
    assert!(app.home_map.terrain3d.scene.as_ref().expect("scene").has_map_overlay);
    let key0 = app.home_map.terrain3d.rendered_key.expect("initial render key");

    // Drag orbit (+dx, +dy -> pitch increases, non-inverted) + wheel zoom + z_exag 8.5.
    let (yaw0, pitch0, zoom0) = (app.home_map.terrain3d.camera.yaw_deg, app.home_map.terrain3d.camera.pitch_deg, app.home_map.terrain3d.camera.zoom);
    let p0 = Pos2::new(720.0, 420.0);
    let _ = run_tab(&mut app, &ctx, 2.0, vec![Event::PointerMoved(p0), Event::PointerButton { pos: p0, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::default() }]);
    let _ = run_tab(&mut app, &ctx, 2.1, vec![Event::PointerMoved(Pos2::new(770.0, 460.0))]);
    let _ = run_tab(&mut app, &ctx, 2.2, vec![
        Event::PointerButton { pos: Pos2::new(770.0, 460.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::default() },
        Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: Vec2::new(0.0, 2.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::default() },
    ]);
    app.terrain3d_z_exaggeration = 8.5;
    let _ = wait_idle(&mut app, &ctx, 2.4);
    assert!(app.home_map.terrain3d.camera.yaw_deg > yaw0 && app.home_map.terrain3d.camera.pitch_deg > pitch0);
    assert!(app.home_map.terrain3d.camera.zoom > zoom0);
    assert!((app.home_map.terrain3d.camera.z_exaggeration - 8.5).abs() < 1e-5);
    assert_ne!(app.home_map.terrain3d.rendered_key, Some(key0));

    // Export PNG image, PDF sheet, and verify source-DEM overwrite refusal.
    let scene = app.home_map.terrain3d.scene.clone().expect("scene");
    let cam = app.home_map.terrain3d.camera;
    let out_png = dir.path().join("view_out.png");
    let out_pdf = dir.path().join("sheet_out.pdf");
    app.home_map.terrain3d.save_overrides[0] = Some(out_png.clone());
    app.handle_terrain3d_export_click(&ctx, false);
    let _ = wait_idle(&mut app, &ctx, 4.0);
    assert!(out_png.is_file() && std::fs::metadata(&out_png).unwrap().len() > 2000);
    let (comp_rgb, cw, ch) = compose_export_rgb888(&vec![120_u8; 320 * 200 * 4], 320, 200, 80.0, 25.0).unwrap();
    let dark = comp_rgb[((ch - 28) * cw * 3) as usize..].chunks_exact(3).filter(|p| p[0] < 80 && p[1] < 80 && p[2] < 80).count();
    assert!(dark > 20, "scale bar/north ink must appear in bottom strip");

    app.home_map.terrain3d.save_overrides[1] = Some(out_pdf.clone());
    app.handle_terrain3d_export_click(&ctx, true);
    let _ = wait_idle(&mut app, &ctx, 6.0);
    let pdf_bytes = std::fs::read(&out_pdf).expect("pdf bytes");
    assert!(pdf_bytes.starts_with(b"%PDF-1.4") && pdf_bytes.windows(10).any(|w| w == b"/DCTDecode"));
    let out_jpg = dir.path().join("view_out.jpg");
    assert!(export_rendered_to_path(&scene, &cam, &out_jpg, false, &AtomicBool::new(false)).is_ok());
    assert!(std::fs::read(&out_jpg).expect("jpg").starts_with(&[0xFF, 0xD8]));
    assert!(export_rendered_to_path(&scene, &cam, &dem_tif, false, &AtomicBool::new(false)).unwrap_err().contains("덮어쓸 수 없습니다"));

    // Resetting survey workspace clears Terrain 3D scene, z_exag, and strata3d status.
    app.modals.strata3d.status = "strata-3d 연결 중…".to_owned();
    let new_gpkg = dir.path().join("fresh.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&new_gpkg, WorkCrs::Epsg5187).unwrap();
    app.start_new_survey_project_with_path("fresh", &new_gpkg, WorkCrs::Epsg5187);
    assert!(!app.home_map.terrain3d.has_scene() && app.home_map.terrain3d.texture.is_none());
    assert!((app.terrain3d_z_exaggeration - 2.0).abs() < 1e-6);
    assert!(app.modals.strata3d.status.is_empty());
}
