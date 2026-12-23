//! 열린 조사 파일의 레이어를 지도에 그린다(지시 3-1). 모양은 C++ `LayerStyleDefaults::forKey`,
//! 라벨은 `LabelOps` 식(`survey_style`). 범례 맨 아래 줄부터 그리고(맨 위 줄이 맨 위), 라벨은
//! QGIS 처럼 모든 도형 뒤에 그린다. 선 끝은 QGIS 기본(네모 끝, `qgslinesymbollayer.h:38`)처럼
//! 굵기 절반만큼 늘인다.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use geo::TriangulateEarcut;

use strata_canvas2d::viewport::ViewportTransform;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::survey_paint_layers::{
    cache::{bbox_intersects, cached_label_galley, fill_shape_from_projected, point_in_ring, project_triangulation, square_caps},
    line_length, paint_order, point_along, PaintFeature, PaintLayer, PaintPart,
};
use crate::survey_style::{
    DomainStyle,
    label_font_size_points, label_ink, mm_to_points, qt_premultiplied, GeomKind, LABEL_HALO_MM, LABEL_HALO_RGBA,
    LABEL_SIZE_PT,
    MARKER_OUTLINE_MM,
};

use super::gui_tab_map_geom::{s2w, w2s};
use super::gui_tab_map_survey_labels::{label_bounds, paint_placed_labels_with_halos, place_labels, rotate, LabelDraw, LabelReq};

/// 지도 라벨 글꼴(맑은 고딕 굵게, `LabelOps.cpp:33-35`) — `gui_theme_fonts` 가 있으면 등록한다.
pub(crate) const LABEL_FONT_FAMILY: &str = "map_label_bold";

type Cached = Arc<(u64, Vec<PaintLayer>)>;

fn rgba(c: [u8; 4]) -> Color32 {
    let [r, g, b, a] = qt_premultiplied(c);
    Color32::from_rgba_premultiplied(r, g, b, a)
}

/// Rebuilds paint layers only when CRS, label rules, table metadata, or monotonic row revision changes (O(tables)).
pub(super) fn cached_layers(ctx: &egui::Context, tables: &[SurveyFileTable], work: CrsCode, views: &std::collections::BTreeMap<String, crate::real_survey::LabelView>) -> Cached {
    let mut h = DefaultHasher::new();
    work.auth_id().hash(&mut h);
    // Only `rule` affects baked label strings in `PaintLayer`; size/color/halo apply at paint time.
    for (k, v) in views { if let Some(rule) = &v.rule { (k, rule).hash(&mut h); } }
    for t in tables {
        (&t.table, t.srs_id, &t.geometry_type, &t.columns, t.layer.features.revision()).hash(&mut h);
    }
    let sig = h.finish();
    let id = egui::Id::unique("ka_survey_paint_layers");
    if let Some(c) = ctx.data(|d| d.get_temp::<Cached>(id)).filter(|c| c.0 == sig) {
        return c;
    }
    let c: Cached = Arc::new((sig, crate::survey_paint_layers::build_paint_layers_with(tables, work, views)));
    ctx.data_mut(|d| d.insert_temp(id, c.clone()));
    c
}

/// 오목·구멍 있는 면도 채운다(egui 의 볼록 다각형 대신 귀 자르기 삼각형).
pub(super) fn fill_mesh(rings: &[Vec<Pos2>], fill: Color32) -> Shape {
    let ls = |r: &Vec<Pos2>| geo::LineString::from(r.iter().map(|p| (f64::from(p.x), f64::from(p.y))).collect::<Vec<_>>());
    let Some(outer) = rings.first() else { return Shape::Noop };
    let tri = geo::Polygon::new(ls(outer), rings[1..].iter().map(ls).collect()).earcut_triangles_raw();
    let mut mesh = egui::Mesh::default();
    // geo 0.33 gives the corners as pairs.
    for v in &tri.vertices {
        mesh.colored_vertex(Pos2::new(v[0] as f32, v[1] as f32), fill);
    }
    mesh.indices.extend(tri.triangle_indices.iter().filter_map(|&i| u32::try_from(i).ok()));
    Shape::mesh(mesh)
}

