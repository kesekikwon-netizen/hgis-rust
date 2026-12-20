//! The handles of the selected shape on the map (C++ `KaVertexEditTool` markers and the vertex part of
//! `KaFeatureSelectTool`): a box on every vertex, the clicked one red; a held handle moves its vertex.
//! Right-click menus are handled by CM3 (`select_context_menu.rs`).

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use strata_canvas2d::map_tools::MapToolKind;

use super::gui_tab_map_geom::{s2w, w2s};
use crate::app_state::StrataAppState;

/// `KaEditTolerance.h`: a handle is grabbed within 10 screen points and a press that moves no further than
/// 4 points is a click.
const GRAB_PX: f64 = 10.0;
const CLICK_SLOP_PX: f32 = 4.0;

/// A handle held with the mouse: its vertex, where the press was, and where the vertex is now (work CRS)
/// once the pointer left the place of the press.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HeldVertex {
    index: usize,
    pressed_at: [f32; 2],
    to: Option<[f64; 2]>,
}

impl StrataAppState {
    /// The pointer on the handles while 「도형선택」 is on. `true` while a handle is held and in the frame it
    /// is let go: the map does not pan then, and the click is not a new selection.
    pub(crate) fn handle_vertex_handles(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) -> bool {
        if self.active_tool != MapToolKind::Select || self.modal_window_open() || self.modals.active.is_some() || self.vertex_target().is_none() {
            (self.home_map.held_vertex, self.home_map.active_vertex) = (None, None);
            return false;
        }
        let (pressed, down, at, focused, escape) = ui.input(|i| {
            (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos(), i.focused, i.key_pressed(egui::Key::Escape))
        });
        let on_map = |at: Pos2| s2w(rect, &self.home_map.viewport, at);
        if focused && !escape {
            if let (true, true, Some(at)) = (pressed, response.is_pointer_button_down_on(), at) {
                if let Some(index) = self.vertex_at(on_map(at), GRAB_PX) {
                    self.home_map.held_vertex = Some(HeldVertex { index, pressed_at: [at.x, at.y], to: None });
                    self.home_map.active_vertex = Some(index);
                }
            }
        }
        let Some(mut held) = self.home_map.held_vertex.take() else { return false };
        // PERF-15(1): cancel in-flight vertex drag on focus loss (Alt+Tab) or Escape without committing.
        if !focused || escape {
            return true;
        }
        if let Some(at) = at {
            let far = (at.x - held.pressed_at[0]).abs() + (at.y - held.pressed_at[1]).abs() > CLICK_SLOP_PX;
            if far || held.to.is_some() {
                held.to = Some(on_map(at));
            }
        }
        if down {
            self.home_map.held_vertex = Some(held);
        } else if let Some(to) = held.to {
            self.move_vertex_to(held.index, to);
        } else {
            self.pick_vertex(held.index);
        }
        true
    }

    /// The handles: a white box with a blue edge on every vertex, the clicked one red and larger; while a
    /// handle is held, the shape as it will be.
    pub(crate) fn paint_vertex_handles(&self, p: &egui::Painter, rect: Rect) {
        if self.active_tool != MapToolKind::Select {
            return;
        }
        let Some(target) = self.vertex_target() else { return };
        let (view, blue) = (&self.home_map.viewport, Color32::from_rgb(30, 103, 198));
        let mut points = self.vertex_points_on_map(&target);
        if let Some(HeldVertex { index, to: Some(to), .. }) = self.home_map.held_vertex {
            let twin = crate::app_state::vertex_edit_geom::ring_closing_vertex(&target.parts, index);
            for moved in std::iter::once(index).chain(twin) {
                if let Some(point) = points.get_mut(moved) {
                    *point = to;
                }
            }
            // The sides at the held vertex, as they will run.
            for side in [index.checked_sub(1), Some(index + 1), twin.and_then(|t| t.checked_sub(1)), twin.map(|t| t + 1)].into_iter().flatten() {
                if let (Some(a), Some(b)) = (points.get(index), points.get(side)) {
                    p.line_segment([w2s(rect, view, *a), w2s(rect, view, *b)], Stroke::new(2.0, blue.gamma_multiply(0.8)));
                }
            }
        }
        for (index, point) in points.iter().enumerate() {
            let (side, edge, fill) = if self.home_map.active_vertex == Some(index) {
                (16.0, Color32::from_rgb(220, 38, 38), Color32::from_rgb(254, 226, 226))
            } else {
                (14.0, blue, Color32::WHITE)
            };
            let handle = Rect::from_center_size(w2s(rect, view, *point), Vec2::splat(side));
            p.rect_filled(handle, 0.0, fill);
            p.rect_stroke(handle, 0.0, Stroke::new(2.0, edge), egui::StrokeKind::Middle);
        }
    }
}

#[cfg(test)]
#[path = "gui_tab_map_vertex_tests.rs"]
mod tests;
