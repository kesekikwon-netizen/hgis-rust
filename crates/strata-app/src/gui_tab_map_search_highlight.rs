//! Cached main-map search highlight painter (`gui_tab_map_canvas.rs`).
//! Projects `EPSG:4326 -> work_crs` via PROJ and runs Earcut ONCE per `(rev, work_epsg)`
//! (zero PROJ and zero Earcut per frame during pan/zoom).
//! - Parcels: translucent gold fill + bold outline + pin + dismissible badge.
//! - Non-parcel point hits (road/POI/point): pin + dismissible badge.
//! - Admin boundaries (`!is_parcel && !polygons_wgs84.is_empty()`): outline-only halo + top pill.

use std::cell::RefCell;

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Shape, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::survey_paint_layers::cache::{
    fill_shape_from_projected, project_triangulation, triangulate_local, CachedTriangulation,
};
use crate::tabs_home_map::SearchHighlight;

use super::gui_tab_map_geom::w2s;

struct CachedSearchGeom {
    key: (u64, u32),
    center_w: [f64; 2],
    rings_w: Vec<Vec<[f64; 2]>>,
    parcel_tri: Option<CachedTriangulation>,
}

thread_local! {
    static SEARCH_HL_CACHE: RefCell<Option<CachedSearchGeom>> = const { RefCell::new(None) };
    static SEARCH_HL_BADGE_RECTS: RefCell<Option<(Rect, Rect)>> = const { RefCell::new(None) };
}

fn build_cached_geom(hl: &SearchHighlight, work_epsg: u32) -> Option<CachedSearchGeom> {
    let xf = strata_engine::Transformer::new(4326, work_epsg).ok()?;
    let center_w = xf.transform([hl.lon, hl.lat]).ok()?;
    if !center_w[0].is_finite() || !center_w[1].is_finite() {
        return None;
    }
    let proj_ring = |r: &[[f64; 2]]| -> Vec<[f64; 2]> {
        r.iter()
            .filter_map(|&[lon, lat]| xf.transform([lon, lat]).ok())
            .filter(|xy| xy[0].is_finite() && xy[1].is_finite())
            .collect()
    };
    let mut rings_w = Vec::new();
    let mut parcel_tri = None;
    if hl.ring_wgs84.len() >= 3 {
        let rw = proj_ring(&hl.ring_wgs84);
        if rw.len() >= 3 {
            if hl.is_parcel {
                parcel_tri = triangulate_local(std::slice::from_ref(&rw));
            }
            rings_w.push(rw);
        }
    }
    for poly in &hl.polygons_wgs84 {
        for ring in poly {
            if ring.len() >= 3 {
                let rw = proj_ring(ring);
                if rw.len() >= 3 {
                    rings_w.push(rw);
                }
            }
        }
    }
    Some(CachedSearchGeom { key: (hl.rev, work_epsg), center_w, rings_w, parcel_tri })
}

fn paint_badge(p: &egui::Painter, box_r: Rect, close_r: Rect, title: &str, gold: Color32, close_hovered: bool) {
    let font = FontId::proportional(11.5);
    p.rect_filled(box_r, 4.0, Color32::from_rgba_unmultiplied(24, 24, 24, 220));
    p.rect_stroke(box_r, 4.0, Stroke::new(1.0, gold), egui::StrokeKind::Inside);
    let galley = p.layout_no_wrap(title.to_owned(), font, Color32::WHITE);
    p.galley(
        Pos2::new(box_r.left() + 8.0, box_r.center().y - galley.size().y * 0.5),
        galley,
        Color32::WHITE,
    );
    let x_col = if close_hovered { ui_colors::gold_bright() } else { Color32::from_rgb(200, 200, 205) };
    p.text(close_r.center(), egui::Align2::CENTER_CENTER, "×", FontId::proportional(12.0), x_col);
}

