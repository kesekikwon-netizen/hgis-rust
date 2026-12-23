//! 면 그리기 도구의 지도 입력·그리던 선 — C++ `KaCaptureMapTool` 누름(KaCaptureMapTool.cpp:260-298, 우클릭은
//! 누를 때 마침)·더블클릭(:305-314)·고무줄(:192-226, QgsRubberBand 굵기 3, 파랑 30,103,198, 채움 알파 80,
//! 둘째 선 흰색 알파 200). 그리는 동안 왼쪽 끌기는 지도를 옮기지 않는다(QGIS 그리기 도구) — 가운데 끌기로 옮긴다.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use strata_canvas2d::map_tools::MapToolKind;

use crate::app_state::StrataAppState;

use super::gui_tab_map_geom::{s2w, w2s};
use super::gui_tab_map_survey::fill_mesh;

/// 앞·마지막 왼쪽 누름 자리(화면).
type Presses = (Option<Pos2>, Option<Pos2>);

impl StrataAppState {
    // Route canvas presses and double-clicks to polygon, line, and point capture
    // (target/cpp-ref/src/app/KaCaptureMapTool.cpp:260-314).
    pub(crate) fn handle_polygon_capture_input(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) -> bool {
        if crate::trench_place::origin::handle_origin_click(self, response, rect) {
            return true;
        }
        if !self.capture_active()
            || !self.map_rendering_enabled
            || self.modals.active.is_some()
            || self.modal_window_open()
        {
            return false;
        }
        let presses_id = response.id.with("ka_capture_presses");
        if response.hovered() {
            let (left, right, pos) = ui.input(|i| {
                (
                    i.pointer.button_pressed(egui::PointerButton::Primary),
                    i.pointer.button_pressed(egui::PointerButton::Secondary),
                    i.pointer.interact_pos(),
                )
            });
            if let Some(pos) = pos {
                if right {
                    self.sketch_finish();
                } else if left {
                    ui.data_mut(|d| {
                        let (_, last) = d.get_temp::<Presses>(presses_id).unwrap_or_default();
                        d.insert_temp(presses_id, (last, Some(pos)));
                    });
                    let snapped = self.resolve_map_snap_point(s2w(rect, &self.home_map.viewport, pos));
                    let mupp = self.home_map.viewport.meters_per_pixel;
                    if self.draw_sketch.easy_draw
                        && self.active_tool != MapToolKind::PlacePoint
                        && !self.draw_sketch.points.is_empty()
                        && self.draw_sketch.index_of_vertex(snapped, mupp).is_some()
                    {
                        self.draw_sketch.easy_press_left(snapped, mupp);
                    } else {
                        self.draw_sketch.clear_dwell();
                        self.sketch_press(snapped);
                    }
                }
            }
            // target/cpp-ref/src/app/KaCaptureMapTool.cpp:323-362: easy-draw hover auto-adds
            // vertex snaps immediately and dwells 700 ms on edge snaps.
            if self.draw_sketch.easy_draw
                && self.active_tool != MapToolKind::PlacePoint
                && !self.draw_sketch.points.is_empty()
            {
                let (snapped_pt, on_vertex) = match self.home_map.snap_hit {
                    Some(hit) => (
                        Some(hit.point),
                        matches!(
                            hit.kind,
                            super::map_snap::MapSnapKind::Vertex
                                | super::map_snap::MapSnapKind::Intersection
                        ),
                    ),
                    None => (None, false),
                };
                let now_s = ui.input(|i| i.time);
                let mupp = self.home_map.viewport.meters_per_pixel;
                let (_, repaint_after) = self.draw_sketch.easy_hover(snapped_pt, on_vertex, now_s, mupp);
                if let Some(secs) = repaint_after {
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(secs));
                }
            }
        } else if self.draw_sketch.dwell_point.is_some() {
            self.draw_sketch.clear_dwell();
        }
        // Ignore double-click in Mode::Point (target/cpp-ref/src/app/KaCaptureMapTool.cpp:306); Qt counts double-clicks within 4 px.
        if self.active_tool != MapToolKind::PlacePoint && response.double_clicked() {
            let (prev, last) = ui.data(|d| d.get_temp::<Presses>(presses_id).unwrap_or_default());
            let same_spot = matches!((prev, last), (Some(a), Some(b)) if a.distance(b) <= 4.0);
            if let (true, Some(pos)) = (same_spot, response.interact_pointer_pos()) {
                let snapped = self.resolve_map_snap_point(s2w(rect, &self.home_map.viewport, pos));
                self.sketch_double_click(snapped);
            }
        }
        true
    }

    // Paint capture rubberband and snap hit marker (target/cpp-ref/src/app/KaCaptureMapTool.cpp:120-217).
    pub(crate) fn paint_polygon_sketch(&self, p: &egui::Painter, rect: Rect, cursor: Option<Pos2>) {
        if !self.capture_active() {
            return;
        }
        let vp = &self.home_map.viewport;
        if !self.draw_sketch.points.is_empty() {
            let mut pts: Vec<Pos2> = self.draw_sketch.points.iter().map(|xy| w2s(rect, vp, *xy)).collect();
            if let Some(c) = cursor.filter(|c| rect.contains(*c)) {
                let tip = self.home_map.snap_hit.map_or(c, |h| w2s(rect, vp, h.point));
                pts.push(tip);
            }
            let closed = self.polygon_capture_active() && pts.len() >= 3;
            if closed {
                p.add(fill_mesh(std::slice::from_ref(&pts), Color32::from_rgba_unmultiplied(30, 103, 198, 80)));
            }
            for (width, color) in [(5.0, Color32::from_rgba_unmultiplied(255, 255, 255, 200)), (3.0, Color32::from_rgb(30, 103, 198))] {
                let stroke = Stroke::new(width, color);
                p.add(if closed {
                    super::beveled_stroke::beveled_closed_line(&pts, stroke)
                } else {
                    egui::Shape::line(pts.clone(), stroke)
                });
            }
        }
        self.paint_map_snap_marker(p, rect);
    }
}

