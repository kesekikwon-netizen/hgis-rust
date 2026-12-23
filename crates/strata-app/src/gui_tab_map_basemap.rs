//! 지도 캔버스의 배경지도 타일 그리기.
//!
//! C++ 은 QGIS 가 위성·일반도 타일을 그려 주지만 Rust 는 직접 받아 칠해야 한다
//! (target/cpp-ref/src/app/MainWindow.cpp:514,526 — background rendering keeps last preview visible).
//! gui_tab_map_canvas 가 300줄을 넘어 분리했다.

use std::collections::HashSet;

use eframe::egui::{self, Color32, Rect};
use strata_engine::Transformer;

use crate::app_state::StrataAppState;
use crate::basemap_cadastral_jobs::{CadKey, RestDecision, MAX_UPLOADS_PER_FRAME};
use crate::basemap_mesh::{paint_tile_mesh, screen_tile_range_with, tile_grid_points_with, TILE_MESH_STEPS};
use crate::basemap_paint::{paint_tile_stand_in_with, TileView, FULL_UV};
use crate::basemap_tiles::{TileGrid, TileKind};

/// 지적 텍스처를 이보다 많이 들고 있으면 이번 화면에 쓴 것만 남긴다(512px 한 장 ≈ 1 MB).
const CADASTRAL_TEXTURE_LIMIT: usize = 160;

/// 지적 그림 텍스처 옵션. 화면과 거의 같은 크기로 그릴 때는 원본(mip 0)을 그대로 쓰고,
/// 멀리 볼 때(z16 고정, 줄여 그림)만 작은 단계를 써서 가는 선이 깨지지 않게 한다.
fn cadastral_texture_options() -> egui::TextureOptions {
    egui::TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Nearest),
        ..egui::TextureOptions::LINEAR
    }
}

impl StrataAppState {
    /// 지금 칠할 배경지도 종류. 레이어 패널에서 그 행의 체크를 끄면 `None`.
    pub(crate) fn basemap_kind_to_paint(&self) -> Option<TileKind> {
        use strata_net::tile_fetcher::BasemapSource;
        let (kind, key) = match self.home_map.active_basemap {
            BasemapSource::VworldSatellite => (TileKind::Satellite, "vworld_satellite"),
            BasemapSource::VworldBase => (TileKind::Base, "vworld_base"),
            _ => return None,
        };
        let entry = self.left_layers.entries.iter().find(|e| e.layer_key == key)?;
        self.home_map.real_survey.is_layer_visible(&entry.label_ko).then_some(kind)
    }

    /// 그 배경지도 줄의 투명도(applyLayerOpacity) — 타일 색에 곱한다.
    fn basemap_opacity(&self, kind: TileKind) -> f32 {
        let key = if kind == TileKind::Satellite { "vworld_satellite" } else { "vworld_base" };
        self.left_layers
            .entries
            .iter()
            .find(|e| e.layer_key == key)
            .map_or(1.0, |e| if e.opacity.is_finite() { e.opacity.clamp(0.0, 1.0) } else { 1.0 })
    }

    /// 그 배경지도 줄의 밝기(`-1.0..=1.0`, 기본 `0.0`).
    fn basemap_brightness(&self, kind: TileKind) -> f32 {
        let key = if kind == TileKind::Satellite { "vworld_satellite" } else { "vworld_base" };
        self.left_layers
            .entries
            .iter()
            .find(|e| e.layer_key == key)
            .map_or(0.0, |e| if e.brightness.is_finite() { e.brightness.clamp(-1.0, 1.0) } else { 0.0 })
    }