impl StrataAppState {
    /// Claims pointer ownership over the search-highlight dismissible badge BEFORE canvas
    /// Draw/Select/Pan tools run (prevents click/drag bleed onto the map).
    pub(super) fn handle_search_highlight_pointer(&mut self, ui: &mut egui::Ui, map_rect: Rect) -> bool {
        if self.home_map.search_highlight.is_none() {
            SEARCH_HL_BADGE_RECTS.with(|r| *r.borrow_mut() = None);
            return false;
        }
        let Some((box_r, close_r)) = SEARCH_HL_BADGE_RECTS.with(|r| *r.borrow()) else {
            return false;
        };
        if !map_rect.intersects(box_r) {
            return false;
        }
        let box_resp = ui.interact(box_r, egui::Id::unique("ka_search_hl_badge"), egui::Sense::click_and_drag());
        let close_resp = ui
            .interact(close_r, egui::Id::unique("ka_search_hl_dismiss"), egui::Sense::click_and_drag())
            .on_hover_text("표시 지우기 (Esc)");
        if close_resp.clicked() {
            self.home_map.search_highlight = None;
            SEARCH_HL_BADGE_RECTS.with(|r| *r.borrow_mut() = None);
            return true;
        }
        let over = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos())).is_some_and(|pos| box_r.contains(pos));
        over || box_resp.hovered() || box_resp.is_pointer_button_down_on() || close_resp.hovered() || close_resp.is_pointer_button_down_on()
    }

    /// Paints cached parcel fill/outline/pin, point pin, or admin boundary outline-only highlight.
    pub(super) fn paint_search_highlight(&self, ui: &egui::Ui, p: &egui::Painter, rect: Rect) {
        let Some(hl) = self.home_map.search_highlight.as_ref() else {
            SEARCH_HL_BADGE_RECTS.with(|r| *r.borrow_mut() = None);
            return;
        };
        let work_epsg = self.work_crs.epsg_code();
        let cache_key = (hl.rev, work_epsg);
        let gold = ui_colors::gold_solid();
        let bright = ui_colors::gold_bright();
        let vp = &self.home_map.viewport;
        let is_admin_outline = !hl.is_parcel && !hl.polygons_wgs84.is_empty();
        let pointer = ui.input(|i| i.pointer.hover_pos());

        SEARCH_HL_CACHE.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.as_ref().is_none_or(|c| c.key != cache_key) {
                *slot = build_cached_geom(hl, work_epsg);
            }
            let Some(geom) = slot.as_ref() else {
                SEARCH_HL_BADGE_RECTS.with(|r| *r.borrow_mut() = None);
                return;
            };

            let mut next_rects = None;
            if is_admin_outline {
                // Admin boundary: soft halo + crisp outline ONLY (never obscures satellite imagery).
                let halo = gold.gamma_multiply_u8(76);
                for ring in &geom.rings_w {
                    let mut pts: Vec<Pos2> = ring.iter().map(|&xy| w2s(rect, vp, xy)).collect();
                    if pts.first() == pts.last() && pts.len() > 3 {
                        pts.pop();
                    }
                    if pts.len() >= 3 {
                        p.add(Shape::closed_line(pts.clone(), Stroke::new(5.0, halo)));
                        p.add(Shape::closed_line(pts, Stroke::new(2.0, bright)));
                    }
                }
                let galley = p.layout_no_wrap(hl.title.clone(), FontId::proportional(11.5), Color32::WHITE);
                let box_sz = Vec2::new((galley.size().x + 30.0).min((rect.width() - 12.0).max(80.0)), galley.size().y + 6.0);
                let x = (rect.center().x - box_sz.x * 0.5).clamp(rect.left() + 6.0, (rect.right() - box_sz.x - 6.0).max(rect.left() + 6.0));
                let box_r = Rect::from_min_size(Pos2::new(x, rect.top() + 10.0), box_sz);
                let close_r = Rect::from_min_size(Pos2::new(box_r.right() - 20.0, box_r.top() + 2.0), Vec2::new(18.0, box_r.height() - 4.0));
                paint_badge(p, box_r, close_r, &hl.title, bright, pointer.is_some_and(|pt| close_r.contains(pt)));
                next_rects = Some((box_r, close_r));
            } else {
                // Parcel polygon (when present) + crisp pin + pin-anchored dismissible badge.
                if let Some(ref tri) = geom.parcel_tri {
                    let screen_verts = project_triangulation(rect, vp, tri);
                    let fill = gold.gamma_multiply_u8(62);
                    p.add(fill_shape_from_projected(&screen_verts, &tri.indices, fill));
                }
                for ring in &geom.rings_w {
                    let mut pts: Vec<Pos2> = ring.iter().map(|&xy| w2s(rect, vp, xy)).collect();
                    if pts.first() == pts.last() && pts.len() > 3 {
                        pts.pop();
                    }
                    if pts.len() >= 3 {
                        p.add(Shape::closed_line(pts, Stroke::new(2.5, bright)));
                    }
                }
                let sp = w2s(rect, vp, geom.center_w);
                if rect.expand(24.0).contains(sp) {
                    p.circle(sp, 6.0, gold, Stroke::new(2.0, Color32::WHITE));
                    let galley = p.layout_no_wrap(hl.title.clone(), FontId::proportional(11.5), Color32::WHITE);
                    let box_sz = Vec2::new((galley.size().x + 30.0).min((rect.width() - 12.0).max(80.0)), galley.size().y + 6.0);
                    let x = (sp.x - box_sz.x * 0.5).clamp(rect.left() + 6.0, (rect.right() - box_sz.x - 6.0).max(rect.left() + 6.0));
                    let y = (sp.y - box_sz.y - 12.0).max(rect.top() + 8.0);
                    let box_r = Rect::from_min_size(Pos2::new(x, y), box_sz);
                    let close_r = Rect::from_min_size(Pos2::new(box_r.right() - 20.0, box_r.top() + 2.0), Vec2::new(18.0, box_r.height() - 4.0));
                    paint_badge(p, box_r, close_r, &hl.title, bright, pointer.is_some_and(|pt| close_r.contains(pt)));
                    next_rects = Some((box_r, close_r));
                }
            }
            SEARCH_HL_BADGE_RECTS.with(|r| *r.borrow_mut() = next_rects);
        });
    }
}
