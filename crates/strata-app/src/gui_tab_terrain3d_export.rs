//! Terrain 3D PNG/JPEG image export and sheet PNG/PDF composition
//! (`target/cpp-ref/src/app/KaTerrain3dStudio.cpp:425-482`, `:541-548`,
//! `target/cpp-ref/src/core/Terrain3dService.cpp:19-34`, `:431-536`, `:551-662`).

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageFormat, RgbImage};
use strata_layout::picture_pdf::picture_page_pdf;
use strata_terrain3d::terrain3d_camera::{
    effective_camera_distance_m, visible_width_at_target, OrbitCamera3D,
};
use strata_terrain3d::terrain3d_render::render_real_terrain3d;
use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

use super::gui_tab_terrain3d_render::LoadedDemScene;
use crate::dialogs_modal::map_geotiff_export::canonical_cmp_key;
use crate::dialogs_modal::map_offscreen_labels::{composite_labels_rgb888, OffscreenLabel};

const SOURCE_OVERWRITE_MSG: &str =
    "열려 있는 원본 DEM 파일은 덮어쓸 수 없습니다. 다른 이름으로 저장하세요.";
const EXPORT_CANCELED_MSG: &str = "입체지형 내보내기를 취소했습니다.";
const INK_RGBA: [u8; 4] = [17, 24, 39, 255];

/// World-coordinate bbox `[x_min, y_min, x_max, y_max]` covering all 4 raster corners,
/// including rotated/sheared geotransforms (`Terrain3dService.cpp:551-571`).
#[must_use]
pub(crate) fn dem_world_rect(width: usize, height: usize, gt: &[f64; 6]) -> Option<[f64; 4]> {
    if width == 0 || height == 0 || gt.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let (w, h) = (width as f64, height as f64);
    let mut out = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (ix, iy) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
        let (x, y) = (gt[0] + gt[1] * ix + gt[2] * iy, gt[3] + gt[4] * ix + gt[5] * iy);
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
    }
    Some(out)
}

/// Grid-north azimuth in degrees from a GDAL geotransform (`Terrain3dService.cpp:436-441`).
#[must_use]
pub(crate) fn north_azimuth_deg(gt: &[f64; 6]) -> f64 {
    let (nx, ny) = (-gt[2], -gt[5]);
    if nx.hypot(ny) > 1e-12 && nx.is_finite() && ny.is_finite() { nx.atan2(ny).to_degrees() } else { 0.0 }
}

/// Rounded scale-bar segment length in metres (`Terrain3dService.cpp:19-34`, `:431-434`).
#[must_use]
pub(crate) fn scale_bar_segment_m(visible_width_m: f64) -> f64 {
    let span = if visible_width_m > 1.0 && visible_width_m.is_finite() { visible_width_m } else { 100.0 };
    let raw = span * 0.28;
    let expv = 10.0_f64.powf(raw.log10().floor());
    let n = raw / expv;
    let f = if n <= 1.5 { 1.0 } else if n <= 3.5 { 2.0 } else if n <= 7.5 { 5.0 } else { 10.0 };
    f * expv
}

fn ink_paint(rgba: [u8; 4]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
    p
}

fn stroke_line(pixmap: &mut Pixmap, a: [f32; 2], b: [f32; 2], width: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(a[0], a[1]);
    pb.line_to(b[0], b[1]);
    if let Some(path) = pb.finish() {
        let st = Stroke { width, line_cap: LineCap::Butt, ..Stroke::default() };
        pixmap.stroke_path(&path, &ink_paint(INK_RGBA), &st, Transform::identity(), None);
    }
}

fn fill_swatch(pixmap: &mut Pixmap, x: f32, y: f32, s: f32, fill: [u8; 4]) {
    if let Some(r) = Rect::from_xywh(x, y, s, s) {
        pixmap.fill_rect(r, &ink_paint(fill), Transform::identity(), None);
    }
    for [a, b] in [[[x, y], [x + s, y]], [[x + s, y], [x + s, y + s]], [[x + s, y + s], [x, y + s]], [[x, y + s], [x, y]]] {
        stroke_line(pixmap, a, b, 1.0);
    }
}

