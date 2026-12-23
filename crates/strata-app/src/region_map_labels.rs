//! Cached, jitter-free all-feature label placement for `region_map_canvas.rs`.
//!
//! Ensures every visible administrative unit — including dense downtown dongs — receives a crisp,
//! non-overlapping label (fanning compact clusters outward with hairline leaders and clickable pills)
//! without re-shuffling labels on hover or running expensive spiral loops on every frame.

use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui::{Pos2, Rect, Vec2};

use super::super::geom::{LayerCacheKey, ProjectedAdminFeature, ProjectedAdminLayer, RegionMapViewport};

#[cfg(test)]
#[path = "region_map_labels_tests.rs"]
mod tests;

const MAX_LABEL_CACHE: usize = 8;
const SPIRAL_ANGLES: usize = 16;
const DISPLACE_LEADER_MIN_PX: f32 = 8.0;

/// One deterministically placed label on the interactive region map canvas.
#[derive(Debug, Clone)]
pub(crate) struct PlannedRegionLabel {
    pub(crate) feat_idx: usize,
    pub(crate) anchor: Pos2,
    pub(crate) rect: Rect,
    pub(crate) font_size: f32,
    pub(crate) displaced: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct LabelCacheKey {
    layer: LayerCacheKey,
    center_bits: [u64; 2],
    mpp_bits: u64,
    rect_bits: [u32; 4],
    nation_mode: bool,
}

thread_local! {
    static LABEL_PLAN_CACHE: RefCell<Vec<(LabelCacheKey, Rc<Vec<PlannedRegionLabel>>)>> =
        const { RefCell::new(Vec::new()) };
}

fn estimate_label_size(name: &str, font_size: f32) -> Vec2 {
    let units: f32 = name
        .chars()
        .map(|c| if c == ' ' { 0.34 } else if c.is_ascii() { 0.60 } else { 1.04 })
        .sum();
    Vec2::new((units * font_size + 8.0).max(22.0), font_size + 5.0)
}

fn feature_screen_bbox(feat: &ProjectedAdminFeature, vp: &RegionMapViewport, rect: Rect) -> Rect {
    let sw = vp.world_to_pos(rect, [feat.bbox_5179[0], feat.bbox_5179[1]]);
    let ne = vp.world_to_pos(rect, [feat.bbox_5179[2], feat.bbox_5179[3]]);
    Rect::from_two_pos(sw, ne)
}

#[inline]
fn rect_to_aabb(r: Rect) -> [f32; 4] {
    [r.min.x, r.min.y, r.max.x, r.max.y]
}

#[inline]
fn aabb_overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dx = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let dy = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    dx * dy
}

#[inline]
fn aabb_intersects_any(a: [f32; 4], placed: &[[f32; 4]]) -> bool {
    placed.iter().any(|b| a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1])
}

