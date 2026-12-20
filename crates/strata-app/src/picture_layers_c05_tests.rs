//! PERF-10 & C-05 tests: GPU alpha without cache drop, debounced brightness worker, and failure latch.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, RawInput, Rect, Shape};
use gdal::raster::Buffer;
use gdal::spatial_ref::SpatialRef;
use gdal::DriverManager;
use strata_engine::PictureInfo;
use strata_types::crs::WorkCrs;

use super::read::{PictureCache, ReadPayload, Reading, SLOT_MAP};
use super::{PictureLayer, Wanted};
use crate::app_state::StrataAppState;

impl PictureLayer {
    pub(crate) fn fixture(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            file: PathBuf::from("picture.png"),
            size: [4, 4],
            transform: [0.0, 1.0, 0.0, 0.0, 0.0, -1.0],
            source_epsg: Some(5187),
            align_pending: false,
            knock_out_white: false,
            brightness: 0,
            cache_epoch: 0,
            cache: PictureCache::default(),
        }
    }

    pub(crate) fn has_pending_brightness(&self) -> bool {
        self.cache.pending_brightness_at.is_some()
    }

    pub(crate) fn failed_message(&self) -> Option<&str> {
        self.cache.slots[SLOT_MAP].failed.as_ref().map(|f| f.message.as_str())
    }

    pub(crate) fn spawn_count(&self) -> u32 {
        self.cache.slots[SLOT_MAP].spawn_count
    }

    pub(crate) fn shown_brightness(&self) -> i32 {
        self.cache.slots[SLOT_MAP].shown.as_ref().map_or(0, |(_, _, b)| *b)
    }

    pub(crate) fn inject_stale_reading_for_test(&mut self, want: Wanted, brightness: i32, stale_gen: u64) {
        let (tx, rx) = std::sync::mpsc::channel();
        let payload = ReadPayload { image: egui::ColorImage::filled(want.size, Color32::GRAY), overview: None, paper_scan: false };
        let _ = tx.send(Ok(Some(payload)));
        self.cache.slots[SLOT_MAP].reading = Some(Reading {
            want,
            read_gen: stale_gen,
            brightness,
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            receive: rx,
        });
    }
}

fn make_tif(dir: &Path, name: &str) -> PathBuf {
    let mut mem = DriverManager::get_driver_by_name("MEM").unwrap().create_with_band_type::<u8, _>("", 64, 64, 3).unwrap();
    for band in 1..=3 {
        mem.rasterband(band).unwrap().write((0, 0), (64, 64), &mut Buffer::new((64, 64), vec![100_u8; 64 * 64])).unwrap();
    }
    mem.set_geo_transform(&[219_000.0, 0.5, 0.0, 360_032.0, 0.0, -0.5]).unwrap();
    mem.set_spatial_ref(&SpatialRef::from_epsg(5187).unwrap()).unwrap();
    let path = dir.join(name);
    mem.create_copy(&DriverManager::get_driver_by_name("GTiff").unwrap(), &path, &Default::default()).unwrap();
    path
}

fn paint_once(app: &mut StrataAppState, ctx: &egui::Context) -> egui::FullOutput {
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0));
    { let mut out = ctx.run_pass(RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
        ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
            let r = ui.max_rect();
            app.home_map.viewport.screen_size_px = [f64::from(r.width()), f64::from(r.height())];
            app.paint_picture_layers(ctx, &ui.painter_at(r), r);
        }));
    }); out.textures_delta.clear(); out }
}