fn blit_rgba_opaque(dst: &mut Pixmap, ox: usize, oy: usize, src: &[u8], sw: usize, sh: usize) {
    let (dw, dh) = (dst.width() as usize, dst.height() as usize);
    let data = dst.data_mut();
    for y in 0..sh.min(dh.saturating_sub(oy)) {
        for x in 0..sw.min(dw.saturating_sub(ox)) {
            let (si, di) = ((y * sw + x) * 4, ((oy + y) * dw + (ox + x)) * 4);
            data[di..di + 3].copy_from_slice(&src[si..si + 3]);
            data[di + 3] = 255;
        }
    }
}

fn add_label(labels: &mut Vec<OffscreenLabel>, h: u32, px: f64, py: f64, size_pt: f32, text: String) {
    labels.push(OffscreenLabel {
        text,
        xy: [px, f64::from(h) - py],
        angle: 0.0,
        ink: [17, 24, 39],
        size_pt,
        area: f64::from(size_pt) * 10.0,
    });
}

struct ScaleNorth { view_w: u32, bar_y: f32, bar_x: f32, north_x: f32, north_y: f32, vis_w_m: f64, north_deg: f64 }

fn draw_scale_and_north(pixmap: &mut Pixmap, labels: &mut Vec<OffscreenLabel>, s: &ScaleNorth) {
    let seg = scale_bar_segment_m(s.vis_w_m);
    let span = if s.vis_w_m > 1.0 && s.vis_w_m.is_finite() { s.vis_w_m } else { 100.0 };
    // True projected ground scale bar width (fixes C++ algebraic cancellation bug).
    let bar_w = (seg * (f64::from(s.view_w) / span)).clamp(40.0, f64::from(s.view_w) * 0.42) as f32;
    let (x0, yl, h) = (s.bar_x, s.bar_y + 12.0, pixmap.height());
    stroke_line(pixmap, [x0, yl], [x0 + bar_w, yl], 2.0);
    stroke_line(pixmap, [x0, yl - 5.0], [x0, yl + 4.0], 2.0);
    stroke_line(pixmap, [x0 + bar_w, yl - 5.0], [x0 + bar_w, yl + 4.0], 2.0);
    add_label(labels, h, f64::from(x0 + 4.0), f64::from(s.bar_y + 3.0), 8.0, "0".to_owned());
    add_label(labels, h, f64::from(x0 + bar_w), f64::from(s.bar_y + 3.0), 8.0, format!("{seg:.0} m"));

    // CameraBasis right = cross(fwd, +Z) -> yaw=+90° places North to screen RIGHT (+sin, -cos).
    let az = s.north_deg.to_radians();
    let (dx, dy) = (az.sin() as f32, -az.cos() as f32);
    let (px, py, nx, ny) = (-dy, dx, s.north_x, s.north_y);
    stroke_line(pixmap, [nx - dx * 8.0, ny - dy * 8.0], [nx + dx * 10.0, ny + dy * 10.0], 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to(nx + dx * 12.0, ny + dy * 12.0);
    pb.line_to(nx + dx * 4.0 + px * 4.0, ny + dy * 4.0 + py * 4.0);
    pb.line_to(nx + dx * 4.0 - px * 4.0, ny + dy * 4.0 - py * 4.0);
    pb.close();
    if let Some(head) = pb.finish() {
        pixmap.fill_path(&head, &ink_paint(INK_RGBA), FillRule::Winding, Transform::identity(), None);
    }
    add_label(labels, h, f64::from(nx), f64::from(ny + 15.0), 8.0, "N".to_owned());
}

fn finalize_pixmap_rgb888(pixmap: &Pixmap, labels: &[OffscreenLabel]) -> Vec<u8> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in pixmap.data().chunks_exact(4) {
        rgb.extend_from_slice(&px[..3]);
    }
    composite_labels_rgb888(&mut rgb, w, h, [0.0, 0.0, w as f64, h as f64], 96.0, labels);
    rgb
}

