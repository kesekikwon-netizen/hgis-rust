//! Synchronous offscreen `tiny-skia` rendering of survey tables and in-memory `real_survey` layers
//! (`target/cpp-ref/src/core/MapGeoTiffExport.cpp:128-153`).

use std::sync::atomic::{AtomicBool, Ordering};

use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

use super::map_offscreen_labels::OffscreenLabel;
use crate::survey_paint_layers::{PaintLayer, PaintPart};
use crate::survey_style::{label_ink, DomainStyle, LABEL_SIZE_PT, MARKER_OUTLINE_MM};

/// Snapshot of one visible survey layer for offscreen rendering.
#[derive(Debug, Clone)]
pub(crate) struct SurveyRenderItem {
    pub layer: PaintLayer,
    pub base_style: DomainStyle,
    pub opacity: f32,
    pub show_labels: bool,
    pub label_size_pt: f32,
}

/// Snapshot of in-memory `real_survey` shapes (rings, trenches, cadastral, heritage, distance rings).
#[derive(Debug, Clone, Default)]
pub(crate) struct ExtraShapesSnapshot {
    pub survey_rings: Vec<Vec<[f64; 2]>>,
    pub trenches: Vec<Vec<[f64; 2]>>,
    pub cadastral: Vec<Vec<[f64; 2]>>,
    pub heritage: Vec<Vec<[f64; 2]>>,
    pub distance_rings: Vec<Vec<[f64; 2]>>,
}

struct WorldMap {
    min_x: f64,
    max_y: f64,
    sx: f64,
    sy: f64,
    px_per_mm: f32,
}

impl WorldMap {
    #[allow(clippy::cast_precision_loss)]
    fn new(extent: [f64; 4], width: u32, height: u32, dpi: f32) -> Self {
        Self {
            min_x: extent[0],
            max_y: extent[3],
            sx: f64::from(width) / (extent[2] - extent[0]).max(1e-9),
            sy: f64::from(height) / (extent[3] - extent[1]).max(1e-9),
            px_per_mm: dpi / 25.4,
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn px(&self, xy: [f64; 2]) -> [f32; 2] {
        [((xy[0] - self.min_x) * self.sx) as f32, ((self.max_y - xy[1]) * self.sy) as f32]
    }
}

fn make_paint(rgba: [u8; 4], opacity: f32) -> Option<Paint<'static>> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let a = (f32::from(rgba[3]) * opacity.clamp(0.0, 1.0)).round() as u8;
    if a == 0 {
        return None;
    }
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], a);
    paint.anti_alias = true;
    Some(paint)
}

fn make_stroke(width_px: f32, dashed: bool, cap: LineCap) -> Stroke {
    let w = width_px.max(0.5);
    Stroke {
        width: w,
        line_cap: cap,
        line_join: LineJoin::Round,
        dash: if dashed { StrokeDash::new(vec![w * 4.0, w * 2.0], 0.0) } else { None },
        ..Stroke::default()
    }
}

fn build_polygon_path(rings: &[Vec<[f64; 2]>], map: &WorldMap) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let mut added = false;
    for ring in rings {
        if ring.len() < 3 {
            continue;
        }
        let first = map.px(ring[0]);
        pb.move_to(first[0], first[1]);
        for pt in &ring[1..] {
            let q = map.px(*pt);
            pb.line_to(q[0], q[1]);
        }
        pb.close();
        added = true;
    }
    added.then(|| pb.finish()).flatten()
}

fn build_line_path(pts: &[[f64; 2]], map: &WorldMap, closed: bool) -> Option<tiny_skia::Path> {
    if pts.len() < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    let first = map.px(pts[0]);
    pb.move_to(first[0], first[1]);
    for pt in &pts[1..] {
        let q = map.px(*pt);
        pb.line_to(q[0], q[1]);
    }
    if closed {
        pb.close();
    }
    pb.finish()
}

