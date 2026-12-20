//! Real raster and original pixel coordinates (`target/cpp-ref/tests/test_align_image_view.cpp`)
//! and paper-scan ink display (`GeorefService.cpp:526-610`, `BasemapOps.cpp:2319-2322`).

use super::*;

fn view(file: &std::path::Path) -> PixelView {
    let rgb: Vec<u8> = (0..5000).flat_map(|_| [20, 170, 40]).collect();
    image::save_buffer(file, &rgb, 100, 50, image::ColorType::Rgb8).expect("temporary image");
    let (layer, _) = super::super::picture_layer_of(file, "recorded-scan".to_owned(), 5187).expect("real GDAL metadata");
    PixelView::new(&layer)
}

#[test]
fn alignment_image_positions_remain_original_pixels_after_zoom_and_pan() {
    let temp = tempfile::tempdir().expect("temporary pixels");
    let mut view = view(&temp.path().join("scan.png"));
    let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), egui::vec2(400.0, 200.0));
    assert_eq!(view.screen(rect, [10.0, 5.0]), Pos2::new(50.0, 30.0));
    view.zoom = 2.0;
    view.centre = [70.0, 30.0];
    assert_eq!(view.screen(rect, [50.0, 25.0]), Pos2::new(50.0, 70.0));
    assert_eq!(view.pixel(rect, Pos2::new(50.0, 70.0)), [50.0, 25.0]);
}

#[test]
fn alignment_image_paints_the_real_pixels_read_by_the_shared_region_worker() {
    let temp = tempfile::tempdir().expect("temporary pixels");
    let mut view = view(&temp.path().join("scan.png"));
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), egui::vec2(400.0, 200.0));
    let mut textures = crate::gui_tab_drawing::sheet_raster::Textures::default();
    let mut shapes = Vec::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        let mut output = ctx.run_pass(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(420.0, 240.0))), ..Default::default() }, |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            p.rect_filled(ctx.content_rect(), 0.0, egui::Color32::WHITE);
            view.paint(ctx, &p, rect);
        });
        textures.apply(&mut output.textures_delta);
        shapes = output.shapes;
        if view.reader.shown().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let primitives = ctx.tessellate(shapes, 1.0);
    let picture = crate::gui_tab_drawing::sheet_raster::paint(&primitives, &textures, 1.0, [420, 240]);
    assert_eq!(picture.at([210, 110]), [20, 170, 40], "source pane is blank or fabricated instead of the actual file");
    assert_eq!(picture.unknown_pictures, 0);
}

/// C++ `GeorefService::looksLikePaperScan` (`GeorefService.cpp:526-561`, `test_georef.cpp:381-445`):
/// white paper scans (>=42% pixels with RGB >= 236) return true; mid-tone aerial photos return false.
#[test]
fn paper_scan_detection_separates_white_ink_scans_from_aerial_photos() {
    let mut scan = vec![255_u8; 16 * 12 * 4];
    for i in 0..20 {
        let off = i * 4;
        scan[off..off + 4].copy_from_slice(&[40, 40, 40, 255]);
    }
    assert!(looks_like_paper_scan(&scan), "white scan with dark ink must be detected as paper scan");

    let mut aerial = Vec::with_capacity(16 * 12 * 4);
    for y in 0..12_u8 {
        for x in 0..16_u8 {
            aerial.extend_from_slice(&[48 + x * 6, 92 + y * 5, 54 + ((x + y) % 7) * 4, 255]);
        }
    }
    assert!(!looks_like_paper_scan(&aerial), "aerial photo must NOT be treated as paper scan");

    let mut at_42 = vec![40_u8; 100 * 4];
    for px in at_42.chunks_exact_mut(4) {
        px[3] = 255;
    }
    for px in at_42.chunks_exact_mut(4).take(42) {
        px.copy_from_slice(&[236, 236, 236, 255]);
    }
    assert!(looks_like_paper_scan(&at_42), "42% white at threshold 236 must return true");
    at_42[0..4].copy_from_slice(&[235, 255, 255, 255]);
    assert!(!looks_like_paper_scan(&at_42), "41% white must return false");
}

