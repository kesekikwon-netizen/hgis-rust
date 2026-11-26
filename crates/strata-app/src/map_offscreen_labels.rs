//! Headless Korean label rasterization with white halos onto an RGB888 map buffer
//! (`target/cpp-ref/src/core/LabelOps.cpp:33-43`, `MapGeoTiffExport.cpp:129-153`).

use std::collections::HashMap;

use eframe::egui::{
    self,
    epaint::{ClippedPrimitive, Primitive, Vertex},
    text::LayoutJob,
    Align, Color32, FontFamily, FontId, ImageData, Pos2, RawInput, Rect, TextureId, Vec2, ViewportId,
};

use crate::gui_tab_map::{paint_placed_labels, LabelDraw, LABEL_FONT_FAMILY};
use crate::survey_style::{label_font_size_points, mm_to_points, qt_premultiplied, LABEL_HALO_MM, LABEL_HALO_RGBA};

/// One label to place and draw on an offscreen map picture.
#[derive(Debug, Clone)]
pub(crate) struct OffscreenLabel {
    pub text: String,
    pub xy: [f64; 2],
    pub angle: f32,
    pub ink: [u8; 3],
    pub size_pt: f32,
    pub area: f64,
}

struct AtlasTex {
    w: usize,
    h: usize,
    rgba: Vec<[u8; 4]>,
}

impl AtlasTex {
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = (u * self.w as f32 - 0.5).floor();
        let y = (v * self.h as f32 - 0.5).floor();
        let tx = (u * self.w as f32 - 0.5) - x;
        let ty = (v * self.h as f32 - 0.5) - y;
        let at = |cx: f32, cy: f32| {
            let ix = (cx.max(0.0) as usize).min(self.w.saturating_sub(1));
            let iy = (cy.max(0.0) as usize).min(self.h.saturating_sub(1));
            self.rgba
                .get(iy * self.w + ix)
                .map_or([0.0; 4], |p| p.map(f32::from))
        };
        let mix = |a: [f32; 4], b: [f32; 4], t: f32| [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t);
        let top = mix(at(x, y), at(x + 1.0, y), tx);
        let bot = mix(at(x, y + 1.0), at(x + 1.0, y + 1.0), tx);
        mix(top, bot, ty)
    }
}