fn draw_survey_item(
    pixmap: &mut Pixmap,
    map: &WorldMap,
    item: &SurveyRenderItem,
    labels_out: &mut Vec<OffscreenLabel>,
) {
    let ink = label_ink(&item.layer.rule);
    let size_pt = if item.label_size_pt > 0.0 { item.label_size_pt } else { LABEL_SIZE_PT };
    for feat in &item.layer.features {
        let (style, _) = feat.classification.resolve(item.base_style);
        for part in &feat.parts {
            match part {
                PaintPart::Polygon(rings) => {
                    if let Some(path) = build_polygon_path(rings, map) {
                        if let Some(fill) = make_paint(style.fill, item.opacity) {
                            pixmap.fill_path(&path, &fill, FillRule::EvenOdd, Transform::identity(), None);
                        }
                        if let Some(stroke_paint) = make_paint(style.stroke, item.opacity) {
                            let stroke = make_stroke(style.stroke_width_mm * map.px_per_mm, style.dashed, LineCap::Butt);
                            pixmap.stroke_path(&path, &stroke_paint, &stroke, Transform::identity(), None);
                        }
                    }
                }
                PaintPart::Line(pts) => {
                    if let Some(path) = build_line_path(pts, map, false) {
                        if let Some((casing_col, casing_w)) = style.casing {
                            if let Some(cp) = make_paint(casing_col, item.opacity) {
                                let st = make_stroke(casing_w * map.px_per_mm, false, LineCap::Square);
                                pixmap.stroke_path(&path, &cp, &st, Transform::identity(), None);
                            }
                        }
                        if let Some(sp) = make_paint(style.stroke, item.opacity) {
                            let st = make_stroke(style.stroke_width_mm * map.px_per_mm, style.dashed, LineCap::Square);
                            pixmap.stroke_path(&path, &sp, &st, Transform::identity(), None);
                        }
                    }
                }
                PaintPart::Point(pt) => {
                    let c = map.px(*pt);
                    let r = (style.marker_size_mm * map.px_per_mm * 0.5).max(1.5);
                    if let Some(circle) = PathBuilder::from_circle(c[0], c[1], r) {
                        if let Some(fill) = make_paint(style.fill, item.opacity) {
                            pixmap.fill_path(&circle, &fill, FillRule::Winding, Transform::identity(), None);
                        }
                        if let Some(sp) = make_paint(style.stroke, item.opacity) {
                            let st = make_stroke(MARKER_OUTLINE_MM * map.px_per_mm, false, LineCap::Round);
                            pixmap.stroke_path(&circle, &sp, &st, Transform::identity(), None);
                        }
                    }
                }
            }
        }
        if item.show_labels {
            if let (Some(text), Some(anchor)) = (&feat.label, feat.anchor) {
                let angle = anchor.dir.map_or(0.0, |d| {
                    #[allow(clippy::cast_possible_truncation)]
                    let mut a = (-d[1]).atan2(d[0]) as f32;
                    if a > std::f32::consts::FRAC_PI_2 {
                        a -= std::f32::consts::PI;
                    } else if a < -std::f32::consts::FRAC_PI_2 {
                        a += std::f32::consts::PI;
                    }
                    a
                });
                labels_out.push(OffscreenLabel {
                    text: text.clone(),
                    xy: anchor.xy,
                    angle,
                    ink,
                    size_pt,
                    area: feat.area,
                });
            }
        }
    }
}

/// Renders all visible survey tables & in-memory `real_survey` layers onto `pixmap`.
pub(crate) fn render_survey_and_extra(
    pixmap: &mut Pixmap,
    extent: [f64; 4],
    dpi: f32,
    items: &[SurveyRenderItem],
    extra: &ExtraShapesSnapshot,
    cancel: &AtomicBool,
    labels_out: &mut Vec<OffscreenLabel>,
) -> Result<(), String> {
    let map = WorldMap::new(extent, pixmap.width(), pixmap.height(), dpi);
    let draw_rings = |pixmap: &mut Pixmap, rings: &[Vec<[f64; 2]>], fill: [u8; 4], stroke: [u8; 4], w_mm: f32, closed: bool| {
        for ring in rings {
            let path = if closed { build_polygon_path(std::slice::from_ref(ring), &map) } else { build_line_path(ring, &map, false) };
            let Some(path) = path else { continue };
            if closed {
                if let Some(fp) = make_paint(fill, 1.0) {
                    pixmap.fill_path(&path, &fp, FillRule::EvenOdd, Transform::identity(), None);
                }
            }
            if let Some(sp) = make_paint(stroke, 1.0) {
                let st = make_stroke(w_mm * map.px_per_mm, false, LineCap::Round);
                pixmap.stroke_path(&path, &sp, &st, Transform::identity(), None);
            }
        }
    };

    draw_rings(pixmap, &extra.cadastral, [0, 0, 0, 0], [180, 145, 70, 200], 0.25, true);
    draw_rings(pixmap, &extra.heritage, [220, 38, 38, 45], [185, 28, 28, 220], 0.4, true);
    draw_rings(pixmap, &extra.distance_rings, [0, 0, 0, 0], [59, 130, 246, 220], 0.45, false);
    draw_rings(pixmap, &extra.trenches, [181, 87, 58, 70], [181, 87, 58, 230], 0.4, true);
    draw_rings(pixmap, &extra.survey_rings, [234, 88, 12, 40], [234, 88, 12, 255], 0.8, true);

    for item in items {
        if cancel.load(Ordering::Acquire) {
            return Err("GeoTIFF 내보내기를 취소했습니다.".to_owned());
        }
        draw_survey_item(pixmap, &map, item, labels_out);
    }
    Ok(())
}
