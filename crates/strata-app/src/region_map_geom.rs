//! Pre-projected `EPSG:5179` administrative boundary layers (`ProjectedAdminLayer`),
//! cached Earcut triangulation (reusing `survey_paint_cache::triangulate_local`),
//! `geo::InteriorPoint` label placement, and hole-aware enclave hit-testing.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;

use geo::{Area, Contains, InteriorPoint, LineString, Point, Polygon};
use strata_engine::Transformer;
use strata_net::address_search::KoreaRegionCatalog;
use strata_net::vworld_client::AdminBoundaryFeature;

use crate::survey_paint_layers::cache::{triangulate_local, CachedTriangulation};

#[path = "region_map_viewport.rs"]
mod viewport;
pub(crate) use viewport::RegionMapViewport;

const KOREA_PROJ_EPSG: u32 = 5179;
const MAX_CACHED_PROJECTED_LAYERS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct LayerCacheKey {
    pub(crate) cache_key: String,
    pub(crate) is_offline: bool,
    pub(crate) rev: u64,
}

pub(crate) struct ProjectedAdminPart {
    pub(crate) tri: Option<CachedTriangulation>,
    pub(crate) rings_5179: Vec<Vec<[f64; 2]>>,
    pub(crate) poly_5179: Polygon<f64>,
}

pub(crate) struct ProjectedAdminFeature {
    pub(crate) feature: AdminBoundaryFeature,
    pub(crate) parts: Vec<ProjectedAdminPart>,
    pub(crate) area_m2: f64,
    pub(crate) bbox_5179: [f64; 4],
    pub(crate) label_xy_5179: [f64; 2],
}

pub(crate) struct ProjectedAdminLayer {
    pub(crate) features: Vec<ProjectedAdminFeature>,
    /// Largest planar `area_m2` first so enclave metropolitan cities draw cleanly on top.
    pub(crate) draw_order: Vec<usize>,
    /// Smallest planar `area_m2` first so enclaves always win hit-tests over surrounding provinces.
    pub(crate) hit_order: Vec<usize>,
    pub(crate) bounds_5179: [f64; 4],
}

fn polygon_from_rings(rings: &[Vec<[f64; 2]>]) -> Option<Polygon<f64>> {
    let ext = rings.first().filter(|r| r.len() >= 3)?;
    let ext_ls: LineString<f64> = ext.iter().map(|&[x, y]| geo::coord! { x: x, y: y }).collect();
    let holes: Vec<LineString<f64>> = rings[1..]
        .iter()
        .filter(|r| r.len() >= 3)
        .map(|r| r.iter().map(|&[x, y]| geo::coord! { x: x, y: y }).collect())
        .collect();
    Some(Polygon::new(ext_ls, holes))
}

fn extend_bbox(b: &mut [f64; 4], xy: [f64; 2]) {
    if xy[0].is_finite() && xy[1].is_finite() {
        b[0] = b[0].min(xy[0]);
        b[1] = b[1].min(xy[1]);
        b[2] = b[2].max(xy[0]);
        b[3] = b[3].max(xy[1]);
    }
}

/// Offline-only nudge so rectangular fallback boxes (`경기`/`충남`/`경북`/`전남`) don't cover enclaves.
fn offline_nation_label_lon_lat(feat: &AdminBoundaryFeature) -> [f64; 2] {
    let [w, s, e, n] = feat.bbox_wgs84;
    let (cx, cy) = ((w + e) * 0.5, (s + n) * 0.5);
    match feat.short_name.as_str() {
        "경기" => [cx + 0.14, s + (n - s) * 0.25],
        "인천" => [w + (e - w) * 0.12, cy - 0.04],
        "충남" => [w + (e - w) * 0.32, cy],
        "세종" => [cx, n - (n - s) * 0.28],
        "대전" => [cx + 0.06, s + (n - s) * 0.28],
        "경북" => [cx + 0.08, n - (n - s) * 0.34],
        "전남" | "전남·광주" => [cx + 0.05, s + (n - s) * 0.32],
        "경남" => [w + (e - w) * 0.42, cy],
        _ => [cx, cy],
    }
}

