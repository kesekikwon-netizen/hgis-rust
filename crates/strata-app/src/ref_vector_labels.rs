//! The letters over the shapes of the reference layers (the unit symbols of the geology map).
//!
//! C++ lets QGIS write them (`target/cpp-ref/src/core/GeologyMapService.cpp:426-455`: the column 기호 over
//! the polygon, Malgun Gothic 8 pt in 40/40/40, a white edge of 0.6 mm at alpha 220). Here the places come
//! from the map engine (`strata-mapengine`: the shapes cut to the view by the `geo` crate, the labels
//! placed by the RustGIS engine): over the part of each shape that is in view, no label over another.
//! This file asks the engine off the UI thread whenever the view or the labelled layers change, and
//! writes what it placed last in the app's own font.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, FontFamily, FontId, Painter, Rect};
use strata_canvas2d::viewport::ViewportTransform;
use strata_mapengine::{LabelEngine, LabelSource, PlacedText, ViewBox};

use crate::basemap_tile_key::RestDecision;
use crate::gui_tab_drawing::gui_tab_drawing_frame::quantize_screen_font_px;
use crate::gui_tab_map::{w2s, LABEL_FONT_FAMILY};
use crate::ref_vector::cache::RefSlot;
use crate::ref_vector::data::{LabelLook, LoadSpec};
use crate::survey_style::{label_font_size_points, mm_to_points, qt_premultiplied};

#[cfg(test)]
#[path = "ref_vector_labels_tests.rs"]
mod tests;

/// Runs work off the UI thread.
pub(crate) type Runner = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

/// What the engine is asked: the work CRS, the labelled layers and the view.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    work_epsg: u32,
    sources: Vec<LabelSource>,
    view: ViewBox,
}

/// A layer's label look as the engine takes it: Qt points and millimetres become screen points.
pub(crate) fn source(key: &str, spec: &LoadSpec, look: &LabelLook) -> LabelSource {
    let [r, g, b] = look.ink;
    let halo = (look.halo_mm > 0.0 && look.halo[3] > 0)
        .then(|| (look.halo, mm_to_points(look.halo_mm)));
    let look = strata_mapengine::LabelLook { column: look.column.to_owned(), size_pt: label_font_size_points(look.size_pt), ink: [r, g, b, 255], bold: look.bold, halo, closest_scale: look.closest_scale, inside_only: look.inside_only };
    LabelSource { key: key.to_owned(), file: spec.file.clone(), table: Some(spec.table.clone()), look }
}

/// The view the engine is asked about. On a sheet the screen shows the paper `paper_zoom` times as large;
/// the engine sees the paper at its own size, so that sizes in points and the scale are those of the paper.
pub(crate) fn engine_view(rect: Rect, vp: &ViewportTransform, paper_zoom: f32) -> ViewBox {
    let zoom = f64::from(paper_zoom);
    ViewBox { centre: vp.center_xy, metres_per_point: vp.meters_per_pixel * zoom, width_pt: f64::from(rect.width()) / zoom, height_pt: f64::from(rect.height()) / zoom }
}

#[derive(Default)]
struct LabelSlot {
    placed: Vec<PlacedText>,
    placed_for: Option<Asked>,
    asking: Option<(Asked, Receiver<Vec<PlacedText>>)>,
}

/// The labels of the reference layers: shared engine plus independent Map/Drawing slots.
#[derive(Default)]
pub(crate) struct Labels {
    engine: Arc<Mutex<LabelEngine>>,
    slots: [LabelSlot; 2],
}

impl Labels {
    /// Whether the engine is still being asked in any slot (the scripted screenshots wait for its answer).
    pub(crate) fn is_busy(&self) -> bool {
        self.slots.iter().any(|s| s.asking.is_some())
    }

    /// Writes the labels of these layers for this view. The engine is asked again when the view or the
    /// layers changed; until it answers, the labels placed last stay on their ground.
    #[allow(clippy::too_many_arguments)] // a view of the map is made of this many things
    #[cfg(test)] // the app paints through `paint_zoomed_in`; the tests of the map keep this form
    pub(crate) fn paint(&mut self, ctx: &egui::Context, p: &Painter, rect: Rect, vp: &ViewportTransform, work_epsg: u32, sources: Vec<LabelSource>, runner: &Runner) {
        self.paint_zoomed_in(ctx, p, rect, vp, work_epsg, sources, runner, 1.0, RefSlot::Map, RestDecision::AtRest, None, false);
    }