/// P1-1: C++ `QgsBrightnessContrastFilter` order (`GeorefService.cpp:571-575`):
/// contrast (+55 -> f = 2.4025) BEFORE brightness (-28), then gamma (pow(x/255, 1/0.75)).
/// Derived values (tolerance +-1 for IEEE-754 rounding):
/// - v=240 -> contrasted 397.78 - 28 -> 255 -> alpha 0 (clean off-white paper, zero grey veil)
/// - v=160 -> contrasted 205.58 - 28 = 177.58 -> gamma 157 -> premul [0,0,0, 98+-1]
/// - v=128 -> contrasted 128.70 - 28 = 100.70 -> gamma 74 -> premul [0,0,0, 181+-1]
/// - v=100 -> contrasted 61.43 - 28 = 33.43 -> gamma 17 -> premul [0,0,0, 238+-1]
/// - v=40  -> contrasted -82.72 - 28 -> 0 -> premul [0,0,0, 255]
#[test]
fn ink_scan_display_knocks_out_paper_and_keeps_ink_dark_opaque() {
    let mut rgba = vec![
        255, 255, 255, 255, // pure white paper -> alpha 0
        248, 248, 248, 255, // paper within tol 8 -> alpha 0
        240, 240, 240, 255, // off-white paper -> contrast before brightness clamps to 255 -> alpha 0
        40, 40, 40, 255,    // dark ink -> solid black opaque (255)
        100, 100, 100, 255, // medium-dark ink -> alpha 238 +- 1
        128, 128, 128, 255, // midtone ink -> alpha 181 +- 1
        160, 160, 160, 255, // faint ink -> alpha 98 +- 1
        0, 0, 0, 0,         // transparent border -> stays transparent [0,0,0,0]
        220, 40, 40, 255,   // red survey ink -> stays vivid red & opaque
    ];
    apply_ink_scan_premultiplied(&mut rgba, 0);
    assert_eq!(&rgba[0..4], &[0, 0, 0, 0], "pure white paper must become transparent");
    assert_eq!(&rgba[4..8], &[0, 0, 0, 0], "paper within tol 8 must become transparent");
    assert_eq!(&rgba[8..12], &[0, 0, 0, 0], "off-white scan paper (240) must have zero grey veil");
    assert_eq!(&rgba[12..16], &[0, 0, 0, 255], "dark ink must stay solid black");
    assert!(rgba[16..19] == [0, 0, 0] && (237..=239).contains(&rgba[19]), "v=100 expected a=238+-1: {:?}", &rgba[16..20]);
    assert!(rgba[20..23] == [0, 0, 0] && (180..=182).contains(&rgba[23]), "v=128 expected a=181+-1: {:?}", &rgba[20..24]);
    assert!(rgba[24..27] == [0, 0, 0] && (97..=99).contains(&rgba[27]), "v=160 expected a=98+-1: {:?}", &rgba[24..28]);
    assert_eq!(&rgba[28..32], &[0, 0, 0, 0], "transparent border must not turn black");
    assert_eq!(&rgba[32..36], &[255, 0, 0, 255], "red survey ink [220,40,40] must map to vivid opaque red");

    // Negative extra_brightness darkens faint ink further (`BasemapOps.cpp:2319-2322`).
    let mut darker = vec![160, 160, 160, 255];
    apply_ink_scan_premultiplied(&mut darker, -40);
    assert!(darker[3] > rgba[27], "negative extra_brightness must increase ink opacity: {} vs {}", darker[3], rgba[27]);
}

/// Transparent pixels are excluded from the paper-scan ratio (matching `r->isNoData` in C++),
/// and empty/all-transparent buffers fall back to the file extension rule (`GeorefService.cpp:556-560`).
#[test]
fn paper_scan_ignores_transparent_pixels_and_uses_extension_fallback() {
    let mut mostly_transparent_aerial = vec![0_u8; 100 * 4];
    for px in mostly_transparent_aerial.chunks_exact_mut(4).take(10) {
        px.copy_from_slice(&[60, 110, 70, 255]);
    }
    assert!(!looks_like_paper_scan(&mostly_transparent_aerial));

    let all_transparent = vec![0_u8; 16 * 4];
    assert!(!looks_like_paper_scan(&all_transparent));
    assert!(classify_paper_scan(&all_transparent, Path::new("scan.png")));
    assert!(classify_paper_scan(&all_transparent, Path::new("plan.JPG")));
    assert!(!classify_paper_scan(&all_transparent, Path::new("aerial.tif")));
}

/// P1-6: `PixelView::clear_error()` resets both UI error state and the reader's failure latch.
#[test]
fn pixel_view_clear_error_unlatches_failed_reader() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("missing.png");
    let info = strata_engine::PictureInfo { width: 32, height: 32, bands: 3, transform: None, epsg: None };
    let layer = super::super::PictureLayer::new("picture:missing".to_owned(), missing, &info, [0.0, 1.0, 0.0, 0.0, 0.0, 1.0], None, true, false);
    let mut pv = PixelView::new(&layer);
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 200.0));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while pv.error.is_none() && std::time::Instant::now() < end {
        ctx.run_pass(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
            pv.paint(ctx, &ctx.layer_painter(egui::LayerId::background()), rect);
        }).textures_delta.clear();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(pv.error.is_some(), "missing file must record PixelView error");
    assert!(pv.reader.is_failed_for_current(SLOT_MAP));
    pv.clear_error();
    assert!(pv.error.is_none());
    assert!(!pv.reader.is_failed_for_current(SLOT_MAP), "clear_error must clear underlying failure latch");
}