fn edge_fn(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
fn blend_triangle(rgb: &mut [u8], w: usize, h: usize, tex: &AtlasTex, corners: [Vertex; 3], scale: f32) {
    let mut at = corners.map(|v| [f64::from(v.pos.x) * f64::from(scale), f64::from(v.pos.y) * f64::from(scale)]);
    let mut vtx = corners;
    let area = edge_fn(at[0], at[1], at[2]);
    if !area.is_finite() || area == 0.0 {
        return;
    }
    if area < 0.0 {
        at.swap(1, 2);
        vtx.swap(1, 2);
    }
    let area = area.abs();
    let x0 = at.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min).floor().max(0.0) as usize;
    let x1 = (at.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max).ceil().max(0.0) as usize).min(w);
    let y0 = at.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min).floor().max(0.0) as usize;
    let y1 = (at.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max).ceil().max(0.0) as usize).min(h);
    let edges = [[at[1], at[2]], [at[2], at[0]], [at[0], at[1]]];
    for row in y0..y1 {
        let py = row as f64 + 0.5;
        for col in x0..x1 {
            let p = [col as f64 + 0.5, py];
            let w0 = edge_fn(edges[0][0], edges[0][1], p);
            let w1 = edge_fn(edges[1][0], edges[1][1], p);
            let w2 = edge_fn(edges[2][0], edges[2][1], p);
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let s = [(w0 / area) as f32, (w1 / area) as f32, (w2 / area) as f32];
            let blend = |vals: [f32; 3]| s[0] * vals[0] + s[1] * vals[1] + s[2] * vals[2];
            let uv = [blend(vtx.map(|v| v.uv.x)), blend(vtx.map(|v| v.uv.y))];
            let t = tex.sample(uv[0], uv[1]);
            if t[3] <= 0.0 {
                continue;
            }
            let c = [0, 1, 2, 3].map(|ch| blend(vtx.map(|v| f32::from(v.color.to_array()[ch]))));
            let over = [0, 1, 2, 3].map(|ch| c[ch] * t[ch] / 255.0);
            let keep = 1.0 - over[3] / 255.0;
            let idx = (row * w + col) * 3;
            for (dst, src) in rgb[idx..idx + 3].iter_mut().zip(over) {
                *dst = (src + f32::from(*dst) * keep + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Renders non-overlapping Korean map labels with DPI-scaled font sizes & white halos onto `rgb`.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn composite_labels_rgb888(
    rgb: &mut [u8],
    width: usize,
    height: usize,
    extent: [f64; 4],
    dpi: f32,
    labels: &[OffscreenLabel],
) {
    if labels.is_empty() || width == 0 || height == 0 {
        return;
    }
    let scale = (dpi / 96.0).max(0.25);
    let logical_w = width as f32 / scale;
    let logical_h = height as f32 / scale;
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(logical_w, logical_h));

    let ctx = egui::Context::default();
    ctx.set_fonts(crate::gui_theme_fonts::font_definitions());
    let mut raw = RawInput { screen_rect: Some(rect), max_texture_side: Some(8192), ..Default::default() };
    raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);

    let dx_world = (extent[2] - extent[0]).max(1e-9);
    let dy_world = (extent[3] - extent[1]).max(1e-9);
    let out = ctx.run(raw, |ctx| {
        let bold = FontFamily::Name(LABEL_FONT_FAMILY.into());
        let family = if ctx.fonts(|f| f.families().contains(&bold)) { bold } else { FontFamily::Proportional };
        let mut order: Vec<usize> = (0..labels.len()).collect();
        order.sort_by(|&a, &b| labels[b].area.total_cmp(&labels[a].area));
        let mut placed: Vec<Rect> = Vec::new();
        let mut draws: Vec<LabelDraw> = Vec::new();
        let mut chosen: Vec<Option<usize>> = Vec::new();

        for idx in order {
            let lbl = &labels[idx];
            if lbl.text.is_empty() {
                continue;
            }
            let sx = ((lbl.xy[0] - extent[0]) / dx_world) as f32 * logical_w;
            let sy = ((extent[3] - lbl.xy[1]) / dy_world) as f32 * logical_h;
            let anchor = Pos2::new(sx, sy);
            if !rect.contains(anchor) {
                continue;
            }
            let font = FontId::new(label_font_size_points(lbl.size_pt), family.clone());
            let ink = Color32::from_rgb(lbl.ink[0], lbl.ink[1], lbl.ink[2]);
            let mut job = LayoutJob::simple(lbl.text.clone(), font, ink, f32::INFINITY);
            job.halign = Align::Center;
            let galley = ctx.fonts(|f| f.layout_job(job));
            let size = galley.rect.size();
            let origin = anchor - size * 0.5;
            let bounds = Rect::from_min_size(origin, size);
            if placed.iter().any(|p| p.intersects(bounds)) {
                continue;
            }
            placed.push(bounds);
            draws.push(LabelDraw { galley, ink, angle: lbl.angle, origins: vec![origin] });
            chosen.push(Some(0));
        }
        let painter = ctx.layer_painter(egui::LayerId::background());
        let [hr, hg, hb, ha] = qt_premultiplied(LABEL_HALO_RGBA);
        let halo_col = Color32::from_rgba_premultiplied(hr, hg, hb, ha);
        paint_placed_labels(&painter, &draws, &chosen, mm_to_points(LABEL_HALO_MM), halo_col);
    });

    let mut atlases: HashMap<TextureId, AtlasTex> = HashMap::new();
    for (id, delta) in &out.textures_delta.set {
        let (sz, pixels): ([usize; 2], Vec<[u8; 4]>) = match &delta.image {
            ImageData::Color(img) => (img.size, img.pixels.iter().map(Color32::to_array).collect()),
            ImageData::Font(font) => (font.size, font.srgba_pixels(None).map(|c| c.to_array()).collect()),
        };
        atlases.insert(*id, AtlasTex { w: sz[0], h: sz[1], rgba: pixels });
    }
    let primitives: Vec<ClippedPrimitive> = ctx.tessellate(out.shapes, scale);
    for clipped in &primitives {
        let Primitive::Mesh(mesh) = &clipped.primitive else { continue };
        let Some(tex) = atlases.get(&mesh.texture_id) else { continue };
        for tri in mesh.indices.as_chunks::<3>().0 {
            let found = [tri[0], tri[1], tri[2]].map(|i| mesh.vertices.get(i as usize).copied());
            if let [Some(a), Some(b), Some(c)] = found {
                blend_triangle(rgb, width, height, tex, [a, b, c], scale);
            }
        }
    }
}