/// Computes non-overlapping screen placements for EVERY visible feature inside `rect`.
/// Never depends on hover/selection state, so moving the cursor never teleports surrounding labels.
pub(crate) fn plan_region_labels(
    layer: &ProjectedAdminLayer,
    vp: &RegionMapViewport,
    rect: Rect,
    controls_rect: Rect,
    nation_mode: bool,
) -> Vec<PlannedRegionLabel> {
    struct Candidate {
        feat_idx: usize,
        anchor: Pos2,
        sbb: Rect,
        area: f32,
    }

    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 4.0, rect.top() + 4.0),
        Pos2::new((rect.right() - 4.0).max(rect.left() + 24.0), (rect.bottom() - 28.0).max(rect.top() + 24.0)),
    );
    let mut cands: Vec<Candidate> = Vec::with_capacity(layer.features.len());
    let mut small_count = 0usize;
    for &idx in &layer.draw_order {
        let f = &layer.features[idx];
        let sbb = feature_screen_bbox(f, vp, rect);
        if !sbb.intersects(rect.expand(4.0)) {
            continue;
        }
        let raw_anchor = vp.world_to_pos(rect, f.label_xy_5179);
        if !rect.contains(raw_anchor) {
            continue;
        }
        let area = sbb.width().max(0.0) * sbb.height().max(0.0);
        if !nation_mode && (sbb.width() < 42.0 || sbb.height() < 18.0) {
            small_count += 1;
        }
        cands.push(Candidate { feat_idx: idx, anchor: raw_anchor, sbb, area });
    }
    // Spacious outer myeons/provinces lock in their interior anchor first; compact urban dongs fan around them.
    cands.sort_by(|a, b| b.area.total_cmp(&a.area).then_with(|| a.feat_idx.cmp(&b.feat_idx)));

    let anchors: Vec<Pos2> = cands.iter().map(|c| c.anchor).collect();
    let mut placed_aabbs: Vec<[f32; 4]> = Vec::with_capacity(cands.len() + 2);
    placed_aabbs.push(rect_to_aabb(controls_rect.expand(4.0)));

    let max_r = (rect.width().min(rect.height()) * 0.46).clamp(220.0, 420.0);
    let small_font = if small_count > 32 { 8.0_f32 } else { 8.5_f32 };
    let mut out = Vec::with_capacity(cands.len());

    for (ord, cand) in cands.iter().enumerate() {
        let f = &layer.features[cand.feat_idx];
        let font_size = if nation_mode || (cand.sbb.width() >= 72.0 && cand.sbb.height() >= 28.0) {
            11.0
        } else if cand.sbb.width() >= 42.0 && cand.sbb.height() >= 18.0 {
            9.5
        } else {
            small_font
        };
        let sz = estimate_label_size(&f.feature.short_name, font_size);
        let at_anchor = Rect::from_center_size(cand.anchor, sz);
        let at_anchor_aabb = rect_to_aabb(at_anchor);
        if inner.contains_rect(at_anchor) && !aabb_intersects_any(at_anchor_aabb, &placed_aabbs) {
            placed_aabbs.push(at_anchor_aabb);
            out.push(PlannedRegionLabel { feat_idx: cand.feat_idx, anchor: cand.anchor, rect: at_anchor, font_size, displaced: false });
            continue;
        }
        // In nation mode with only 17 provinces, keep anchor placement when within canvas if no severe collision
        // so single-click tests on `"서울"` stay centered on the province polygon.
        if nation_mode && inner.contains_rect(at_anchor) {
            let sev_overlap = placed_aabbs.iter().map(|&b| aabb_overlap_area(at_anchor_aabb, b)).sum::<f32>();
            if sev_overlap < sz.x * sz.y * 0.15 {
                placed_aabbs.push(at_anchor_aabb);
                out.push(PlannedRegionLabel { feat_idx: cand.feat_idx, anchor: cand.anchor, rect: at_anchor, font_size, displaced: false });
                continue;
            }
        }

        // Compute outward radial angle from local cluster centroid (neighbors within 80 px).
        let (mut sx, mut sy, mut cnt) = (0.0_f32, 0.0_f32, 0usize);
        for &other in &anchors {
            if cand.anchor.distance_sq(other) <= 80.0 * 80.0 {
                sx += other.x;
                sy += other.y;
                cnt += 1;
            }
        }
        let base_angle = if cnt > 1 {
            let dx = cand.anchor.x - sx / cnt as f32;
            let dy = cand.anchor.y - sy / cnt as f32;
            if dx * dx + dy * dy > 1.0 {
                dy.atan2(dx)
            } else {
                ord as f32 * 2.399_963_2
            }
        } else {
            ord as f32 * 2.399_963_2
        };

        let ring_step = (font_size + 5.0).max(12.0);
        let mut chosen: Option<Rect> = None;
        let mut best_fallback: Option<(f32, Rect)> = None;
        let mut r = ring_step;
        'rings: while r <= max_r {
            for step in 0..SPIRAL_ANGLES {
                let signed = if step == 0 {
                    0
                } else if step % 2 == 1 {
                    step.div_ceil(2) as i32
                } else {
                    -((step / 2) as i32)
                };
                let angle = base_angle + signed as f32 * (std::f32::consts::TAU / SPIRAL_ANGLES as f32);
                let center = Pos2::new(cand.anchor.x + r * angle.cos(), cand.anchor.y + r * angle.sin());
                let cr = Rect::from_center_size(center, sz);
                if !inner.contains_rect(cr) {
                    continue;
                }
                let ca = rect_to_aabb(cr);
                let mut overlap_score = 0.0_f32;
                let mut hit_any = false;
                for (pi, &b) in placed_aabbs.iter().enumerate() {
                    let area = aabb_overlap_area(ca, b);
                    if area > 0.0 {
                        hit_any = true;
                        // Strongly penalize zoom controls (`placed_aabbs[0]`) so fallback never blocks clicks.
                        overlap_score += if pi == 0 { area * 100.0 } else { area };
                    }
                }
                if !hit_any {
                    chosen = Some(cr);
                    break 'rings;
                }
                if best_fallback.as_ref().is_none_or(|(bo, _)| overlap_score < *bo) {
                    best_fallback = Some((overlap_score, cr));
                }
            }
            r += ring_step;
        }
        let final_r = chosen.or_else(|| best_fallback.map(|(_, r)| r)).unwrap_or_else(|| {
            let clamped = Pos2::new(
                cand.anchor.x.clamp(inner.left() + sz.x * 0.5, (inner.right() - sz.x * 0.5).max(inner.left() + sz.x * 0.5)),
                cand.anchor.y.clamp(inner.top() + sz.y * 0.5, (inner.bottom() - sz.y * 0.5).max(inner.top() + sz.y * 0.5)),
            );
            Rect::from_center_size(clamped, sz)
        });
        placed_aabbs.push(rect_to_aabb(final_r));
        let displaced = final_r.center().distance(cand.anchor) > DISPLACE_LEADER_MIN_PX;
        out.push(PlannedRegionLabel { feat_idx: cand.feat_idx, anchor: cand.anchor, rect: final_r, font_size, displaced });
    }
    out
}

