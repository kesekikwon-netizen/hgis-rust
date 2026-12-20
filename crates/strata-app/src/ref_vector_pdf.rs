//! Point-text label loading/painting and Vector PDF marks export for `RefVectorLayers`.

use eframe::egui::{self, Color32, FontFamily, FontId, Painter, Rect};
use strata_canvas2d::viewport::ViewportTransform;
use strata_engine::{read_shapefile, read_table, shapefile_facts, table_facts, Cell, ColumnKind, ShapeKind, Shapes as EngineShapes, Transformer};
use strata_layout::sheet_pdf_vector::{SheetPdfLabel, SheetVectorRing};

use super::data::{LabelLook, LoadSpec, Look, PolygonFill};
use super::elevation::Drawn;
use super::{PointLabels, RefVectorLayers, Shapes};
use crate::app_state::user_files::USER_PREFIX;
use crate::gui_tab_map::{paint_placed_labels, s2w, w2s, LabelDraw, LABEL_FONT_FAMILY};
use crate::survey_style::{label_font_size_points, mm_to_points, qt_premultiplied};

/// Default label style attached to DXF `(점)` layers that carry non-empty `text` values.
pub(crate) const DXF_TEXT_LABEL: LabelLook = LabelLook {
    column: "text", size_pt: 8.0, ink: [31, 35, 40], halo_mm: 0.7, halo: [255, 255, 255, 230], bold: false, closest_scale: None, inside_only: false,
};

const SCREEN_POINT_M: f64 = 0.0254 / 96.0;
const MAX_POINT_LABELS: usize = 256;

fn scale_alpha(a: u8, opacity: f32) -> u8 {
    let c = opacity.clamp(0.0, 1.0);
    if c >= 0.999 { return a; }
    let mut out = 0_u8;
    for step in 1..=a {
        if f32::from(step) <= f32::from(a) * c + 0.5 { out = step; } else { break; }
    }
    out
}

/// Loads `(work_xy, text)` pairs for a labelled `Look::Points` layer off the UI thread.
pub(super) fn load_point_labels(spec: &LoadSpec) -> Option<PointLabels> {
    if !matches!(spec.look, Look::Points { .. }) { return None; }
    let label = spec.label?;
    let shapefile = spec.file.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp")).then(|| strata_refmap::heritage::shapefile_encoding(&spec.file));
    let facts = match &shapefile {
        Some(enc) => shapefile_facts(&spec.file, enc).ok()?,
        None => table_facts(&spec.file, &spec.table).ok()?,
    };
    if facts.kind != ShapeKind::Points || !facts.columns.iter().any(|(c, k)| c == label.column && *k == ColumnKind::Text) {
        return None;
    }
    let epsg = facts.epsg.or(shapefile.as_ref().map(|_| spec.work_epsg))?;
    let checked = Transformer::new(epsg, spec.work_epsg).ok()?;
    let carry = (epsg != spec.work_epsg).then_some(checked);
    let mut items = Vec::new();
    let mut each = |row: strata_engine::Row| -> bool {
        let Some(Cell::Text(raw)) = row.cells.first() else { return true };
        let text = raw.trim();
        if text.is_empty() { return true; }
        if let EngineShapes::Points(pts) = row.shapes {
            for pt in pts {
                let conv = match &carry { Some(t) => match t.transform(pt) { Ok(p) => p, Err(_) => continue }, None => pt };
                if conv[0].is_finite() && conv[1].is_finite() { items.push((conv, text.to_owned())); }
            }
        }
        true
    };
    let res = match &shapefile {
        Some(enc) => read_shapefile(&spec.file, enc, &[label.column], &mut each),
        None => read_table(&spec.file, &spec.table, &[label.column], &mut each),
    };
    res.ok().map(|_| (label.column, items))
}