/// `zoom`: how many times the view shows paper enlarged (1 on the map); `s` has its millimetres already.
fn paint_feature(p: &egui::Painter, rect: Rect, vp: &ViewportTransform, s: &DomainStyle, f: &PaintFeature, zoom: f32, hatch_opacity: f32) {
    let to = |xy: &[f64; 2]| w2s(rect, vp, *xy);
    for (idx, part) in f.parts.iter().enumerate() {
        match part {
            PaintPart::Polygon(rings) => {
                let pattern = if s.mode == crate::feature_style::StyleMode::Preset { f.classification.pattern } else { crate::feature_style::Pattern::None };
                let need_fill = s.fill[3] > 0;
                let need_hatch = pattern != crate::feature_style::Pattern::None && hatch_opacity > 0.0;
                if need_fill || need_hatch {
                    if let Some(tri) = f.part_tris.get(idx).and_then(Option::as_ref) {
                        let verts = project_triangulation(rect, vp, tri);
                        if need_fill {
                            p.add(fill_shape_from_projected(&verts, &tri.indices, rgba(s.fill)));
                        }
                        if need_hatch {
                            super::survey_pattern::hatch_projected(p, rect, vp, &verts, &tri.indices, pattern, zoom, hatch_opacity);
                        }
                    }
                }
                let stroke = Stroke::new(mm_to_points(s.stroke_width_mm), rgba(s.stroke));
                for r in rings {
                    let mut pts: Vec<Pos2> = r.iter().map(to).collect();
                    if s.dashed {
                        if pts.len() > 1 && pts.first() != pts.last() {
                            if let Some(&first) = pts.first() { pts.push(first); }
                        }
                        p.extend(Shape::dashed_line(&pts, stroke, stroke.width * 4.0, stroke.width * 2.0));
                    } else { p.add(super::beveled_stroke::beveled_closed_line(&pts, stroke)); }
                }
            }
            PaintPart::Line(l) => {
                let pts: Vec<Pos2> = l.iter().map(to).collect();
                if let Some((c, w)) = s.casing {
                    let w = mm_to_points(w);
                    p.add(Shape::line(square_caps(&pts, w * 0.5), Stroke::new(w, rgba(c))));
                }
                let w = mm_to_points(s.stroke_width_mm);
                let stroke = Stroke::new(w, rgba(s.stroke));
                if s.dashed { p.extend(Shape::dashed_line(&pts, stroke, w * 4.0, w * 2.0)); }
                else { p.add(Shape::line(square_caps(&pts, w * 0.5), stroke)); }
            }
            PaintPart::Point(pt) => {
                // 기호 크기는 원 지름, 테두리 0.6 mm 는 그 둘레 가운데에 걸친다(실측 26 px = 4.6 mm × 1.5).
                let stroke = Stroke::new(mm_to_points(MARKER_OUTLINE_MM * zoom), rgba(s.stroke));
                p.circle(to(pt), mm_to_points(s.marker_size_mm) * 0.5, rgba(s.fill), stroke);
            }
        }
    }
}

fn label_font(ctx: &egui::Context) -> FontId {
    let bold = FontFamily::Name(LABEL_FONT_FAMILY.into());
    let family = if ctx.fonts(|f| f.families().contains(&bold)) { bold } else { FontFamily::Proportional };
    FontId::new(label_font_size_points(LABEL_SIZE_PT), family)
}

/// 지물에서 가장 긴 선(작업 좌표계).
fn longest_line(f: &PaintFeature) -> Option<&Vec<[f64; 2]>> {
    f.parts
        .iter()
        .filter_map(|p| match p {
            PaintPart::Line(l) => Some(l),
            _ => None,
        })
        .max_by(|a, b| line_length(a).total_cmp(&line_length(b)))
}

