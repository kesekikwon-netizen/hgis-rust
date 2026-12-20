//! Shared synchronous offscreen `tiny-skia` map renderer (independent of screen async caches)
//! (`target/cpp-ref/src/core/MapGeoTiffExport.cpp:94-156`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use strata_engine::{read_picture, Transformer, MAX_GEOTIFF_PIXELS, MAX_GEOTIFF_SIDE};
use tiny_skia::{Color, Pixmap};

use super::map_offscreen_labels::{composite_labels_rgb888, OffscreenLabel};
use super::map_offscreen_survey::{render_survey_and_extra, ExtraShapesSnapshot, SurveyRenderItem};
use crate::app_state::picture_layers::pixel_at;
use crate::app_state::picture_layers::pixels::{
    apply_brightness, apply_ink_scan_premultiplied, file_looks_like_paper_scan,
};
use crate::basemap_tiles::TileKind;
use crate::ref_vector::data::LoadSpec;
use crate::ref_vector::raster::RasterView;

/// Picture layer parameters captured for synchronous offscreen reading.
#[derive(Debug, Clone)]
pub(crate) struct PictureRenderItem {
    pub file: PathBuf,
    pub size: [usize; 2],
    pub transform: [f64; 6],
    pub source_epsg: Option<u32>,
    pub knock_out_white: bool,
    pub brightness: i32,
    pub opacity: f32,
}

/// Reference vector / DEM elevation layer captured for synchronous offscreen rendering.
#[derive(Debug, Clone)]
pub(crate) struct RefVectorRenderItem {
    pub spec: LoadSpec,
    pub opacity: f32,
}

/// Background XYZ tile layer captured for synchronous disk-cache rendering.
#[derive(Debug, Clone)]
pub(crate) struct TileRenderItem {
    pub kind: TileKind,
    pub opacity: f32,
}

/// Immutable snapshot of all visible map layers and geometry for synchronous rendering.
#[derive(Debug, Clone)]
pub(crate) struct MapRenderSnapshot {
    pub width: usize,
    pub height: usize,
    pub dpi: f32,
    pub work_epsg: u32,
    pub extent: [f64; 4],
    pub geo_transform: [f64; 6],
    pub tiles: Vec<TileRenderItem>,
    pub pictures: Vec<PictureRenderItem>,
    pub ref_vectors: Vec<RefVectorRenderItem>,
    pub survey: Vec<SurveyRenderItem>,
    pub extra: ExtraShapesSnapshot,
    pub source_rasters: Vec<PathBuf>,
}

/// Composites premultiplied RGBA `src` scaled by `opacity` over `dst` (premultiplied RGBA).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn blend_premul_over(dst: &mut [u8], src: &[u8], opacity: f32) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.0 {
        return;
    }
    for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
        let sa = f32::from(s[3]) * op;
        if sa <= 0.0 {
            continue;
        }
        let inv = 1.0 - sa / 255.0;
        for ch in 0..3 {
            let v = f32::from(s[ch]) * op + f32::from(d[ch]) * inv;
            d[ch] = (v + 0.5).clamp(0.0, 255.0) as u8;
        }
        d[3] = (sa + f32::from(d[3]) * inv + 0.5).clamp(0.0, 255.0) as u8;
    }
}

/// Composites straight RGBA `src` scaled by `opacity` over premultiplied `dst`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn blend_straight_pixel(dst: &mut [u8], src: [u8; 4], opacity: f32) {
    let a = (f32::from(src[3]) / 255.0) * opacity.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    for ch in 0..3 {
        let v = f32::from(src[ch]) * a + f32::from(dst[ch]) * inv;
        dst[ch] = (v + 0.5).clamp(0.0, 255.0) as u8;
    }
    dst[3] = (a * 255.0 + f32::from(dst[3]) * inv + 0.5).clamp(0.0, 255.0) as u8;
}