fn wait_until_shown(app: &mut StrataAppState, ctx: &egui::Context) {
    let end = Instant::now() + Duration::from_secs(15);
    while app.pictures.layers[0].shown().is_none() && Instant::now() < end {
        let _ = paint_once(app, ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.pictures.layers[0].shown().is_some(), "picture did not load");
}

#[test]
fn opacity_change_applies_gpu_alpha_without_dropping_texture() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    let tif = make_tif(dir.path(), "plan.tif");
    app.activate_drawer_file(&tif);
    let ctx = egui::Context::default();
    wait_until_shown(&mut app, &ctx);

    let epoch_before = app.pictures.layers[0].cache_epoch;
    app.apply_rail_opacity("plan", 0.5);
    let out = paint_once(&mut app, &ctx);
    assert_eq!(app.pictures.layers[0].cache_epoch, epoch_before);
    assert!(app.pictures.layers[0].shown().is_some());
    let alpha = out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Mesh(m) if !m.vertices.is_empty() => Some(m.vertices[0].color),
        _ => None,
    });
    assert_eq!(alpha, Some(Color32::from_rgba_premultiplied(128, 128, 128, 128)));
}

#[test]
fn c05_broken_raster_records_failure_and_stops_respawning_threads() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    let missing = dir.path().join("missing.tif");
    let info = PictureInfo { width: 100, height: 100, bands: 3, transform: Some([219_000.0, 0.5, 0.0, 360_050.0, 0.0, -0.5]), epsg: Some(5187) };
    let layer = PictureLayer::new("picture:broken".to_owned(), missing, &info, [219_000.0, 0.5, 0.0, 360_050.0, 0.0, -0.5], None, false, false);
    app.put_picture_row(layer, "broken");
    app.home_map.set_view_extent([219_000.0, 360_000.0, 219_050.0, 360_050.0]);

    let ctx = egui::Context::default();
    let end = Instant::now() + Duration::from_secs(10);
    while app.pictures.layers[0].failed_message().is_none() && Instant::now() < end {
        let _ = paint_once(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.pictures.layers[0].failed_message().is_some(), "C-05: failure state must be recorded");
    assert_eq!(app.pictures.layers[0].spawn_count(), 1, "C-05: exactly one read attempt before failure latch");
    for _ in 0..8 {
        let _ = paint_once(&mut app, &ctx);
    }
    assert_eq!(app.pictures.layers[0].spawn_count(), 1, "C-05: zero respawns after failure latch");

    // Explicit retry unblocks and attempts again.
    app.pictures.layers[0].retry_read();
    let _ = paint_once(&mut app, &ctx);
    assert_eq!(app.pictures.layers[0].spawn_count(), 2, "explicit retry must unblock failure latch");
}

#[test]
fn brightness_debounce_keeps_existing_texture_and_discards_stale_worker_result() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    app.work_crs = WorkCrs::Epsg5187;
    let tif = make_tif(dir.path(), "bright.tif");
    app.activate_drawer_file(&tif);
    let ctx = egui::Context::default();
    wait_until_shown(&mut app, &ctx);

    let want = app.pictures.layers[0].shown().expect("shown");
    let t0 = Instant::now();
    app.pictures.layers[0].set_brightness_debounced(80, t0);
    assert!(app.pictures.layers[0].shown().is_some(), "existing texture stays visible during debounce");
    assert!(!app.pictures.layers[0].poll_brightness_at(t0 + Duration::from_millis(40), &ctx), "must wait for 100ms debounce");

    // Stale result from an older generation must be discarded without changing shown_brightness.
    app.pictures.layers[0].inject_stale_reading_for_test(want, 20, 0);
    assert!(app.pictures.layers[0].take_arrived(SLOT_MAP, &ctx).is_none());
    assert_eq!(app.pictures.layers[0].shown_brightness(), 0, "stale worker result must be ignored");

    // Once debounce completes, worker runs and updates shown_brightness to 80.
    assert!(app.pictures.layers[0].poll_brightness_at(t0 + Duration::from_millis(120), &ctx));
    let epoch_before = app.pictures.layers[0].cache_epoch;
    let end = Instant::now() + Duration::from_secs(10);
    while app.pictures.layers[0].shown_brightness() != 80 && Instant::now() < end {
        let _ = paint_once(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.pictures.layers[0].shown_brightness(), 80);
    assert!(app.pictures.layers[0].cache_epoch > epoch_before);
}