/// 라벨 하나의 후보 자리와 그릴 글. 자리가 화면 밖이면 없다.
fn label_for(ctx: &egui::Context, (font, ink): (&FontId, Color32), rect: Rect, vp: &ViewportTransform, layer: &PaintLayer, f: &PaintFeature, zoom: f32) -> Option<(LabelReq, LabelDraw)> {
    let (text, anchor) = (f.label.as_ref()?, f.anchor?);
    let a = w2s(rect, vp, anchor.xy);
    if !rect.contains(a) {
        return None;
    }
    let galley = cached_label_galley(ctx, text, font, ink);
    let size = galley.rect.size();
    let (w, h) = (size.x, size.y);
    let (angle, origins, fits_inside) = match layer.kind {
        GeomKind::Polygon => {
            let origin = a - size * 0.5;
            let biggest = f.parts.iter().filter_map(|p| match p {
                PaintPart::Polygon(r) => r.first(),
                _ => None,
            });
            let ring: Vec<Pos2> = biggest.max_by_key(|r| r.len()).map(|r| r.iter().map(|xy| w2s(rect, vp, *xy)).collect()).unwrap_or_default();
            let fits = [origin, origin + Vec2::new(w, 0.0), origin + size, origin + Vec2::new(0.0, h)].iter().all(|c| point_in_ring(*c, &ring));
            (0.0, vec![origin], fits)
        }
        GeomKind::Line => {
            // 글 폭만큼 걸친 선 구간의 양 끝을 잇는 방향(QGIS 선 따라 놓기처럼 꺾인 자리에서도 평평하게).
            // 화면은 y 가 아래로 자란다. 글이 거꾸로 서지 않게 ±90° 안으로 돌린다.
            let half_world = f64::from(w * 0.5) * vp.meters_per_pixel;
            let chord = longest_line(f).and_then(|l| {
                let mid = line_length(l) * 0.5;
                let (s, e) = (point_along(l, mid - half_world)?, point_along(l, mid + half_world)?);
                let (s, e) = (w2s(rect, vp, s), w2s(rect, vp, e));
                (s != e).then(|| e - s)
            });
            let d = anchor.dir.unwrap_or([1.0, 0.0]);
            let chord = chord.unwrap_or(Vec2::new(d[0] as f32, -d[1] as f32));
            let mut ang = chord.y.atan2(chord.x);
            if ang > std::f32::consts::FRAC_PI_2 {
                ang -= std::f32::consts::PI;
            } else if ang < -std::f32::consts::FRAC_PI_2 {
                ang += std::f32::consts::PI;
            }
            // 글 상자 아래 가운데가 선 위에 닿는다(선 위쪽).
            (ang, vec![a - rotate(Vec2::new(w * 0.5, h), ang)], true)
        }
        GeomKind::Point => {
            // QGIS 둘레 놓기(pal feature.cpp createCandidatesAroundPoint)의 값싼 차례:
            // 오른쪽 위 → 오른쪽 → 위 → 오른쪽 아래 → 왼쪽 위 → 아래 → 왼쪽 → 왼쪽 아래.
            let rad = mm_to_points((layer.style.marker_size_mm + MARKER_OUTLINE_MM) * zoom) * 0.5;
            let k = rad * std::f32::consts::FRAC_1_SQRT_2;
            let offs = [
                Vec2::new(k, -k - h),
                Vec2::new(rad, -h * 0.5),
                Vec2::new(-w * 0.5, -rad - h),
                Vec2::new(k, k),
                Vec2::new(-k - w, -k - h),
                Vec2::new(-w * 0.5, rad),
                Vec2::new(-rad - w, -h * 0.5),
                Vec2::new(-k - w, k),
            ];
            (0.0, offs.iter().map(|o| a + *o).collect(), true)
        }
    };
    let candidates = origins.iter().map(|o| label_bounds(*o, size, angle)).collect();
    Some((LabelReq { candidates, fits_inside, area: f.area }, LabelDraw { galley, ink, angle, origins }))
}

impl StrataAppState {
    /// 열린 조사 파일의 표를 범례 차례·표시·라벨 체크대로 지도에 그린다.
    pub(crate) fn paint_survey_tables(&self, ctx: &egui::Context, p: &egui::Painter, rect: Rect) {
        self.paint_survey_tables_in(ctx, p, rect, &self.home_map.viewport, 1.0);
    }