fn render_picture_sync(
    pixmap: &mut Pixmap,
    snap: &MapRenderSnapshot,
    pic: &PictureRenderItem,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let carry = match pic.source_epsg {
        Some(epsg) if epsg != snap.work_epsg => Transformer::new(snap.work_epsg, epsg).ok(),
        _ => None,
    };
    let in_source = match &carry {
        Some(tr) => match tr.transform_box(snap.extent) {
            Ok(b) => b,
            Err(_) => return Ok(()),
        },
        None => snap.extent,
    };
    let corners = [
        [in_source[0], in_source[1]],
        [in_source[2], in_source[1]],
        [in_source[2], in_source[3]],
        [in_source[0], in_source[3]],
    ];
    let mut pix_pts = Vec::with_capacity(4);
    for c in corners {
        let Some(p) = pixel_at(&pic.transform, c) else { return Ok(()) };
        pix_pts.push(p);
    }
    #[allow(clippy::cast_precision_loss)]
    let (pw, ph) = (pic.size[0] as f64, pic.size[1] as f64);
    let lo_c = pix_pts.iter().fold(f64::INFINITY, |a, p| a.min(p[0])).floor().max(0.0);
    let hi_c = pix_pts.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p[0])).ceil().min(pw);
    let lo_r = pix_pts.iter().fold(f64::INFINITY, |a, p| a.min(p[1])).floor().max(0.0);
    let hi_r = pix_pts.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p[1])).ceil().min(ph);
    if hi_c <= lo_c || hi_r <= lo_r {
        return Ok(());
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let window = [lo_c as usize, lo_r as usize, (hi_c - lo_c) as usize, (hi_r - lo_r) as usize];
    let out_w = window[2].min(snap.width.saturating_mul(2)).max(1);
    let out_h = window[3].min(snap.height.saturating_mul(2)).max(1);
    let Ok(mut rgba) = read_picture(&pic.file, window, [out_w, out_h]) else {
        return Ok(());
    };
    let _ = pic.knock_out_white;
    let is_paper = file_looks_like_paper_scan(&pic.file, pic.size);
    if is_paper {
        apply_ink_scan_premultiplied(&mut rgba, pic.brightness);
    } else if pic.brightness != 0 {
        apply_brightness(&mut rgba, pic.brightness);
    }
    let gt = snap.geo_transform;
    let dst = pixmap.data_mut();
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    for row in 0..snap.height {
        if cancel.load(Ordering::Acquire) {
            return Err("GeoTIFF 내보내기를 취소했습니다.".to_owned());
        }
        for col in 0..snap.width {
            let wx = gt[0] + (col as f64 + 0.5) * gt[1] + (row as f64 + 0.5) * gt[2];
            let wy = gt[3] + (col as f64 + 0.5) * gt[4] + (row as f64 + 0.5) * gt[5];
            let sxy = match &carry {
                Some(tr) => match tr.transform([wx, wy]) {
                    Ok(p) => p,
                    Err(_) => continue,
                },
                None => [wx, wy],
            };
            let Some([fc, fr]) = pixel_at(&pic.transform, sxy) else { continue };
            let lc = (fc - lo_c) / (hi_c - lo_c) * out_w as f64;
            let lr = (fr - lo_r) / (hi_r - lo_r) * out_h as f64;
            if lc < 0.0 || lr < 0.0 || lc >= out_w as f64 || lr >= out_h as f64 {
                continue;
            }
            let si = (lr as usize * out_w + lc as usize) * 4;
            let di = (row * snap.width + col) * 4;
            let sample = [rgba[si], rgba[si + 1], rgba[si + 2], rgba[si + 3]];
            if is_paper {
                blend_premul_over(&mut dst[di..di + 4], &sample, pic.opacity);
            } else {
                blend_straight_pixel(&mut dst[di..di + 4], sample, pic.opacity);
            }
        }
    }
    Ok(())
}