/// Composes a rendered 3D view with a 36 px scale-bar and north-arrow strip (`Terrain3dService.cpp:491-536`).
pub(crate) fn compose_export_rgb888(
    view_rgba: &[u8],
    vw: u32,
    vh: u32,
    vis_w_m: f64,
    north_deg: f64,
) -> Result<(Vec<u8>, u32, u32), String> {
    let (out_w, out_h) = (vw.max(160), vh.saturating_add(36));
    let mut pixmap = Pixmap::new(out_w, out_h).ok_or_else(|| "이미지를 만들 메모리가 부족합니다.".to_owned())?;
    pixmap.fill(Color::WHITE);
    blit_rgba_opaque(&mut pixmap, 0, 0, view_rgba, vw as usize, vh as usize);
    stroke_line(&mut pixmap, [0.0, vh as f32], [out_w as f32, vh as f32], 1.4);
    let mut labels = Vec::new();
    let sn = ScaleNorth { view_w: vw, bar_y: vh as f32 + 10.0, bar_x: 14.0, north_x: out_w as f32 - 34.0, north_y: vh as f32 + 16.0, vis_w_m, north_deg };
    draw_scale_and_north(&mut pixmap, &mut labels, &sn);
    Ok((finalize_pixmap_rgb888(&pixmap, &labels), out_w, out_h))
}

/// Composes a Terrain 3D sheet with title, CRS, legend, elevation range, scale bar, and north arrow
/// (`Terrain3dService.cpp:573-662`).
pub(crate) fn compose_sheet_rgb888(
    scene: &LoadedDemScene,
    view_rgba: &[u8],
    vw: u32,
    vh: u32,
    vis_w_m: f64,
    north_deg: f64,
) -> Result<(Vec<u8>, u32, u32), String> {
    let (title_h, legend_w, bar_h) = (28_u32, 168_u32, 52_u32);
    let (out_w, out_h) = ((vw + legend_w + 24).max(480), vh + bar_h + title_h + 16);
    let mut pixmap = Pixmap::new(out_w, out_h).ok_or_else(|| "도면을 만들 메모리가 부족합니다.".to_owned())?;
    pixmap.fill(Color::WHITE);
    blit_rgba_opaque(&mut pixmap, 12, (title_h + 4) as usize, view_rgba, vw as usize, vh as usize);

    let mut labels = Vec::new();
    add_label(&mut labels, out_h, 66.0, 14.0, 10.5, "입체지형 도면".to_owned());
    let crs_text = if scene.crs_label.is_empty() { "좌표계 —".to_owned() } else { format!("좌표계 {}", scene.crs_label) };
    add_label(&mut labels, out_h, f64::from(out_w) - 96.0, 14.0, 8.5, crs_text);

    let (lx, ly) = ((vw + 20) as f32, (title_h + 18) as f32);
    add_label(&mut labels, out_h, f64::from(lx + 24.0), f64::from(ly), 9.0, "범례".to_owned());
    fill_swatch(&mut pixmap, lx, ly + 18.0, 14.0, [70, 110, 80, 255]);
    let drape_label = if scene.has_map_overlay { "지도 레이어" } else { "지형 음영" };
    add_label(&mut labels, out_h, f64::from(lx + 68.0), f64::from(ly + 25.0), 8.0, drape_label.to_owned());
    fill_swatch(&mut pixmap, lx, ly + 42.0, 14.0, [160, 150, 130, 255]);
    add_label(&mut labels, out_h, f64::from(lx + 64.0), f64::from(ly + 49.0), 8.0, "DEM 높이".to_owned());
    add_label(&mut labels, out_h, f64::from(lx + 66.0), f64::from(ly + 68.0), 8.0, format!("{:.1}–{:.1} m", scene.z_min, scene.z_max));
    let dem_short: String = if scene.dem_name.is_empty() { "DEM".to_owned() } else { scene.dem_name.chars().take(18).collect() };
    add_label(&mut labels, out_h, f64::from(lx + 66.0), f64::from(ly + 92.0), 8.0, dem_short);

    let y0 = (title_h + 4 + vh) as f32;
    stroke_line(&mut pixmap, [0.0, y0], [out_w as f32, y0], 1.4);
    let sn = ScaleNorth { view_w: vw, bar_y: y0 + 16.0, bar_x: 14.0, north_x: out_w as f32 - 42.0, north_y: y0 + 22.0, vis_w_m, north_deg };
    draw_scale_and_north(&mut pixmap, &mut labels, &sn);
    Ok((finalize_pixmap_rgb888(&pixmap, &labels), out_w, out_h))
}

