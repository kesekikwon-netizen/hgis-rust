//! Pre-triangulated local-origin polygon caches, world bounding boxes, and bounded label galley cache
//! for `gui_tab_map_survey.rs` (PERF-04).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, text::LayoutJob, Align, Color32, FontFamily, FontId, Galley, Pos2, Rect, Shape};
use geo::TriangulateEarcut;
use strata_canvas2d::viewport::ViewportTransform;

use crate::gui_tab_map::w2s;
use crate::survey_paint_layers::PaintPart;

/// Maximum cached label galleys before clearing the frame-reused temp map.
const MAX_GALLEY_CACHE: usize = 2048;

/// Earcut triangulation built once at cache construction time in local `f64` coordinates
/// relative to `origin` (`[min_x, min_y]` in work CRS) so EPSG:5186/5187 large coordinates
/// (200,000 / 500,000 m) never suffer precision loss during earcut or projection.
#[derive(Debug, Clone)]
pub(crate) struct CachedTriangulation {
    pub(crate) origin: [f64; 2],
    pub(crate) local_vertices: Vec<[f64; 2]>,
    pub(crate) indices: Vec<u32>,
}

/// Computes local-origin earcut triangulation once for a polygon's outer ring and optional holes.
/// Returns `None` when rings are empty, degenerate (`< 3` points), or contain non-finite coordinates.
pub(crate) fn triangulate_local(rings: &[Vec<[f64; 2]>]) -> Option<CachedTriangulation> {
    let outer = rings.first().filter(|r| r.len() >= 3)?;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    for ring in std::iter::once(outer).chain(rings[1..].iter().filter(|r| r.len() >= 3)) {
        for p in ring {
            if !p[0].is_finite() || !p[1].is_finite() {
                return None;
            }
            min_x = min_x.min(p[0]);
            min_y = min_y.min(p[1]);
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return None;
    }
    let origin = [min_x, min_y];
    let to_ls = |r: &Vec<[f64; 2]>| {
        geo::LineString::from(
            r.iter()
                .map(|p| (p[0] - origin[0], p[1] - origin[1]))
                .collect::<Vec<_>>(),
        )
    };
    let holes: Vec<_> = rings[1..].iter().filter(|r| r.len() >= 3).map(to_ls).collect();
    let tri = geo::Polygon::new(to_ls(outer), holes).earcut_triangles_raw();
    if tri.triangle_indices.is_empty() {
        return None;
    }
    let indices: Vec<u32> = tri.triangle_indices.iter().filter_map(|&i| u32::try_from(i).ok()).collect();
    if indices.len() != tri.triangle_indices.len() {
        return None;
    }
    Some(CachedTriangulation { origin, local_vertices: tri.vertices, indices })
}

/// Projects cached local vertices to screen points using `f64` world coordinates before `Pos2` cast.
pub(crate) fn project_triangulation(rect: Rect, vp: &ViewportTransform, tri: &CachedTriangulation) -> Vec<Pos2> {
    tri.local_vertices
        .iter()
        .map(|lv| w2s(rect, vp, [tri.origin[0] + lv[0], tri.origin[1] + lv[1]]))
        .collect()
}

/// Builds a solid fill `Shape::Mesh` from pre-projected screen vertices and cached earcut indices.
pub(crate) fn fill_shape_from_projected(screen_verts: &[Pos2], indices: &[u32], fill: Color32) -> Shape {
    if screen_verts.is_empty() || indices.is_empty() {
        return Shape::Noop;
    }
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(screen_verts.len());
    for &pos in screen_verts {
        mesh.colored_vertex(pos, fill);
    }
    mesh.indices.extend_from_slice(indices);
    Shape::mesh(mesh)
}

/// Computes the world-CRS `[min_x, min_y, max_x, max_y]` bounding box across all parts of a feature.
pub(crate) fn feature_bbox(parts: &[PaintPart]) -> Option<[f64; 4]> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let mut add = |p: &[f64; 2]| {
        if p[0].is_finite() && p[1].is_finite() {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        }
    };
    for part in parts {
        match part {
            PaintPart::Point(pt) => add(pt),
            PaintPart::Line(pts) => pts.iter().for_each(&mut add),
            PaintPart::Polygon(rings) => rings.iter().flatten().for_each(&mut add),
        }
    }
    (b[0] <= b[2] && b[1] <= b[3]).then_some(b)
}

/// Axis-aligned bounding-box intersection check in world CRS.
pub(crate) fn bbox_intersects(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

/// Extends both ends of an open polyline by `half` for QGIS square caps.
pub(crate) fn square_caps(pts: &[Pos2], half: f32) -> Vec<Pos2> {
    let mut out = pts.to_vec();
    let n = out.len();
    if n >= 2 {
        let d0 = (out[0] - out[1]).normalized();
        let d1 = (out[n - 1] - out[n - 2]).normalized();
        out[0] += d0 * half;
        out[n - 1] += d1 * half;
    }
    out
}

/// Ray-casting point-in-ring test in screen coordinates for polygon label fitting.
pub(crate) fn point_in_ring(pt: Pos2, ring: &[Pos2]) -> bool {
    let mut inside = false;
    for w in ring.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.y > pt.y) != (b.y > pt.y) && pt.x < a.x + (pt.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// Rect perimeter projection helper used by `survey_paint_layers::shapes_extent_in`.
pub(crate) fn outer_box_of(mut f: impl FnMut(f64, f64) -> [f64; 2], r: [f64; 4]) -> [f64; 4] {
    const STEPS: usize = 22;
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for i in 0..=STEPS {
        let t = i as f64 / STEPS as f64;
        let (x, y) = (r[0] + (r[2] - r[0]) * t, r[1] + (r[3] - r[1]) * t);
        for q in [f(x, r[1]), f(x, r[3]), f(r[0], y), f(r[2], y)] {
            b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])];
        }
    }
    b
}

#[derive(Hash, PartialEq, Eq)]
struct GalleyKey {
    text: String,
    size_bits: u32,
    family: FontFamily,
    ink: [u8; 4],
    ppp_bits: u32,
}

type GalleyCache = Arc<Mutex<HashMap<GalleyKey, Arc<Galley>>>>;

/// Reuses laid-out label `Arc<Galley>` across frames when text, font, colour, and DPI scale match.
pub(crate) fn cached_label_galley(ctx: &egui::Context, text: &str, font: &FontId, ink: Color32) -> Arc<Galley> {
    let key = GalleyKey {
        text: text.to_owned(),
        size_bits: font.size.to_bits(),
        family: font.family.clone(),
        ink: ink.to_array(),
        ppp_bits: ctx.pixels_per_point().to_bits(),
    };
    let id = egui::Id::unique("ka_survey_label_galleys");
    let cache = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with::<GalleyCache>(id, || Arc::new(Mutex::new(HashMap::new())))
            .clone()
    });
    if let Ok(map) = cache.lock() {
        if let Some(galley) = map.get(&key) {
            return Arc::clone(galley);
        }
    }
    let mut job = LayoutJob::simple(text.to_owned(), font.clone(), ink, f32::INFINITY);
    job.halign = Align::Center;
    let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
    if let Ok(mut map) = cache.lock() {
        if map.len() >= MAX_GALLEY_CACHE {
            map.clear();
        }
        map.insert(key, Arc::clone(&galley));
    }
    galley
}