/// Paints point-layer text annotations onto Map or Drawing with viewport culling and collision filtering.
pub(super) fn paint_point_labels(ctx: &egui::Context, p: &Painter, rect: Rect, vp: &ViewportTransform, look: &LabelLook, items: &[([f64; 2], String)], draw_opt: (f32, f32)) {
    let (opacity, paper_zoom) = draw_opt;
    let scale = vp.meters_per_pixel * f64::from(paper_zoom) / SCREEN_POINT_M;
    if look.closest_scale.is_some_and(|max_s| scale > max_s) || items.is_empty() { return; }
    let (nw, se) = (s2w(rect, vp, rect.left_top()), s2w(rect, vp, rect.right_bottom()));
    let (min_x, max_x, min_y, max_y) = (nw[0].min(se[0]), nw[0].max(se[0]), nw[1].min(se[1]), nw[1].max(se[1]));
    let bold_fam = FontFamily::Name(LABEL_FONT_FAMILY.into());
    let family = if look.bold && ctx.fonts(|f| f.families().contains(&bold_fam)) { bold_fam } else { FontFamily::Proportional };
    let font_id = FontId::new(label_font_size_points(look.size_pt) * paper_zoom, family);
    let [r, g, b] = look.ink;
    let ink = Color32::from_rgba_unmultiplied(r, g, b, scale_alpha(255, opacity));
    let (halo_color, halo_w) = if look.halo_mm > 0.0 && look.halo[3] > 0 {
        let [hr, hg, hb, ha] = qt_premultiplied([look.halo[0], look.halo[1], look.halo[2], scale_alpha(look.halo[3], opacity)]);
        (Color32::from_rgba_premultiplied(hr, hg, hb, ha), mm_to_points(look.halo_mm) * paper_zoom)
    } else { (Color32::TRANSPARENT, 0.0) };
    let mut placed: Vec<Rect> = Vec::new();
    for (xy, text) in items {
        if xy[0] < min_x || xy[0] > max_x || xy[1] < min_y || xy[1] > max_y { continue; }
        let galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text.clone(), font_id.clone(), ink));
        let origin = w2s(rect, vp, *xy) - galley.rect.size() * 0.5;
        let label_rect = Rect::from_min_size(origin, galley.rect.size());
        let padded = label_rect.expand(2.0);
        if !rect.contains_rect(label_rect) || placed.iter().any(|r| r.intersects(padded)) { continue; }
        placed.push(padded);
        paint_placed_labels(p, &[LabelDraw { galley, ink, angle: 0.0, origins: vec![origin] }], &[Some(0)], halo_w, halo_color);
        if placed.len() >= MAX_POINT_LABELS { break; }
    }
}

impl RefVectorLayers {
    /// Collects vector PDF rings and point-text labels for visible `user:*` / CAD layers whose
    /// geometries are `Shapes::Ready` (integration hook for `sheet_pdf_source.rs`).
    pub(crate) fn collect_vector_pdf_marks(
        &self,
        visible: &dyn Fn(&str) -> bool,
        label_visible: &dyn Fn(&str) -> bool,
    ) -> (Vec<SheetVectorRing>, Vec<SheetPdfLabel>) {
        let mut rings = Vec::new();
        let mut labels = Vec::new();
        for layer in &self.layers {
            if !layer.key.starts_with(USER_PREFIX) || layer.key.starts_with("user:buffer_") || !visible(&layer.key) {
                continue;
            }
            let Shapes::Ready(Drawn::Shapes(data)) = &layer.shapes else { continue };
            let [ox, oy] = data.origin;
            let filled = data.closed && !matches!(layer.spec.look, Look::Polygons { fill: PolygonFill::None, .. });
            for item in &data.items {
                let range = item.first_run as usize..(item.first_run + item.run_count) as usize;
                for run in &data.runs[range] {
                    let pts: Vec<[f64; 2]> = data.coords[run.start as usize..(run.start + run.len) as usize]
                        .iter()
                        .map(|c| [ox + f64::from(c[0]), oy + f64::from(c[1])])
                        .collect();
                    if data.points {
                        for pt in pts {
                            rings.push(SheetVectorRing { xy: vec![[pt[0] - 0.5, pt[1]], [pt[0] + 0.5, pt[1]]], filled: false });
                            rings.push(SheetVectorRing { xy: vec![[pt[0], pt[1] - 0.5], [pt[0], pt[1] + 0.5]], filled: false });
                        }
                    } else if pts.len() >= 2 {
                        rings.push(SheetVectorRing { xy: pts, filled });
                    }
                }
            }
            if label_visible(&layer.key) {
                if let (Some(ll), Some((_, items))) = (&layer.spec.label, &layer.point_labels) {
                    let halo_rgb = (ll.halo_mm > 0.0 && ll.halo[3] > 0).then_some([ll.halo[0], ll.halo[1], ll.halo[2]]);
                    for (xy, text) in items {
                        if !text.trim().is_empty() {
                            labels.push(SheetPdfLabel {
                                text: text.clone(),
                                xy: *xy,
                                size_pt: f64::from(ll.size_pt),
                                color_rgb: ll.ink,
                                halo_rgb,
                            });
                        }
                    }
                }
            }
        }
        (rings, labels)
    }
}