impl StrataAppState {
    /// 고른 조사 도형 — QGIS 선택 색(255,235,59, 알파 45, MainWindowChrome.cpp setSelectionColor)으로 면은 채움만, 선·점은 그 색.
    /// Every selected shape (with Shift several).
    pub(crate) fn paint_selected_shape(&self, p: &egui::Painter, rect: Rect) {
        for (table, fid) in self.all_selected() {
            self.paint_one_selected_shape(p, rect, &table, fid);
        }
    }

    fn paint_one_selected_shape(&self, p: &egui::Painter, rect: Rect, table: &str, fid: i64) {
        use crate::survey_paint_layers::{
            cache::{fill_shape_from_projected, project_triangulation},
            PaintPart,
        };
        let sel = Color32::from_rgba_unmultiplied(255, 235, 59, 45);
        let vp = &self.home_map.viewport;
        let to = |pts: &[[f64; 2]]| pts.iter().map(|xy| w2s(rect, vp, *xy)).collect::<Vec<Pos2>>();
        if table == crate::ref_vector::cadastral::CADASTRAL_KEY && !self.survey_tables.iter().any(|t| t.table == table) {
            if let Some(rings) = self.cadastral_parcel_rings(fid) {
                let screen: Vec<Vec<Pos2>> = rings.iter().map(|r| to(r)).collect();
                p.add(fill_mesh(&screen, sel));
            }
            return;
        }
        // Reuse pre-reprojected & pre-triangulated survey paint cache (0 WKT/PROJ/Earcut per frame).
        let cached = super::gui_tab_map_survey::cached_layers(
            p.ctx(),
            &self.survey_tables,
            self.work_crs.into(),
            &self.home_map.real_survey.label_views,
        );
        let Some(layer) = cached.1.iter().find(|l| l.table == table) else { return };
        let Some(f) = layer.features.iter().find(|f| f.fid == fid) else { return };
        for (idx, part) in f.parts.iter().enumerate() {
            match part {
                PaintPart::Polygon(rings) => {
                    if let Some(tri) = f.part_tris.get(idx).and_then(Option::as_ref) {
                        let verts = project_triangulation(rect, vp, tri);
                        p.add(fill_shape_from_projected(&verts, &tri.indices, sel));
                    } else {
                        let screen: Vec<Vec<Pos2>> = rings.iter().map(|r| to(r)).collect();
                        p.add(fill_mesh(&screen, sel));
                    }
                }
                PaintPart::Line(l) => {
                    p.add(egui::Shape::line(to(l), Stroke::new(3.0, sel)));
                }
                PaintPart::Point(xy) => {
                    p.circle_filled(w2s(rect, vp, *xy), 5.0, sel);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "gui_tab_map_capture_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "gui_tab_map_capture_line_tests.rs"]
mod line_tests;
#[cfg(test)]
#[path = "gui_tab_map_capture_point_tests.rs"]
mod point_tests;