fn write_atomic_bytes(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|_| "저장 폴더를 만들지 못했습니다.".to_owned())?;
    }
    let tmp = dest.with_extension(format!("part.{}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|_| "파일을 쓰지 못했습니다.".to_owned())?;
    if std::fs::rename(&tmp, dest).is_err() {
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(dest, bytes).map_err(|_| "파일을 쓰지 못했습니다.".to_owned())?;
    }
    Ok(())
}

fn save_rgb_output(dest: &Path, rgb: &[u8], w: u32, h: u32, pdf_title: &str) -> Result<(), String> {
    let ext = dest.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if ext == "pdf" || ext == "jpg" || ext == "jpeg" {
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 92)
            .encode(rgb, w, h, ExtendedColorType::Rgb8)
            .map_err(|_| "이미지를 인코딩하지 못했습니다.".to_owned())?;
        if ext == "pdf" {
            let paper_mm = [297.0, 297.0 * (f64::from(h) / f64::from(w.max(1)))];
            return write_atomic_bytes(dest, &picture_page_pdf(paper_mm, pdf_title, &jpeg, [w, h]));
        }
        return write_atomic_bytes(dest, &jpeg);
    }
    let img = RgbImage::from_raw(w, h, rgb.to_vec()).ok_or_else(|| "이미지를 쓰지 못했습니다.".to_owned())?;
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png).map_err(|_| "이미지를 쓰지 못했습니다.".to_owned())?;
    write_atomic_bytes(dest, &png.into_inner())
}

/// Renders and writes either a `1280×800` image or `1400×860` sheet (`KaTerrain3dStudio.cpp:425-462`).
pub(crate) fn export_rendered_to_path(
    scene: &LoadedDemScene,
    cam: &OrbitCamera3D,
    dest: &Path,
    is_sheet: bool,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    if cancel.load(Ordering::Acquire) {
        return Err(EXPORT_CANCELED_MSG.to_owned());
    }
    let target = canonical_cmp_key(dest);
    if scene.dem_sources.iter().any(|s| canonical_cmp_key(s) == target) {
        return Err(SOURCE_OVERWRITE_MSG.to_owned());
    }
    let (vw, vh) = if is_sheet { (1400_u32, 860_u32) } else { (1280_u32, 800_u32) };
    let input = scene.surface_input();
    let view = render_real_terrain3d(&input, cam, vw, vh);
    if cancel.load(Ordering::Acquire) {
        return Err(EXPORT_CANCELED_MSG.to_owned());
    }
    let dist = effective_camera_distance_m(&input, cam).unwrap_or(180.0);
    let vis = visible_width_at_target(dist, vw, vh);
    let north = f64::from(cam.yaw_deg) + north_azimuth_deg(&scene.geotransform);
    let (rgb, out_w, out_h) = if is_sheet {
        compose_sheet_rgb888(scene, &view, vw, vh, vis, north)?
    } else {
        compose_export_rgb888(&view, vw, vh, vis, north)?
    };
    save_rgb_output(dest, &rgb, out_w, out_h, if is_sheet { "입체지형 도면" } else { "입체지형" })?;
    Ok(dest.to_path_buf())
}
