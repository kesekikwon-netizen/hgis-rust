//! Unified map snap resolver & snap hit marker renderer for live drawing capture and measure tools
//! (`target/cpp-ref/src/app/KaCaptureMapTool.cpp:120-190`, `KaMeasureMapTool.cpp:192-239`,
//! `src/core/LayerOps.cpp:2847-2882`).

#[path = "map_snap_collect.rs"]
mod collect;

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use strata_canvas2d::cad_snap_trace::nearby_vertices;
use strata_canvas2d::map_tools::MapToolKind;

use crate::app_state::StrataAppState;
use crate::gui_tab_map::w2s;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MapSnapKind {
    Vertex,
    Segment,
    Intersection,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MapSnapHit {
    pub(crate) point: [f64; 2],
    pub(crate) kind: MapSnapKind,
}

#[derive(Clone, Copy)]
pub(super) struct Seg {
    pub(super) a: [f64; 2],
    pub(super) b: [f64; 2],
    pub(super) source_id: usize,
    pub(super) seg_idx: usize,
    pub(super) closed: bool,
    pub(super) seg_count: usize,
}

pub(super) fn box_overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

pub(super) fn seg_bbox(a: [f64; 2], b: [f64; 2]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
}

fn project_on_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-18 {
        return a;
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len_sq).clamp(0.0, 1.0);
    [a[0] + t * dx, a[1] + t * dy]
}

fn segment_intersection(s1: &Seg, s2: &Seg) -> Option<[f64; 2]> {
    if s1.source_id == s2.source_id {
        let diff = s1.seg_idx.abs_diff(s2.seg_idx);
        let wrap = s1.closed
            && s1.seg_count > 1
            && ((s1.seg_idx == 0 && s2.seg_idx + 1 == s1.seg_count)
                || (s2.seg_idx == 0 && s1.seg_idx + 1 == s1.seg_count));
        if diff <= 1 || wrap {
            return None;
        }
    }
    let (x1, y1, x2, y2) = (s1.a[0], s1.a[1], s1.b[0], s1.b[1]);
    let (x3, y3, x4, y4) = (s2.a[0], s2.a[1], s2.b[0], s2.b[1]);
    let denom = (x1 - x2) * (y3 - y4) - (y1 - y2) * (x3 - x4);
    if denom.abs() <= 1e-12 {
        return None;
    }
    let t = ((x1 - x3) * (y3 - y4) - (y1 - y3) * (x3 - x4)) / denom;
    let u = -((x1 - x2) * (y1 - y3) - (y1 - y2) * (x1 - x3)) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        let pt = [x1 + t * (x2 - x1), y1 + t * (y2 - y1)];
        (pt[0].is_finite() && pt[1].is_finite()).then_some(pt)
    } else {
        None
    }
}

fn resolve_snap_from_candidates(
    raw_xy: [f64; 2],
    tol_m: f64,
    verts: &[[f64; 2]],
    segs: &[Seg],
) -> Option<MapSnapHit> {
    let search_bbox = [
        raw_xy[0] - tol_m,
        raw_xy[1] - tol_m,
        raw_xy[0] + tol_m,
        raw_xy[1] + tol_m,
    ];
    let mut best_v: Option<(f64, [f64; 2])> = None;
    for &pt in verts {
        if pt[0] < search_bbox[0]
            || pt[0] > search_bbox[2]
            || pt[1] < search_bbox[1]
            || pt[1] > search_bbox[3]
        {
            continue;
        }
        let d = (pt[0] - raw_xy[0]).hypot(pt[1] - raw_xy[1]);
        if d <= tol_m && best_v.is_none_or(|(bd, _)| d < bd) {
            best_v = Some((d, pt));
        }
    }
    // Any two segments intersecting within tol_m of raw_xy must each pass within tol_m of raw_xy.
    let mut near_segs: Vec<(f64, [f64; 2], Seg)> = segs
        .iter()
        .copied()
        .filter(|seg| box_overlaps(seg_bbox(seg.a, seg.b), search_bbox))
        .filter_map(|seg| {
            let proj = project_on_segment(raw_xy, seg.a, seg.b);
            let d = (proj[0] - raw_xy[0]).hypot(proj[1] - raw_xy[1]);
            (d <= tol_m).then_some((d, proj, seg))
        })
        .collect();
    near_segs.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut best_i: Option<(f64, [f64; 2])> = None;
    let cap = near_segs.len().min(64);
    for i in 0..cap {
        let bi = seg_bbox(near_segs[i].2.a, near_segs[i].2.b);
        for j in (i + 1)..cap {
            if !box_overlaps(bi, seg_bbox(near_segs[j].2.a, near_segs[j].2.b)) {
                continue;
            }
            if let Some(pt) = segment_intersection(&near_segs[i].2, &near_segs[j].2) {
                let d = (pt[0] - raw_xy[0]).hypot(pt[1] - raw_xy[1]);
                if d <= tol_m && best_i.is_none_or(|(bd, _)| d < bd) {
                    best_i = Some((d, pt));
                }
            }
        }
    }
    match (best_v, best_i) {
        (Some((dv, pv)), Some((di, pi))) => {
            // Keep exact Vertex when two distinct features merely meet at a shared corner (within 1e-6 m).
            let coincides_with_vertex = (pi[0] - pv[0]).hypot(pi[1] - pv[1]) <= 1e-6;
            Some(if !coincides_with_vertex && di < dv {
                MapSnapHit { point: pi, kind: MapSnapKind::Intersection }
            } else {
                MapSnapHit { point: pv, kind: MapSnapKind::Vertex }
            })
        }
        (Some((_, pv)), None) => Some(MapSnapHit { point: pv, kind: MapSnapKind::Vertex }),
        (None, Some((_, pi))) => Some(MapSnapHit { point: pi, kind: MapSnapKind::Intersection }),
        (None, None) => near_segs
            .first()
            .map(|(_, point, _)| MapSnapHit { point: *point, kind: MapSnapKind::Segment }),
    }
}