impl ProjectedAdminLayer {
    /// Projects all features once (`EPSG:4326 -> EPSG:5179` via PROJ), builds local-origin Earcut
    /// meshes, and computes guaranteed-interior `geo::InteriorPoint` label anchors.
    pub(crate) fn build(
        raw_features: &[AdminBoundaryFeature],
        nation_mode: bool,
        is_offline: bool,
    ) -> Option<Self> {
        let fwd = Transformer::new(4326, KOREA_PROJ_EPSG).ok()?;
        let mut features = Vec::with_capacity(raw_features.len());
        let mut layer_bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

        for raw in raw_features {
            let mut parts = Vec::with_capacity(raw.polygons.len());
            let mut feat_bbox = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            let mut total_area = 0.0_f64;
            let mut best_part_area = -1.0_f64;
            let mut best_label_xy: Option<[f64; 2]> = None;

            for poly_rings in &raw.polygons {
                let mut rings_5179 = Vec::with_capacity(poly_rings.len());
                for (ring_idx, ring) in poly_rings.iter().enumerate() {
                    let proj_ring: Vec<[f64; 2]> = ring
                        .iter()
                        .filter_map(|&[lon, lat]| fwd.transform([lon, lat]).ok())
                        .filter(|xy| xy[0].is_finite() && xy[1].is_finite())
                        .collect();
                    if ring_idx == 0 && proj_ring.len() < 3 {
                        rings_5179.clear();
                        break;
                    }
                    if proj_ring.len() >= 3 {
                        rings_5179.push(proj_ring);
                    }
                }
                let Some(poly) = polygon_from_rings(&rings_5179) else { continue };
                for &xy in &rings_5179[0] {
                    extend_bbox(&mut feat_bbox, xy);
                    extend_bbox(&mut layer_bounds, xy);
                }
                let area = poly.unsigned_area();
                total_area += area;
                if area > best_part_area {
                    best_part_area = area;
                    best_label_xy = poly.interior_point().map(|p| [p.x(), p.y()]);
                }
                let tri = triangulate_local(&rings_5179);
                parts.push(ProjectedAdminPart { tri, rings_5179, poly_5179: poly });
            }
            if parts.is_empty() || !(feat_bbox[0].is_finite() && feat_bbox[2] >= feat_bbox[0]) {
                continue;
            }
            let fallback_center = [(feat_bbox[0] + feat_bbox[2]) * 0.5, (feat_bbox[1] + feat_bbox[3]) * 0.5];
            let label_xy_5179 = if nation_mode && is_offline {
                let ll = offline_nation_label_lon_lat(raw);
                fwd.transform(ll).ok().filter(|p| p[0].is_finite() && p[1].is_finite()).unwrap_or(fallback_center)
            } else {
                best_label_xy.unwrap_or(fallback_center)
            };
            features.push(ProjectedAdminFeature {
                feature: raw.clone(),
                parts,
                area_m2: total_area,
                bbox_5179: feat_bbox,
                label_xy_5179,
            });
        }
        if features.is_empty() {
            return None;
        }
        if !(layer_bounds[0].is_finite() && layer_bounds[2] > layer_bounds[0] && layer_bounds[3] > layer_bounds[1]) {
            if let (Ok(sw), Ok(ne)) = (fwd.transform([125.9, 33.1]), fwd.transform([129.7, 38.7])) {
                layer_bounds = [sw[0], sw[1], ne[0], ne[1]];
            }
        }
        let mut draw_order: Vec<usize> = (0..features.len()).collect();
        draw_order.sort_by(|&a, &b| features[b].area_m2.total_cmp(&features[a].area_m2));
        let mut hit_order = draw_order.clone();
        hit_order.reverse();
        Some(Self { features, draw_order, hit_order, bounds_5179: layer_bounds })
    }