fn render_cached_tiles_sync(
    pixmap: &mut Pixmap,
    snap: &MapRenderSnapshot,
    tile: &TileRenderItem,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let Ok(to_wgs84) = Transformer::new(snap.work_epsg, 4326) else { return Ok(()) };
    let cache_dir = crate::basemap_fetch::tile_cache_dir();
    let mpp = snap.geo_transform[1].abs().max(1e-6);
    #[allow(clippy::cast_precision_loss)]
    let rect = eframe::egui::Rect::from_min_size(eframe::egui::Pos2::ZERO, eframe::egui::vec2(snap.width as f32, snap.height as f32));
    let z = crate::basemap_tiles::basemap_zoom_for(mpp, rect).min(22);
    let mut cache: std::collections::HashMap<(u32, u32), Option<image::RgbaImage>> = std::collections::HashMap::new();
    let gt = snap.geo_transform;
    let dst = pixmap.data_mut();
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    for row in 0..snap.height {
        if cancel.load(Ordering::Acquire) {
            return Err("GeoTIFF 내보내기를 취소했습니다.".to_owned());
        }
        for col in 0..snap.width {
            let wx = gt[0] + (col as f64 + 0.5) * gt[1];
            let wy = gt[3] + (row as f64 + 0.5) * gt[5];
            let Ok([lon, lat]) = to_wgs84.transform([wx, wy]) else { continue };
            let n = (1_u64 << u32::from(z)) as f64;
            let fx = (lon + 180.0) / 360.0 * n;
            let lat_r = lat.clamp(-85.0511, 85.0511).to_radians();
            let fy = (1.0 - (lat_r.tan() + 1.0 / lat_r.cos()).ln() / std::f64::consts::PI) * 0.5 * n;
            if fx < 0.0 || fy < 0.0 || fx >= n || fy >= n {
                continue;
            }
            let (tx, ty) = (fx.floor() as u32, fy.floor() as u32);
            let img_opt = cache.entry((tx, ty)).or_insert_with(|| {
                let path = crate::basemap_fetch::cached_tile_in(&cache_dir, tile.kind, z, tx, ty)?;
                let bytes = std::fs::read(&path).ok()?;
                image::load_from_memory(&bytes).ok().map(|i| i.to_rgba8())
            });
            let Some(img) = img_opt else { continue };
            let px = ((fx.fract() * f64::from(img.width())) as u32).min(img.width().saturating_sub(1));
            let py = ((fy.fract() * f64::from(img.height())) as u32).min(img.height().saturating_sub(1));
            let p = img.get_pixel(px, py).0;
            let di = (row * snap.width + col) * 4;
            blend_straight_pixel(&mut dst[di..di + 4], p, tile.opacity);
        }
    }
    Ok(())
}

/// Synchronously renders `snap` into a white-flattened 3-band RGB888 buffer (`width * height * 3`).
pub(crate) fn render_map_rgb888(snap: &MapRenderSnapshot, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("GeoTIFF 내보내기를 취소했습니다.".to_owned());
    }
    if snap.width == 0
        || snap.height == 0
        || snap.width > MAX_GEOTIFF_SIDE
        || snap.height > MAX_GEOTIFF_SIDE
        || (snap.width as u64).saturating_mul(snap.height as u64) > MAX_GEOTIFF_PIXELS
    {
        return Err("지도 영상은 한 변 8,192픽셀, 총 3,200만 픽셀 이내여야 합니다.".to_owned());
    }
    let w_u32 = u32::try_from(snap.width).map_err(|_| "지도 영상 크기가 올바르지 않습니다.".to_owned())?;
    let h_u32 = u32::try_from(snap.height).map_err(|_| "지도 영상 크기가 올바르지 않습니다.".to_owned())?;
    let mut pixmap = Pixmap::new(w_u32, h_u32)
        .ok_or_else(|| "지도 영상을 만들 메모리가 부족합니다.".to_owned())?;
    pixmap.fill(Color::WHITE);

    for tile in &snap.tiles {
        render_cached_tiles_sync(&mut pixmap, snap, tile, cancel)?;
    }
    for pic in &snap.pictures {
        render_picture_sync(&mut pixmap, snap, pic, cancel)?;
    }
    let view = RasterView {
        left: snap.extent[0],
        top: snap.extent[3],
        metres_per_pixel: snap.geo_transform[1].abs(),
        width: w_u32,
        height: h_u32,
        pixels_per_mm: snap.dpi / 25.4,
    };
    for rv in &snap.ref_vectors {
        if cancel.load(Ordering::Acquire) {
            return Err("GeoTIFF 내보내기를 취소했습니다.".to_owned());
        }
        if let Ok(drawn) = crate::ref_vector::elevation::load(&rv.spec) {
            if let Some(raster) = crate::ref_vector::elevation::render(&drawn, &rv.spec.look, view) {
                blend_premul_over(pixmap.data_mut(), &raster.rgba, rv.opacity);
            }
        }
    }
    let mut labels: Vec<OffscreenLabel> = Vec::new();
    render_survey_and_extra(&mut pixmap, snap.extent, snap.dpi, &snap.survey, &snap.extra, cancel, &mut labels)?;
    if cancel.load(Ordering::Acquire) {
        return Err("GeoTIFF 내보내기를 취소했습니다.".to_owned());
    }
    // Pixmap starts opaque white, so premultiplied RGB equals straight white-flattened RGB888.
    let mut rgb = Vec::with_capacity(snap.width * snap.height * 3);
    for px in pixmap.data().as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    composite_labels_rgb888(&mut rgb, snap.width, snap.height, snap.extent, snap.dpi, &labels);
    Ok(rgb)
}