    /// Dual-slot, drag-debounced, smoothly clipped 2-pass multi-halo label painter for Map and Drawing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_zoomed_in(
        &mut self,
        ctx: &egui::Context,
        p: &Painter,
        rect: Rect,
        vp: &ViewportTransform,
        work_epsg: u32,
        sources: Vec<LabelSource>,
        runner: &Runner,
        paper_zoom: f32,
        slot_kind: RefSlot,
        rest_decision: RestDecision,
        label_view_override: Option<ViewBox>,
        quantize_fonts: bool,
    ) {
        let slot = &mut self.slots[slot_kind.index()];
        if sources.is_empty() {
            (slot.placed, slot.placed_for, slot.asking) = (Vec::new(), None, None);
            return;
        }
        // Never draw or accept stale labels from a different work CRS (e.g. EPSG:5187 -> EPSG:5186 switch).
        if slot.placed_for.as_ref().is_some_and(|prev| prev.work_epsg != work_epsg) {
            slot.placed.clear();
            slot.placed_for = None;
        }
        if slot.asking.as_ref().is_some_and(|(asked, _)| asked.work_epsg != work_epsg) {
            slot.asking = None;
        }
        let view = label_view_override.unwrap_or_else(|| engine_view(rect, vp, paper_zoom));
        let wanted = Asked { work_epsg, sources, view };
        // Twice at most: with work that runs at once the answer is there in the same frame.
        for _ in 0..2 {
            if let Some((asked, answer)) = &slot.asking {
                match answer.try_recv() {
                    Ok(placed) => {
                        if asked.work_epsg == work_epsg {
                            (slot.placed, slot.placed_for) = (placed, Some(asked.clone()));
                        }
                        slot.asking = None;
                    }
                    Err(TryRecvError::Disconnected) => slot.asking = None,
                    Err(TryRecvError::Empty) => break,
                }
            }
            if slot.placed_for.as_ref() == Some(&wanted) || slot.asking.is_some() {
                break;
            }
            // Defer mid-pan/zoom re-placement when we already have placed labels for the same CRS
            // and source layers so labels glide smoothly instead of blinking on every drag pixel.
            let has_same_sources = slot
                .placed_for
                .as_ref()
                .is_some_and(|prev| prev.work_epsg == work_epsg && prev.sources == wanted.sources);
            match rest_decision {
                RestDecision::Dragging if has_same_sources => break,
                RestDecision::Waiting(rem) if has_same_sources => {
                    ctx.request_repaint_after(rem);
                    break;
                }
                _ => {}
            }
            let (send, answer) = channel();
            let (engine, asked, wake) = (Arc::clone(&self.engine), wanted.clone(), ctx.clone());
            runner(Box::new(move || {
                // What the engine cannot read or place is written nowhere: the shapes are still drawn.
                let placed = engine.lock().ok().and_then(|mut engine| engine.place(asked.work_epsg, &asked.sources, &asked.view).ok()).unwrap_or_default();
                let _ = send.send(placed);
                wake.request_repaint();
            }));
            slot.asking = Some((wanted.clone(), answer));
        }

        let bold_family = FontFamily::Name(LABEL_FONT_FAMILY.into());
        let has_bold = ctx.fonts(|f| f.families().contains(&bold_family));
        let edge = |c: [u8; 4]| {
            let [r, g, b, a] = qt_premultiplied(c);
            Color32::from_rgba_premultiplied(r, g, b, a)
        };
        let mut draws = Vec::with_capacity(slot.placed.len());
        for label in &slot.placed {
            let family = if label.bold && has_bold { bold_family.clone() } else { FontFamily::Proportional };
            let [r, g, b, a] = label.ink;
            let ink = Color32::from_rgba_unmultiplied(r, g, b, a);
            let raw_px = label.size_pt * paper_zoom;
            let font_px = if quantize_fonts { quantize_screen_font_px(raw_px) } else { raw_px };
            let galley = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(label.text.clone(), FontId::new(font_px, family), ink));
            let origin = w2s(rect, vp, label.at) - galley.rect.size() * 0.5;
            let (halo_col, halo_w) = label.halo.map_or((Color32::TRANSPARENT, 0.0), |(c, width)| (edge(c), width * paper_zoom));
            let bounds = Rect::from_min_size(origin, galley.rect.size());
            if !rect.expand(halo_w.max(2.0)).intersects(bounds) {
                continue;
            }
            draws.push((galley, origin, ink, halo_col, halo_w));
        }
        if draws.is_empty() {
            return;
        }
        // Smooth edge clipping + 2-pass multi-halo rendering (all halos first, then all body text).
        let clipped = p.with_clip_rect(rect);
        for (galley, origin, _, halo_col, halo_w) in &draws {
            if *halo_w > 0.0 && halo_col.a() > 0 {
                let d = *halo_w * 0.707_106_77;
                for off in [
                    egui::vec2(*halo_w, 0.0), egui::vec2(-*halo_w, 0.0),
                    egui::vec2(0.0, *halo_w), egui::vec2(0.0, -*halo_w),
                    egui::vec2(d, d), egui::vec2(d, -d), egui::vec2(-d, d), egui::vec2(-d, -d),
                ] {
                    clipped.add(egui::Shape::Text(
                        egui::epaint::TextShape::new(*origin + off, Arc::clone(galley), *halo_col)
                            .with_override_text_color(*halo_col),
                    ));
                }
            }
        }
        for (galley, origin, ink, _, _) in draws {
            clipped.add(egui::Shape::Text(
                egui::epaint::TextShape::new(origin, galley, ink).with_override_text_color(ink),
            ));
        }
    }
}
