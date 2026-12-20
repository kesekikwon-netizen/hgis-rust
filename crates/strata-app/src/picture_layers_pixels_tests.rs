//! Real raster and original pixel coordinates, target/cpp-ref/tests/test_align_image_view.cpp.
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
        let output = ctx.run(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(420.0, 240.0))), ..Default::default() }, |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            p.rect_filled(ctx.screen_rect(), 0.0, egui::Color32::WHITE);
            view.paint(ctx, &p, rect);
        });
        textures.apply(&output.textures_delta);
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
    // 16x12 white scan with dark ink pixels (matches test_georef.cpp:387-389).
    let mut scan = vec![255_u8; 16 * 12 * 4];
    for i in 0..20 {
        let off = i * 4;
        scan[off..off + 4].copy_from_slice(&[40, 40, 40, 255]);
    }
    assert!(looks_like_paper_scan(&scan), "white scan with dark ink must be detected as paper scan");

    // 16x12 aerial/satellite photo (exact RGB gradient from test_georef.cpp:422-424).
    let mut aerial = Vec::with_capacity(16 * 12 * 4);
    for y in 0..12_u8 {
        for x in 0..16_u8 {
            aerial.extend_from_slice(&[48 + x * 6, 92 + y * 5, 54 + ((x + y) % 7) * 4, 255]);
        }
    }
    assert!(!looks_like_paper_scan(&aerial), "aerial photo must NOT be treated as paper scan");

    // Exact 42% boundary (42 white, 58 dark -> true; 41 white, 59 dark -> false).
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

/// C++ `GeorefService::styleAlignedInkScan` (`GeorefService.cpp:563-583`):
/// white paper becomes transparent (alpha=0), dark/faint ink becomes high-contrast Multiply-equivalent
/// premultiplied alpha, and already-transparent pixels stay transparent (not solid black).
#[test]
fn ink_scan_display_knocks_out_paper_and_keeps_ink_dark_opaque() {
    let mut rgba = vec![
        255, 255, 255, 255, // pure white paper -> alpha 0
        248, 248, 248, 255, // near-white paper within tol 8 -> alpha 0
        40, 40, 40, 255,    // dark ink -> solid black opaque
        160, 160, 160, 255, // faint scanned ink -> darkened with higher opacity (> 120)
        0, 0, 0, 0,         // transparent border -> must stay transparent [0,0,0,0]
        220, 40, 40, 255,   // red survey ink on paper -> stays vivid red & opaque
    ];
    apply_ink_scan_premultiplied(&mut rgba, 0);
    assert_eq!(&rgba[0..4], &[0, 0, 0, 0], "pure white paper must become transparent");
    assert_eq!(&rgba[4..8], &[0, 0, 0, 0], "paper within tol 8 must become transparent");
    assert_eq!(&rgba[8..12], &[0, 0, 0, 255], "dark ink must stay solid black");
    assert!(
        rgba[12] == 0 && rgba[13] == 0 && rgba[14] == 0 && rgba[15] >= 120,
        "faint ink (160) must darken under contrast=55/brightness=-28/gamma=0.75: got {:?}",
        &rgba[12..16]
    );
    assert_eq!(&rgba[16..20], &[0, 0, 0, 0], "transparent border must not turn black");
    assert!(
        rgba[20] >= 200 && rgba[21] == 0 && rgba[22] == 0 && rgba[23] >= 200,
        "colored red ink must stay vivid red: got {:?}",
        &rgba[20..24]
    );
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