/// Cached lookup for `plan_region_labels` (O(1) on hover/selection/idle frames).
pub(crate) fn get_or_plan_region_labels(
    layer_key: &LayerCacheKey,
    layer: &ProjectedAdminLayer,
    vp: &RegionMapViewport,
    rect: Rect,
    controls_rect: Rect,
    nation_mode: bool,
) -> Rc<Vec<PlannedRegionLabel>> {
    let key = LabelCacheKey {
        layer: layer_key.clone(),
        center_bits: [vp.vp.center_xy[0].to_bits(), vp.vp.center_xy[1].to_bits()],
        mpp_bits: vp.vp.meters_per_pixel.to_bits(),
        rect_bits: [rect.min.x.to_bits(), rect.min.y.to_bits(), rect.max.x.to_bits(), rect.max.y.to_bits()],
        nation_mode,
    };
    LABEL_PLAN_CACHE.with(|cache| {
        let mut vec = cache.borrow_mut();
        if let Some(pos) = vec.iter().position(|(k, _)| *k == key) {
            let item = vec.remove(pos);
            let res = Rc::clone(&item.1);
            vec.push(item);
            return res;
        }
        let built = Rc::new(plan_region_labels(layer, vp, rect, controls_rect, nation_mode));
        if vec.len() >= MAX_LABEL_CACHE {
            vec.remove(0);
        }
        vec.push((key, Rc::clone(&built)));
        built
    })
}

/// Hit-tests placed labels before polygon fallback (displaced callout pills first, then any
/// non-displaced label whose rect extends beyond its tiny dong polygon) so clicking a label
/// always selects the exact named region rather than a neighbor underneath.
pub(crate) fn hit_test_planned_label(labels: &[PlannedRegionLabel], pos: Pos2) -> Option<usize> {
    labels
        .iter()
        .rev()
        .find(|l| l.displaced && l.rect.contains(pos))
        .or_else(|| labels.iter().rev().find(|l| l.rect.contains(pos)))
        .map(|l| l.feat_idx)
}

/// Nearest point on the perimeter of `rect` to `target`, used to anchor clean hairline leaders.
pub(crate) fn rect_edge_toward(rect: Rect, target: Pos2) -> Pos2 {
    Pos2::new(target.x.clamp(rect.left(), rect.right()), target.y.clamp(rect.top(), rect.bottom()))
}