    /// The same into a view: the map, or the map frame of a sheet, which shows paper `zoom` times as large.
    pub(crate) fn paint_survey_tables_in(&self, ctx: &egui::Context, p: &egui::Painter, rect: Rect, view: &ViewportTransform, zoom: f32) {
        if self.survey_tables.is_empty() {
            return;
        }
        let perf_layers =
            crate::perf_recorder::begin_part(crate::perf_recorder::PerfPart::SurveyLayers);
        let cached = cached_layers(ctx, &self.survey_tables, self.work_crs.into(), &self.home_map.real_survey.label_views);
        let layers = &cached.1;
        let rs = &self.home_map.real_survey;
        let vp = view;
        let order = paint_order(&self.left_layers.entries, layers);
        drop(perf_layers);
        let perf_lbl_init =
            crate::perf_recorder::begin_part(crate::perf_recorder::PerfPart::Labels);
        // Letters and lines are those of the paper, enlarged with it.
        let font = label_font(ctx);
        let font = FontId::new(font.size * zoom, font.family);
        drop(perf_lbl_init);
        let (nw, se) = (s2w(rect, vp, rect.left_top()), s2w(rect, vp, rect.right_bottom()));
        let base_view_bbox = [nw[0].min(se[0]), nw[1].min(se[1]), nw[0].max(se[0]), nw[1].max(se[1])];
        let (mut reqs, mut draws, mut draw_halos) = (Vec::new(), Vec::new(), Vec::new());
        for i in order {
            let layer = &layers[i];
            let title = self.left_layers.entries.iter().find(|e| e.layer_key == layer.table).map_or(layer.title.as_str(), |e| e.label_ko.as_str());
            if !rs.is_layer_visible(title) {
                continue;
            }
            {
                let _perf_feat =
                    crate::perf_recorder::begin_part(crate::perf_recorder::PerfPart::SurveyLayers);
                let base = *rs.layer_styles.get(&layer.table).unwrap_or(&layer.style);
                let opacity = self.left_layers.entries.iter().find(|e| e.layer_key == layer.table).map_or(1.0, |e| e.opacity.clamp(0.0, 1.0));
                let max_mm = base.marker_size_mm.max(base.stroke_width_mm).max(0.6).max(base.casing.map_or(0.0, |(_, w)| w)) + MARKER_OUTLINE_MM;
                let pad = f64::from(mm_to_points(max_mm * zoom)) * vp.meters_per_pixel.abs();
                let view_bbox = [base_view_bbox[0] - pad, base_view_bbox[1] - pad, base_view_bbox[2] + pad, base_view_bbox[3] + pad];
                for f in &layer.features {
                    if !f.bbox.is_some_and(|b| bbox_intersects(b, view_bbox)) {
                        continue;
                    }
                    let (style, _) = f.classification.resolve(base);
                    let mut style = style.on_paper(zoom);
                    if opacity < 1.0 {
                        let fade = |c: [u8; 4]| [c[0], c[1], c[2], (f32::from(c[3]) * opacity).round() as u8];
                        style.fill = fade(style.fill);
                        style.stroke = fade(style.stroke);
                        style.casing = style.casing.map(|(c, w)| (fade(c), w));
                    }
                    paint_feature(p, rect, vp, &style, f, zoom, opacity);
                }
            }
            // Per-layer size/color/halo from LabelView (`LabelOps.cpp:130-190`), defaulting to 8 pt, dark ink, white halo.
            if rs.is_label_visible(title) {
                let _perf_lbl =
                    crate::perf_recorder::begin_part(crate::perf_recorder::PerfPart::Labels);
                let view = rs.label_views.get(&layer.table);
                let size = view.and_then(|v| v.size_tenths);
                let font = size.map_or_else(|| font.clone(), |t| FontId::new(label_font_size_points(f32::from(t.clamp(10, 720)) / 10.0) * zoom, font.family.clone()));
                let [r, g, b] = view.and_then(|v| v.color_rgb).unwrap_or_else(|| label_ink(&layer.rule));
                let ink = Color32::from_rgb(r, g, b);
                let use_halo = view.and_then(|v| v.halo).unwrap_or(true);
                for (req, draw) in layer
                    .features
                    .iter()
                    .filter(|f| f.anchor.is_some_and(|a| bbox_intersects([a.xy[0], a.xy[1], a.xy[0], a.xy[1]], base_view_bbox)))
                    .filter_map(|f| label_for(ctx, (&font, ink), rect, vp, layer, f, zoom))
                {
                    reqs.push(req);
                    draws.push(draw);
                    draw_halos.push(use_halo);
                }
            }
        }
        let _perf_lbl_end =
            crate::perf_recorder::begin_part(crate::perf_recorder::PerfPart::Labels);
        let chosen = place_labels(&reqs);
        paint_placed_labels_with_halos(p, &draws, &chosen, &draw_halos, mm_to_points(LABEL_HALO_MM) * zoom, rgba(LABEL_HALO_RGBA));
    }
}

#[cfg(test)]
#[path = "gui_tab_map_survey_tests.rs"]
mod tests;