    /// Premultiplied tile tint for `(opacity, brightness)` (`brightness < 0` darkens RGB).
    pub(crate) fn basemap_tile_tint(opacity: f32, brightness: f32) -> Color32 {
        let op = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 };
        let br = if brightness.is_finite() { brightness.clamp(-1.0, 1.0) } else { 0.0 };
        let shade = if br < 0.0 { (1.0 + br).clamp(0.0, 1.0) } else { 1.0 };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let c = (255.0 * shade).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgb(c, c, c).gamma_multiply(op)
    }

    /// VWorld 연속지적도(WMS) 행의 `(label_ko, opacity)`를 `layer_key` 기준으로 조회한다.
    fn cadastral_entry(&self) -> Option<(&str, f32)> {
        self.left_layers
            .entries
            .iter()
            .find(|e| e.layer_key == "vworld_cadastral_wms")
            .map(|e| (e.label_ko.as_str(), e.opacity.clamp(0.0, 1.0)))
    }

    /// VWorld 연속지적도(WMS) 행의 불투명도(`layer_key` 기준 안정 조회).
    #[cfg(test)]
    pub(crate) fn cadastral_opacity(&self) -> f32 {
        self.cadastral_entry().map_or(1.0, |(_, op)| op)
    }

    /// 범례에 VWorld 지적 그림 레이어가 있는가(없으면 지적을 칠하지 않는다).
    #[cfg(test)]
    pub(crate) fn cadastral_layer_listed(&self) -> bool {
        self.cadastral_entry().is_some()
    }

    /// Returns the cached VWorld API key; if it changed since the previous handout, clears failed
    /// marks of both fetchers and asks egui for a repaint so the view retries immediately.
    fn current_vworld_api_key(&mut self, ctx: &egui::Context) -> String {
        let (key, changed) = self.vworld_api_key.get_with_change();
        let out = key.to_owned();
        if changed {
            self.basemap_fetch.clear_failed();
            self.cadastral_fetch.clear_failed();
            ctx.request_repaint();
        }
        out
    }

    /// 배경지도 타일을 칠한다(위성·일반도). 지적 WMS 는 별도 경로다.
    pub(crate) fn paint_basemap_layer(
        &mut self,
        ctx: &egui::Context,
        p: &egui::Painter,
        rect: egui::Rect,
    ) {
        self.paint_basemap_layer_with(ctx, p, rect, |kind, api_key, z, tx, ty| {
            let key = api_key.to_owned();
            move || crate::basemap_cadastral_jobs::load_basemap_image(kind, &key, z, tx, ty)
        });
    }

    pub(crate) fn paint_basemap_layer_with<M, F>(
        &mut self,
        ctx: &egui::Context,
        p: &egui::Painter,
        rect: egui::Rect,
        mut make_job: M,
    ) where
        M: FnMut(TileKind, &str, u8, u32, u32) -> F,
        F: FnOnce() -> Option<egui::ColorImage> + Send + 'static,
    {
        let Some(kind) = self.basemap_kind_to_paint() else {
            self.basemap_tiles_painted = 0;
            return;
        };
        let api_key = self.current_vworld_api_key(ctx);
        let mpp = self.home_map.viewport.meters_per_pixel.max(1e-6);
        // Lock Drawing sheet basemap tile zoom to 96-DPI paper scale (matching cadastral) so
        // continuous desk wheel-zoom never thrashes tile zoom levels.
        let z_mpp = self.home_map.sheet_zoom.map_or(mpp, |zoom| mpp * f64::from(zoom));
        let z = crate::basemap_tiles::basemap_zoom_for(z_mpp, rect);
        let view = TileView::from_viewport(&self.home_map.viewport, rect, self.work_crs);
        let op = self.basemap_opacity(kind);
        let br = self.basemap_brightness(kind);
        let tint = Self::basemap_tile_tint(op, br);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let lift = if br > 0.0 { (br * op * 255.0).round().clamp(0.0, 255.0) as u8 } else { 0 };
        let n = crate::basemap_paint::paint_basemap_tiles_with(
            ctx,
            p,
            rect,
            kind,
            z,
            &view,
            &mut self.basemap_textures,
            &self.basemap_fetch,
            tint,
            lift,
            |tk, tz, tx, ty| make_job(tk, &api_key, tz, tx, ty),
        );
        self.basemap_tiles_painted = n;
    }

    /// 연속지적도(WMS)를 지도 위에 겹쳐 칠한다.
    pub(crate) fn paint_cadastral_layer(
        &mut self,
        ctx: &egui::Context,
        p: &egui::Painter,
        rect: egui::Rect,
    ) {
        self.paint_cadastral_layer_with(ctx, p, rect, |api_key, z, tx, ty| {
            let key = api_key.to_owned();
            move || crate::basemap_cadastral_jobs::load_cadastral_image(&key, z, tx, ty)
        });
    }

    pub(crate) fn paint_cadastral_layer_with<M, F>(
        &mut self,
        ctx: &egui::Context,
        p: &egui::Painter,
        rect: egui::Rect,
        mut make_job: M,
    ) where
        M: FnMut(&str, u8, u32, u32) -> F,
        F: FnOnce() -> Option<egui::ColorImage> + Send + 'static,
    {
        let Some((cad_label, cad_op)) = self.cadastral_entry().map(|(l, op)| (l.to_owned(), op)) else { return };
        if !self.home_map.real_survey.is_layer_visible(&cad_label) { return; }
        let cad_tint = Color32::WHITE.gamma_multiply(cad_op);
        // On a sheet the scale is the paper's, and the picture is asked for as the paper shows it at 96 dpi,
        // whatever the size of the paper on the screen (C++ kPreviewDpi, KaDrawingStudio.cpp:172).
        let paper = self.home_map.sheet_zoom.map(f64::from);
        let scale_denom = self.home_map.viewport.meters_per_pixel * crate::status_bar_text::POINTS_PER_METER * paper.unwrap_or(1.0);
        if !crate::basemap_cadastral::cadastral_visible_at_scale(scale_denom) { return; }
        let key = self.current_vworld_api_key(ctx);
        if key.trim().is_empty() { return; }
        let view = TileView::from_viewport(&self.home_map.viewport, rect, self.work_crs);
        let work_epsg = self.work_crs.epsg_code();
        let (Ok(to_wgs), Ok(to_work)) = (Transformer::new(work_epsg, 4326), Transformer::new(4326, work_epsg)) else { return };
        let Ok([lon, lat]) = to_wgs.transform(view.screen_to_meters(rect, rect.center())) else { return };
        if !lon.is_finite() || !lat.is_finite() || !(-90.0..=90.0).contains(&lat) { return; }
        let ppp = f64::from(ctx.pixels_per_point().max(0.5));
        let ground_mpp = paper.map_or(self.home_map.viewport.meters_per_pixel / ppp, |zoom| self.home_map.viewport.meters_per_pixel * zoom);
        let z_slot = usize::from(paper.is_some());
        let Some(mut z) = crate::basemap_cadastral::cadastral_zoom_with_hysteresis(ground_mpp, lat, self.home_map.last_cadastral_z[z_slot]) else {
            self.home_map.last_cadastral_z[z_slot] = None;
            return;
        };
        self.home_map.last_cadastral_z[z_slot] = Some(z);
        let Some(mut range) = screen_tile_range_with(TileGrid::WebMercator, &view, &to_wgs, rect, z) else { return };
        let tile_count = |(a, b, c, d): (u32, u32, u32, u32)| (u64::from(c.saturating_sub(a)) + 1) * (u64::from(d.saturating_sub(b)) + 1);
        while tile_count(range) > crate::basemap_cadastral::CADASTRAL_MAX_TILES as u64 && z > crate::basemap_cadastral::CADASTRAL_MIN_ZOOM {
            z -= 1;
            let Some(next) = screen_tile_range_with(TileGrid::WebMercator, &view, &to_wgs, rect, z) else { return };
            range = next;
        }
        let (x0, y0, x1, y1) = range;
        if tile_count(range) > 256 { return; }

        let (done, more_done) = self.cadastral_fetch.take_done_limited(MAX_UPLOADS_PER_FRAME);
        for (k, img) in done {
            let tex = ctx.load_texture(format!("cad_{}_{}_{}", k.0, k.1, k.2), img, cadastral_texture_options());
            self.cadastral_cells.insert(k, tex);
        }
        if more_done { ctx.request_repaint(); }

        let mut used: HashSet<CadKey> = HashSet::new();
        let mut missing: Vec<(f32, u32, u32)> = Vec::new();
        let center = rect.center();
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                let Some(pts) = tile_grid_points_with(TileGrid::WebMercator, &view, &to_work, rect, (z, tx, ty), TILE_MESH_STEPS) else { continue };
                if !Rect::from_points(&pts).intersects(rect) { continue; }
                let k = (z, tx, ty);
                if let Some(h) = self.cadastral_cells.get(&k) {
                    paint_tile_mesh(p, h.id(), &pts, FULL_UV, cad_tint);
                    used.insert(k);
                    continue;
                }
                paint_tile_stand_in_with(p, (&view, rect), &to_work, k, &pts, (crate::basemap_cadastral::CADASTRAL_MAX_ZOOM, cad_tint, 0), |sz, sx, sy| {
                    let sk = (sz, sx, sy);
                    self.cadastral_cells.get(&sk).map(|h| { used.insert(sk); h.id() })
                });
                missing.push(((pts[pts.len() / 2] - center).length_sq(), tx, ty));
            }
        }
        match self.cadastral_fetch.observe_view(ctx, &view, rect) {
            RestDecision::AtRest => {
                missing.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| (a.2, a.1).cmp(&(b.2, b.1))));
                let fetch_cap = crate::basemap_cadastral::CADASTRAL_MAX_TILES;
                for &(_, tx, ty) in missing.iter().take(fetch_cap) {
                    let k = (z, tx, ty);
                    self.cadastral_fetch.request_with(k, Some(ctx), make_job(&key, z, tx, ty));
                }
                if let Some(delay) = self
                    .cadastral_fetch
                    .earliest_retry_delay(missing.iter().take(fetch_cap).map(|&(_, tx, ty)| (z, tx, ty)))
                {
                    ctx.request_repaint_after(delay);
                }
            }
            RestDecision::Waiting(delay) if !missing.is_empty() => ctx.request_repaint_after(delay),
            RestDecision::Dragging | RestDecision::Waiting(_) => {}
        }
        self.cadastral_cells.touch_used(&used);
        self.cadastral_cells.evict_lru(&used, CADASTRAL_TEXTURE_LIMIT);
    }
}