impl StrataAppState {
    /// Resolve snap hit at `raw_xy` (work CRS) using unified candidates & priority:
    /// nearest of {Vertex, Intersection} within `tol_m` (Intersection wins if strictly closer),
    /// else nearest Segment within `tol_m` (`LayerOps.cpp:2847-2882`).
    #[must_use]
    pub(crate) fn resolve_map_snap(&self, raw_xy: [f64; 2]) -> Option<MapSnapHit> {
        if !self.home_map.cad.snap_enabled || !raw_xy[0].is_finite() || !raw_xy[1].is_finite() {
            return None;
        }
        let mupp = self.home_map.viewport.meters_per_pixel;
        if !mupp.is_finite() || mupp <= 0.0 {
            return None;
        }
        let tol_m = self.home_map.cad.snap_tolerance_px.clamp(1.0, 128.0) * mupp;
        let bbox = [raw_xy[0] - tol_m, raw_xy[1] - tol_m, raw_xy[0] + tol_m, raw_xy[1] + tol_m];
        let (mut verts, mut segs) = (Vec::new(), Vec::new());
        self.collect_snap_geometry(bbox, &mut verts, &mut segs, None);
        resolve_snap_from_candidates(raw_xy, tol_m, &verts, &segs)
    }

    #[must_use]
    pub(crate) fn resolve_map_snap_point(&self, raw_xy: [f64; 2]) -> [f64; 2] {
        self.resolve_map_snap(raw_xy).map_or(raw_xy, |h| h.point)
    }

    pub(crate) fn clear_map_snap_state(&mut self) {
        self.home_map.snap_hit = None;
        self.home_map.scene.snap_marker_world = None;
        self.home_map.cad.preview_markers_world.clear();
    }

    pub(crate) fn update_map_snap_hover(&mut self, effective_tool: MapToolKind, hover_world: Option<[f64; 2]>) {
        let wants_snap = self.capture_active() || effective_tool == MapToolKind::Measure;
        if !wants_snap || !self.map_rendering_enabled || self.modal_window_open() {
            self.clear_map_snap_state();
            return;
        }
        let Some(raw_xy) = hover_world else {
            self.clear_map_snap_state();
            return;
        };
        let mupp = self.home_map.viewport.meters_per_pixel;
        let preview_active = self.capture_active()
            && self.home_map.cad.snap_enabled
            && self.home_map.cad.snap_preview_enabled
            && raw_xy[0].is_finite()
            && raw_xy[1].is_finite()
            && mupp.is_finite()
            && mupp > 0.0;
        if preview_active {
            // Single geometry collection pass covering max(snap tolerance, 48 px preview radius).
            let tol_m = self.home_map.cad.snap_tolerance_px.clamp(1.0, 128.0) * mupp;
            let preview_mupp = mupp.max(1e-6);
            let r = tol_m.max(48.0 * preview_mupp);
            let bbox = [raw_xy[0] - r, raw_xy[1] - r, raw_xy[0] + r, raw_xy[1] + r];
            let (mut verts, mut segs, mut rings) = (Vec::new(), Vec::new(), Vec::new());
            self.collect_snap_geometry(bbox, &mut verts, &mut segs, Some(&mut rings));
            let hit = resolve_snap_from_candidates(raw_xy, tol_m, &verts, &segs);
            self.home_map.snap_hit = hit;
            self.home_map.scene.snap_marker_world = hit.map(|h| h.point);
            self.home_map.cad.preview_markers_world =
                nearby_vertices(raw_xy, self.home_map.scene.snap_marker_world, &rings, preview_mupp, 48.0, 24);
        } else {
            let hit = self.resolve_map_snap(raw_xy);
            self.home_map.snap_hit = hit;
            self.home_map.scene.snap_marker_world = hit.map(|h| h.point);
            self.home_map.cad.preview_markers_world.clear();
        }
    }

    /// Render snap hit marker only on actual hit (`KaCaptureMapTool.cpp:120-136`, `KaMeasureMapTool.cpp:192-209`).
    pub(crate) fn paint_map_snap_marker(&self, p: &egui::Painter, rect: Rect) {
        if !self.home_map.cad.snap_enabled {
            return;
        }
        let Some(hit) = self.home_map.snap_hit else { return };
        let sp = w2s(rect, &self.home_map.viewport, hit.point);
        if !rect.contains(sp) {
            return;
        }
        if hit.kind == MapSnapKind::Intersection && self.capture_active() {
            let half = 8.0;
            let red = Stroke::new(3.0, Color32::from_rgb(220, 20, 60));
            p.circle_filled(sp, 7.0, Color32::from_rgba_unmultiplied(255, 255, 255, 240));
            p.line_segment([Pos2::new(sp.x - half, sp.y - half), Pos2::new(sp.x + half, sp.y + half)], red);
            p.line_segment([Pos2::new(sp.x - half, sp.y + half), Pos2::new(sp.x + half, sp.y - half)], red);
        } else {
            p.circle(
                sp,
                7.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, 220),
                Stroke::new(2.0, Color32::from_rgb(30, 103, 198)),
            );
        }
    }
}

#[cfg(test)]
#[path = "map_snap_resolve_tests.rs"]
mod resolve_tests;
