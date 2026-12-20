//! Off-UI-thread PROJ-exact DEM window loading/resampling and offline active-layer drape
//! (`target/cpp-ref/src/app/KaTerrain3dStudio.cpp:195-338`,
//! `target/cpp-ref/src/core/Terrain3dService.cpp:91-161`, `:218-235`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use strata_engine::{picture_info, read_float_window, Transformer};
use strata_terrain3d::terrain3d_dem::{TerrainDrapeTexture, TerrainSurfaceInput};
use tiny_skia::Pixmap;

use super::gui_tab_terrain3d_export::dem_world_rect;
use crate::dialogs_modal::map_offscreen_labels::{composite_labels_rgb888, OffscreenLabel};
use crate::dialogs_modal::map_offscreen_render::{render_map_rgb888, MapRenderSnapshot};
use crate::dialogs_modal::map_offscreen_survey::render_survey_and_extra;
use crate::ref_vector::data::HeightRamp;
use crate::ref_vector::elevation::{height_colour, load as load_ref_layer, render as render_ref_layer};
use crate::ref_vector::raster::RasterView;

/// Status text when no DEM raster is loaded in the current survey.
pub(crate) const NO_DEM_MSG: &str =
    "현재 조사에 DEM이 없습니다. DEM을 불러온 뒤 「화면을 입체로」를 누르세요.";
const CANCELED_MSG: &str = "입체지형 생성을 취소했습니다.";

#[derive(Debug, Clone)]
pub(crate) struct LoadedDemScene {
    pub(crate) dem_name: String,
    pub(crate) dem_sources: Vec<PathBuf>,
    pub(crate) values: Vec<f32>,
    pub(crate) grid_w: usize,
    pub(crate) grid_h: usize,
    pub(crate) extent_w_m: f64,
    pub(crate) extent_h_m: f64,
    pub(crate) geotransform: [f64; 6],
    pub(crate) z_min: f32,
    pub(crate) z_max: f32,
    pub(crate) crs_label: String,
    pub(crate) drape: TerrainDrapeTexture,
    pub(crate) has_map_overlay: bool,
}

