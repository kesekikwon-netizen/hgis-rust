//! Zoomable/pannable `EPSG:5179` viewport for the region map canvas, reusing `ViewportTransform`.

use eframe::egui::{Pos2, Rect, Vec2};
use strata_canvas2d::viewport::ViewportTransform;

pub(crate) const REGION_MAP_MAX_ZOOM: f64 = 16.0;

#[derive(Debug, Clone)]
pub(crate) struct RegionMapViewport {
    pub(crate) bounds_5179: [f64; 4],
    pub(crate) base_center: [f64; 2],
    pub(crate) base_mpp: f64,
    pub(crate) vp: ViewportTransform,
    last_size: [f32; 2],
}

impl RegionMapViewport {
    fn compute_base(bounds: [f64; 4], size: Vec2) -> ([f64; 2], f64) {
        let pad = 16.0_f64;
        let avail_w = (f64::from(size.x) - pad * 2.0).max(24.0);
        let avail_h = (f64::from(size.y) - pad * 2.0).max(24.0);
        let span_x = (bounds[2] - bounds[0]).max(10.0);
        let span_y = (bounds[3] - bounds[1]).max(10.0);
        let mpp = (span_x / avail_w).max(span_y / avail_h).max(0.1);
        ([(bounds[0] + bounds[2]) * 0.5, (bounds[1] + bounds[3]) * 0.5], mpp)
    }

    pub(crate) fn fit(bounds_5179: [f64; 4], size: Vec2) -> Self {
        let (center, mpp) = Self::compute_base(bounds_5179, size);
        Self {
            bounds_5179,
            base_center: center,
            base_mpp: mpp,
            vp: ViewportTransform::new(center, mpp, [f64::from(size.x.max(1.0)), f64::from(size.y.max(1.0))]),
            last_size: [size.x, size.y],
        }
    }

    pub(crate) fn sync_size(&mut self, size: Vec2) {
        if (self.last_size[0] - size.x).abs() < 0.5 && (self.last_size[1] - size.y).abs() < 0.5 {
            return;
        }
        let ratio = self.zoom_ratio();
        let (center, mpp) = Self::compute_base(self.bounds_5179, size);
        self.base_center = center;
        self.base_mpp = mpp;
        self.vp.screen_size_px = [f64::from(size.x.max(1.0)), f64::from(size.y.max(1.0))];
        self.vp.meters_per_pixel = (mpp / ratio).clamp(mpp / REGION_MAP_MAX_ZOOM, mpp);
        self.last_size = [size.x, size.y];
        self.clamp_center();
    }

    #[must_use]
    pub(crate) fn zoom_ratio(&self) -> f64 {
        (self.base_mpp / self.vp.meters_per_pixel.max(1e-6)).clamp(1.0, REGION_MAP_MAX_ZOOM)
    }

    pub(crate) fn zoom_by(&mut self, mpp_factor: f64, anchor_local: [f64; 2]) {
        let before = self.vp.screen_to_world(anchor_local);
        let min_mpp = (self.base_mpp / REGION_MAP_MAX_ZOOM).max(0.05);
        self.vp.meters_per_pixel = (self.vp.meters_per_pixel * mpp_factor).clamp(min_mpp, self.base_mpp);
        let after = self.vp.screen_to_world(anchor_local);
        self.vp.center_xy[0] += before[0] - after[0];
        self.vp.center_xy[1] += before[1] - after[1];
        self.clamp_center();
    }

    pub(crate) fn pan_by(&mut self, dx_px: f64, dy_px: f64) {
        self.vp.pan_by_pixels(dx_px, dy_px);
        self.clamp_center();
    }

    pub(crate) fn reset(&mut self) {
        self.vp.center_xy = self.base_center;
        self.vp.meters_per_pixel = self.base_mpp;
    }

    fn clamp_center(&mut self) {
        let margin_x = (self.bounds_5179[2] - self.bounds_5179[0]).max(100.0) * 0.25;
        let margin_y = (self.bounds_5179[3] - self.bounds_5179[1]).max(100.0) * 0.25;
        self.vp.center_xy[0] = self.vp.center_xy[0].clamp(self.bounds_5179[0] - margin_x, self.bounds_5179[2] + margin_x);
        self.vp.center_xy[1] = self.vp.center_xy[1].clamp(self.bounds_5179[1] - margin_y, self.bounds_5179[3] + margin_y);
    }

    #[must_use]
    pub(crate) fn world_to_pos(&self, rect: Rect, xy: [f64; 2]) -> Pos2 {
        let local = self.vp.world_to_screen(xy);
        Pos2::new(rect.left() + local[0] as f32, rect.top() + local[1] as f32)
    }

    #[must_use]
    pub(crate) fn pos_to_world(&self, rect: Rect, pos: Pos2) -> [f64; 2] {
        self.vp.screen_to_world([f64::from(pos.x - rect.left()), f64::from(pos.y - rect.top())])
    }
}