    /// Zero-allocation, zero-PROJ hole-aware `geo::Contains` hit-test in `EPSG:5179` metres.
    pub(crate) fn hit_test_5179(&self, xy: [f64; 2]) -> Option<&ProjectedAdminFeature> {
        let pt = Point::new(xy[0], xy[1]);
        for &idx in &self.hit_order {
            let f = &self.features[idx];
            let [min_x, min_y, max_x, max_y] = f.bbox_5179;
            if xy[0] < min_x || xy[0] > max_x || xy[1] < min_y || xy[1] > max_y {
                continue;
            }
            if f.parts.iter().any(|part| part.poly_5179.contains(&pt)) {
                return Some(f);
            }
        }
        None
    }
}

thread_local! {
    static PROJECTED_CACHE: RefCell<VecDeque<(LayerCacheKey, Arc<ProjectedAdminLayer>)>> =
        const { RefCell::new(VecDeque::new()) };
}

/// Returns a cached `ProjectedAdminLayer` keyed by `(cache_key, is_offline, rev)` (LRU cap 8).
pub(crate) fn get_or_build_projected_layer(
    key: LayerCacheKey,
    features: &[AdminBoundaryFeature],
    nation_mode: bool,
) -> Option<Arc<ProjectedAdminLayer>> {
    let hit = PROJECTED_CACHE.with(|c| {
        let mut q = c.borrow_mut();
        if let Some(pos) = q.iter().position(|(k, _)| *k == key) {
            let item = q.remove(pos)?;
            let arc = Arc::clone(&item.1);
            q.push_back(item);
            return Some(arc);
        }
        None
    });
    if hit.is_some() {
        return hit;
    }
    let built = Arc::new(ProjectedAdminLayer::build(features, nation_mode, key.is_offline)?);
    PROJECTED_CACHE.with(|c| {
        let mut q = c.borrow_mut();
        if q.len() >= MAX_CACHED_PROJECTED_LAYERS {
            q.pop_front();
        }
        q.push_back((key, Arc::clone(&built)));
    });
    Some(built)
}

/// Offline, copyright-clean geographic fallback features derived solely from `KoreaRegionCatalog::overview_bounds`.
pub(crate) fn offline_sido_features() -> Vec<AdminBoundaryFeature> {
    KoreaRegionCatalog::all_sido()
        .iter()
        .filter_map(|s| {
            let b = KoreaRegionCatalog::overview_bounds(s.name)?;
            let bbox = [b.west, b.south, b.east, b.north];
            let ring = vec![[b.west, b.south], [b.east, b.south], [b.east, b.north], [b.west, b.north], [b.west, b.south]];
            Some(AdminBoundaryFeature {
                name: s.name.to_owned(),
                short_name: s.short_name.to_owned(),
                full_name: s.name.to_owned(),
                code: String::new(),
                bbox_wgs84: bbox,
                polygons: vec![vec![ring]],
            })
        })
        .collect()
}

/// Hole-aware `geo::Contains` hit-test in `EPSG:4326` (preserved for existing unit tests).
#[cfg(test)]
pub(crate) fn hit_test_admin_features(
    features: &[AdminBoundaryFeature],
    lon: f64,
    lat: f64,
) -> Option<&AdminBoundaryFeature> {
    let area_of = |f: &AdminBoundaryFeature| -> f64 {
        f.polygons.iter().filter_map(|p| polygon_from_rings(p).map(|g| g.unsigned_area())).sum()
    };
    let mut order: Vec<(usize, f64)> = features.iter().enumerate().map(|(i, f)| (i, area_of(f))).collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1));
    let pt = Point::new(lon, lat);
    for (idx, _) in order {
        let f = &features[idx];
        let [w, s, e, n] = f.bbox_wgs84;
        if lon < w || lon > e || lat < s || lat > n {
            continue;
        }
        if f.polygons.iter().filter_map(|p| polygon_from_rings(p)).any(|g| g.contains(&pt)) {
            return Some(f);
        }
    }
    None
}