impl LoadedDemScene {
    #[must_use]
    pub(crate) fn surface_input(&self) -> TerrainSurfaceInput<'_> {
        TerrainSurfaceInput {
            dem: &self.values, grid_w: self.grid_w, grid_h: self.grid_h,
            extent_w_m: self.extent_w_m, extent_h_m: self.extent_h_m,
            no_data: None, drape: Some(&self.drape),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct DemSourceSpec { pub(crate) files: Vec<PathBuf>, pub(crate) display_name: String }

#[derive(Debug, Clone)]
pub(crate) struct SceneBuildRequest {
    pub(crate) source: DemSourceSpec,
    pub(crate) clip_work_rect: [f64; 4],
    pub(crate) work_epsg: u32,
    pub(crate) dem_ramp: Option<HeightRamp>,
    pub(crate) relief_strength: f32,
    pub(crate) map_snap: Option<MapRenderSnapshot>,
}

fn invert_gt(gt: &[f64; 6]) -> Option<[f64; 6]> {
    let det = gt[1] * gt[5] - gt[2] * gt[4];
    (det.is_finite() && det.abs() > 1e-18)
        .then_some([gt[0], gt[5] / det, -gt[2] / det, gt[3], -gt[4] / det, gt[1] / det])
}

fn clean_val(v: f32, nd: Option<f32>) -> f32 {
    if !v.is_finite() { return f32::NAN; }
    match nd.filter(|n| n.is_finite()) {
        Some(n) if (v - n).abs() <= 1e-4_f32.max(n.abs() * 1e-6_f32) => f32::NAN,
        _ => v,
    }
}

fn sample_bilinear(vals: &[f32], w: usize, h: usize, fc: f64, fr: f64, nd: Option<f32>) -> Option<f32> {
    if !(fc >= -0.5 && fr >= -0.5 && fc <= w as f64 - 0.5 && fr <= h as f64 - 0.5) { return None; }
    let (xc, yc) = (fc.clamp(0.0, (w - 1) as f64), fr.clamp(0.0, (h - 1) as f64));
    let (c0, r0) = ((xc.floor() as usize).min(w - 1), (yc.floor() as usize).min(h - 1));
    let (c1, r1) = ((c0 + 1).min(w - 1), (r0 + 1).min(h - 1));
    let (tx, ty) = ((xc - c0 as f64) as f32, (yc - r0 as f64) as f32);
    let ws = [(1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty];
    let ps = [vals[r0 * w + c0], vals[r0 * w + c1], vals[r1 * w + c0], vals[r1 * w + c1]];
    let (mut acc, mut wsum) = (0.0_f32, 0.0_f32);
    for (raw, wt) in ps.into_iter().zip(ws) {
        let v = clean_val(raw, nd);
        if v.is_finite() { acc += v * wt; wsum += wt; }
    }
    (wsum > 1e-6).then_some(acc / wsum)
}

struct RawDemGrid { values: Vec<f32>, w: usize, h: usize, gt: [f64; 6], rect: [f64; 4] }
struct DemHit<'a> { path: &'a Path, epsg: u32, gt: [f64; 6], wb: [f64; 4] }

fn load_dem_from_files(req: &SceneBuildRequest, cancel: &AtomicBool) -> Result<RawDemGrid, String> {
    let mut hits: Vec<DemHit<'_>> = Vec::new();
    for file in &req.source.files {
        if cancel.load(Ordering::Acquire) { return Err(CANCELED_MSG.to_owned()); }
        let info = picture_info(file).map_err(|_| "DEM을 열 수 없습니다.".to_owned())?;
        let dem_epsg = info.epsg.ok_or_else(|| "DEM 좌표계를 알 수 없습니다.".to_owned())?;
        let gt = info.transform.ok_or_else(|| "좌표 변환이 안됩니다.".to_owned())?;
        let own = dem_world_rect(info.width, info.height, &gt).ok_or_else(|| "좌표 변환이 안됩니다.".to_owned())?;
        let wb = if dem_epsg == req.work_epsg { own } else {
            Transformer::new(dem_epsg, req.work_epsg)
                .and_then(|tr| tr.transform_box(own))
                .map_err(|_| "화면 범위를 DEM 좌표로 바꾸지 못했습니다.".to_owned())?
        };
        let c = req.clip_work_rect;
        if wb[2] > c[0] && wb[0] < c[2] && wb[3] > c[1] && wb[1] < c[3] {
            hits.push(DemHit { path: file.as_path(), epsg: dem_epsg, gt, wb });
        }
    }
    if hits.is_empty() { return Err("화면 범위에 DEM이 없습니다.".to_owned()); }
    // Fast path: single north-up raster already in work CRS -> direct O(window) GDAL read.
    let north_up = hits[0].gt[2] == 0.0 && hits[0].gt[4] == 0.0 && hits[0].gt[1] > 0.0 && hits[0].gt[5] < 0.0;
    if hits.len() == 1 && hits[0].epsg == req.work_epsg && north_up {
        let g = read_float_window(hits[0].path, req.clip_work_rect, 1024).map_err(|e| e.0)?;
        let values: Vec<f32> = g.values.into_iter().map(|v| clean_val(v, g.info.no_data)).collect();
        let rect = dem_world_rect(g.info.width, g.info.height, &g.info.geotransform).ok_or_else(|| "좌표 변환이 안됩니다.".to_owned())?;
        return Ok(RawDemGrid { values, w: g.info.width, h: g.info.height, gt: g.info.geotransform, rect });
    }
    // General PROJ-exact path: cross-CRS, geographic, rotated/south-up, or multi-tile mosaic.
    let uni = hits.iter().fold(hits[0].wb, |u, h| [u[0].min(h.wb[0]), u[1].min(h.wb[1]), u[2].max(h.wb[2]), u[3].max(h.wb[3])]);
    let c = req.clip_work_rect;
    let rect = [uni[0].max(c[0]), uni[1].max(c[1]), uni[2].min(c[2]), uni[3].min(c[3])];
    let (rw, rh) = (rect[2] - rect[0], rect[3] - rect[1]);
    if !(rw > 0.0 && rh > 0.0) { return Err("화면 범위에 DEM이 없습니다.".to_owned()); }
    let s = 256.0 / rw.max(rh);
    let (ow, oh) = ((rw * s).round().clamp(2.0, 256.0) as usize, (rh * s).round().clamp(2.0, 256.0) as usize);
    let (dx, dy) = (rw / ow as f64, rh / oh as f64);
    let mut values = vec![f32::NAN; ow * oh];
    for hit in hits {
        let (file, dem_epsg, wb) = (hit.path, hit.epsg, hit.wb);
        let sub = [rect[0].max(wb[0]), rect[1].max(wb[1]), rect[2].min(wb[2]), rect[3].min(wb[3])];
        if !(sub[2] > sub[0] && sub[3] > sub[1]) { continue; }
        let dem_clip = if dem_epsg == req.work_epsg { sub } else {
            let b = Transformer::new(req.work_epsg, dem_epsg)
                .and_then(|tr| tr.transform_box(sub))
                .map_err(|_| "화면 범위를 DEM 좌표로 바꾸지 못했습니다.".to_owned())?;
            let (px, py) = ((b[2] - b[0]) * 0.02, (b[3] - b[1]) * 0.02);
            [b[0] - px, b[1] - py, b[2] + px, b[3] + py]
        };
        let Ok(g) = read_float_window(file, dem_clip, 1024) else { continue };
        let Some(inv) = invert_gt(&g.info.geotransform) else { continue };
        let tr = (dem_epsg != req.work_epsg)
            .then(|| Transformer::new(req.work_epsg, dem_epsg).map_err(|_| "화면 범위를 DEM 좌표로 바꾸지 못했습니다.".to_owned()))
            .transpose()?;
        for r in 0..oh {
            if r % 8 == 0 && cancel.load(Ordering::Acquire) { return Err(CANCELED_MSG.to_owned()); }
            let wy = rect[3] - (r as f64 + 0.5) * dy;
            if wy < wb[1] || wy > wb[3] { continue; }
            for col in 0..ow {
                let wx = rect[0] + (col as f64 + 0.5) * dx;
                if wx < wb[0] || wx > wb[2] { continue; }
                let [sx, sy] = match &tr { Some(t) => match t.transform([wx, wy]) { Ok(p) => p, Err(_) => continue }, None => [wx, wy] };
                let (ux, uy) = (sx - inv[0], sy - inv[3]);
                let (fc, fr) = (inv[1] * ux + inv[2] * uy - 0.5, inv[4] * ux + inv[5] * uy - 0.5);
                if let Some(z) = sample_bilinear(&g.values, g.info.width, g.info.height, fc, fr, g.info.no_data) {
                    values[r * ow + col] = z;
                }
            }
        }
    }
    Ok(RawDemGrid { values, w: ow, h: oh, gt: [rect[0], dx, 0.0, rect[3], 0.0, -dy], rect })
}

/// Horn 3×3 hillshade (`DemAnalyzer.cpp`, Horn 1981) using true `(cell_x, cell_y)` and NoData clamping.
fn horn_hillshade(vals: &[f32], w: usize, h: usize, cell_x: f64, cell_y: f64) -> Vec<u8> {
    let (az, alt) = (315.0_f64.to_radians(), 45.0_f64.to_radians());
    let (lx, ly, lz) = (az.sin() * alt.cos(), az.cos() * alt.cos(), alt.sin());
    let (dx8, dy8) = (8.0 * cell_x.max(1e-3), 8.0 * cell_y.max(1e-3));
    let mut out = vec![196_u8; w * h];
    for r in 0..h {
        let (rm, rp) = (r.saturating_sub(1), (r + 1).min(h - 1));
        for c in 0..w {
            let zc = vals[r * w + c];
            if !zc.is_finite() { continue; }
            let (cm, cp) = (c.saturating_sub(1), (c + 1).min(w - 1));
            let at = |rr: usize, cc: usize| { let v = vals[rr * w + cc]; if v.is_finite() { f64::from(v) } else { f64::from(zc) } };
            let dzdx = ((at(rm, cp) + 2.0 * at(r, cp) + at(rp, cp)) - (at(rm, cm) + 2.0 * at(r, cm) + at(rp, cm))) / dx8;
            let dzdy = ((at(rm, cm) + 2.0 * at(rm, c) + at(rm, cp)) - (at(rp, cm) + 2.0 * at(rp, c) + at(rp, cp))) / dy8;
            let shade = ((-dzdx * lx - dzdy * ly + lz) / (dzdx * dzdx + dzdy * dzdy + 1.0).sqrt()).clamp(0.0, 1.0);
            out[r * w + c] = (shade * 255.0).round() as u8;
        }
    }
    out
}

fn try_opaque_map_drape(snap: &MapRenderSnapshot, dw: u32, dh: u32, wr: [f64; 4], cancel: &AtomicBool) -> Option<TerrainDrapeTexture> {
    if snap.tiles.is_empty() && snap.pictures.is_empty() { return None; }
    let mut s = snap.clone();
    (s.width, s.height, s.extent) = (dw as usize, dh as usize, wr);
    s.geo_transform = [wr[0], (wr[2] - wr[0]) / f64::from(dw), 0.0, wr[3], 0.0, -(wr[3] - wr[1]) / f64::from(dh)];
    let rgb = render_map_rgb888(&s, cancel).ok()?;
    let (mut filled, mut total) = (0usize, 0usize);
    for px in rgb.chunks_exact(3).step_by(23) {
        total += 1;
        if px[0] < 248 || px[1] < 248 || px[2] < 248 { filled += 1; }
    }
    if total == 0 || filled * 4 <= total { return None; }
    let mut rgba = Vec::with_capacity(rgb.len() / 3 * 4);
    for px in rgb.chunks_exact(3) { rgba.extend_from_slice(&[px[0], px[1], px[2], 255]); }
    Some(TerrainDrapeTexture { width: dw as usize, height: dh as usize, rgba })
}

fn build_drape_texture(req: &SceneBuildRequest, vals: &[f32], gw: usize, gh: usize, wr: [f64; 4], cancel: &AtomicBool) -> Result<(TerrainDrapeTexture, bool), String> {
    let (ew, eh) = ((wr[2] - wr[0]).abs().max(1e-3), (wr[3] - wr[1]).abs().max(1e-3));
    let s = (gw.max(gh) * 2).clamp(256, 1024) as f64 / ew.max(eh);
    let (dw, dh) = ((ew * s).round().clamp(64.0, 1024.0) as u32, (eh * s).round().clamp(64.0, 1024.0) as u32);
    if let Some(tex) = req.map_snap.as_ref().and_then(|snap| try_opaque_map_drape(snap, dw, dh, wr, cancel)) {
        return Ok((tex, true));
    }
    let shade = horn_hillshade(vals, gw, gh, ew / gw as f64, eh / gh as f64);
    let mut pixmap = Pixmap::new(dw, dh).ok_or_else(|| "드레이프 메모리가 부족합니다.".to_owned())?;
    let data = pixmap.data_mut();
    for y in 0..dh as usize {
        let sy = ((y as f64 + 0.5) / f64::from(dh) * gh as f64).floor().min((gh - 1) as f64) as usize;
        for x in 0..dw as usize {
            let sx = ((x as f64 + 0.5) / f64::from(dw) * gw as f64).floor().min((gw - 1) as f64) as usize;
            let (idx, sh) = (sy * gw + sx, f32::from(shade[sy * gw + sx]) / 255.0);
            let [r, g, b] = match (req.dem_ramp, vals[idx].is_finite()) {
                (Some(ramp), true) => {
                    let c = height_colour(vals[idx], ramp);
                    let f = 1.0 - (1.0 - sh) * req.relief_strength.clamp(0.0, 0.8);
                    [(f32::from(c[0]) * f) as u8, (f32::from(c[1]) * f) as u8, (f32::from(c[2]) * f) as u8]
                }
                _ => { let l = (165.0 + 82.0 * sh).clamp(0.0, 255.0) as u8; [l, l, (f32::from(l) * 0.97) as u8] }
            };
            data[(y * dw as usize + x) * 4..(y * dw as usize + x) * 4 + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    let (mut has_overlay, mut labels) = (false, Vec::<OffscreenLabel>::new());
    if let Some(snap) = &req.map_snap {
        let view = RasterView { left: wr[0], top: wr[3], metres_per_pixel: ew / f64::from(dw), width: dw, height: dh, pixels_per_mm: 96.0 / 25.4 };
        for rv in &snap.ref_vectors {
            if cancel.load(Ordering::Acquire) { return Err(CANCELED_MSG.to_owned()); }
            if let Ok(drawn) = load_ref_layer(&rv.spec) {
                if let Some(r) = render_ref_layer(&drawn, &rv.spec.look, view) {
                    let op = rv.opacity.clamp(0.0, 1.0);
                    for (d, src) in pixmap.data_mut().chunks_exact_mut(4).zip(r.rgba.chunks_exact(4)) {
                        let a = (f32::from(src[3]) / 255.0) * op;
                        if a > 0.0 {
                            has_overlay = true;
                            for (dc, &sc) in d[..3].iter_mut().zip(&src[..3]) {
                                *dc = (f32::from(sc) * op + f32::from(*dc) * (1.0 - a)).clamp(0.0, 255.0) as u8;
                            }
                        }
                    }
                }
            }
        }
        if !snap.survey.is_empty() || !snap.extra.survey_rings.is_empty() || !snap.extra.trenches.is_empty()
            || !snap.extra.cadastral.is_empty() || !snap.extra.heritage.is_empty()
        {
            has_overlay = true;
            let _ = render_survey_and_extra(&mut pixmap, wr, 96.0, &snap.survey, &snap.extra, cancel, &mut labels);
        }
    }
    if cancel.load(Ordering::Acquire) { return Err(CANCELED_MSG.to_owned()); }
    let rgba = if labels.is_empty() {
        pixmap.data().to_vec()
    } else {
        let mut rgb = Vec::with_capacity((dw * dh * 3) as usize);
        for px in pixmap.data().chunks_exact(4) { rgb.extend_from_slice(&px[..3]); }
        composite_labels_rgb888(&mut rgb, dw as usize, dh as usize, wr, 96.0, &labels);
        let mut out = Vec::with_capacity((dw * dh * 4) as usize);
        for px in rgb.chunks_exact(3) { out.extend_from_slice(&[px[0], px[1], px[2], 255]); }
        out
    };
    Ok((TerrainDrapeTexture { width: dw as usize, height: dh as usize, rgba }, has_overlay))
}

/// Synchronously builds a real DEM scene and offline drape texture on a worker thread.
pub(crate) fn build_scene_sync(req: &SceneBuildRequest, cancel: &AtomicBool) -> Result<LoadedDemScene, String> {
    if cancel.load(Ordering::Acquire) { return Err(CANCELED_MSG.to_owned()); }
    if req.source.files.is_empty() { return Err(NO_DEM_MSG.to_owned()); }
    let raw = load_dem_from_files(req, cancel)?;
    let (values, grid_w, grid_h, geotransform, wr) = (raw.values, raw.w, raw.h, raw.gt, raw.rect);
    let (mut z_min, mut z_max, mut valid) = (f32::INFINITY, f32::NEG_INFINITY, 0usize);
    for &v in &values {
        if v.is_finite() { z_min = z_min.min(v); z_max = z_max.max(v); valid += 1; }
    }
    if valid < 3 || !z_min.is_finite() || !z_max.is_finite() {
        return Err("화면 범위에 유효한 표고 자료가 없습니다.".to_owned());
    }
    let (drape, has_map_overlay) = build_drape_texture(req, &values, grid_w, grid_h, wr, cancel)?;
    Ok(LoadedDemScene {
        dem_name: req.source.display_name.clone(), dem_sources: req.source.files.clone(), values,
        grid_w, grid_h, extent_w_m: (wr[2] - wr[0]).abs(), extent_h_m: (wr[3] - wr[1]).abs(),
        geotransform, z_min, z_max, crs_label: format!("EPSG:{}", req.work_epsg), drape, has_map_overlay,
    })
}
