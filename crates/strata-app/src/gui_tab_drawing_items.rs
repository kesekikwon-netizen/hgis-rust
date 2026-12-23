//! The items of a sheet under the mouse: drag placement, unbounded legend corner resize
//! (strictly decoupled from text/badge font size), and individual legend-row `×` click-to-delete.

use eframe::egui::{self, emath::TSTransform, layers::ShapeIdx, Pos2, Rect, Vec2};

use super::gui_tab_drawing_frame::{mm_to_rect, SheetFrame};
use super::gui_tab_drawing_items_overlay::{kept_on_paper, SheetItemInteraction};
use super::gui_tab_drawing_legend::legend_row_delete_rect;
use crate::app_state::StrataAppState;
use crate::tab_drawing::SheetItem;

/// How many shapes the sheet has painted so far: the start of an item.
pub(crate) fn sheet_shapes(f: &SheetFrame) -> ShapeIdx {
    f.sheet_p.ctx().graphics_mut(|layers| layers.entry(f.sheet_p.layer_id()).next_idx())
}

impl StrataAppState {
    pub(crate) fn place_sheet_item(&mut self, f: &SheetFrame, item: SheetItem, start: ShapeIdx, placed: Rect) {
        if !self.sheet_item_on(item) {
            f.sheet_p.ctx().graphics_mut(|layers| {
                let shapes = layers.entry(f.sheet_p.layer_id());
                for index in start.0..shapes.next_idx().0 {
                    shapes.reset_shape(ShapeIdx(index));
                }
            });
            return;
        }
        let moved = self.sheet_item_offset(item, placed, f);
        if moved != Vec2::ZERO {
            let clip = f.sheet_p.clip_rect();
            f.sheet_p.ctx().graphics_mut(|layers| {
                let shapes = layers.entry(f.sheet_p.layer_id());
                let end = shapes.next_idx();
                shapes.transform_range(start, end, TSTransform::from_translation(moved));
                // Reset translated clip rects back to `f.sheet_p.clip_rect()` so moved items
                // stay visible when their unmoved base pans off-screen and never bleed past the desk.
                for index in start.0..end.0 {
                    shapes.mutate_shape(ShapeIdx(index), |shape| shape.clip_rect = clip);
                }
            });
        }
        self.record_sheet_item_rect(f, item, placed, moved);
    }

    /// Hides one legend row by stable ID, pushes Undo, and updates status.
    pub(crate) fn hide_legend_row(&mut self, row_id: String) {
        if self.drawing.hidden_legend_rows.insert(row_id.clone()) {
            self.push_hide_legend_row_undo(row_id);
            self.drawing.mark_user_composed();
            self.show_status_message("범례 항목 1줄을 숨겼습니다. Ctrl+Z로 되돌릴 수 있습니다.");
        }
    }

    /// Pass 1 input handler: projects pure-mm base rects into current-frame screen coordinates
    /// (0-frame lag on pan/zoom), processes legend-row `×` delete, selection, body drag, and
    /// unbounded corner resize WITHOUT painting overlays (overlays paint in Pass 2 on top).
    pub(crate) fn handle_sheet_item_interactions(
        &mut self,
        ui: &egui::Ui,
        paper: Rect,
        px_per_mm: f32,
        interact_clip: Rect,
    ) -> SheetItemInteraction {
        self.drawing.canvas_legend_drag_active = false;
        let mut interaction = SheetItemInteraction::default();
        if ui.input(|i| !i.pointer.primary_down() || !i.focused) || self.drawing.sheet_middle_panning {
            self.finish_sheet_item_drag();
        }
        if self.drawing.map_adjust_active
            || self.drawing.coord_callout_mode
            || self.drawing.rail_pointer_owns
            || self.drawing.context_menu_pos.is_some()
            || self.drawing.sheet_middle_panning
            || !px_per_mm.is_finite()
            || px_per_mm <= 0.0
        {
            return interaction;
        }

        let painted: Vec<(SheetItem, Rect, Vec2)> = if !self.drawing.item_base_mm.is_empty() {
            self.drawing
                .item_base_mm
                .iter()
                .filter(|(it, _)| self.sheet_item_on(*it))
                .map(|&(it, base_mm)| {
                    let placed = mm_to_rect(paper, px_per_mm, base_mm);
                    let moved = self.sheet_item_offset_for(it, placed, paper, px_per_mm);
                    (it, placed, moved)
                })
                .collect()
        } else {
            self.drawing.item_rects.clone()
        };
        let leg_now_opt = painted
            .iter()
            .find(|(it, ..)| *it == SheetItem::Legend)
            .map(|(_, placed, moved)| placed.translate(*moved));
        let row_rects: Vec<(String, Rect)> = if let Some(leg_now) = leg_now_opt {
            if !self.drawing.legend_row_rects_mm.is_empty() {
                self.drawing
                    .legend_row_rects_mm
                    .iter()
                    .map(|(id, r_mm)| {
                        let r = Rect::from_min_size(
                            Pos2::new(
                                leg_now.left() + r_mm.x_mm as f32 * px_per_mm,
                                leg_now.top() + r_mm.y_mm as f32 * px_per_mm,
                            ),
                            Vec2::new(r_mm.width_mm as f32 * px_per_mm, r_mm.height_mm as f32 * px_per_mm),
                        );
                        (id.clone(), r)
                    })
                    .collect()
            } else {
                self.drawing.legend_row_rects.clone()
            }
        } else {
            Vec::new()
        };

        // Handle right-edge `×` click on a legend row BEFORE legend drag can consume the press.
        // Match row containment first (then nearest row center) so compact 6pt rows never delete `k - 1`.
        let pick_legend_delete_row = |at: Pos2, leg_now: Rect| -> Option<String> {
            row_rects
                .iter()
                .filter_map(|(row_id, rr)| {
                    let btn = legend_row_delete_rect(*rr, leg_now)?;
                    let x_hit = at.x >= btn.left() - 2.0 && at.x <= btn.right() + 2.0;
                    let y_hit = rr.contains(at) || btn.expand(2.0).contains(at);
                    (x_hit && y_hit).then(|| (row_id, rr.contains(at), (at.y - rr.center().y).abs()))
                })
                .min_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.total_cmp(&b.2)))
                .map(|(id, _, _)| id.clone())
        };
        let mut legend_delete_press = false;
        if let Some(leg_now) = leg_now_opt {
            let hover_pos = ui.input(|i| i.pointer.hover_pos());
            if let Some(hp) = hover_pos.filter(|p| interact_clip.contains(*p)) {
                if pick_legend_delete_row(hp, leg_now).is_some() {
                    interaction.hovered_legend_delete = true;
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
            let press_pos = ui.input(|i| i.pointer.press_origin().filter(|_| i.pointer.primary_down()));
            if let Some(at) = press_pos.filter(|p| interact_clip.contains(*p)) {
                legend_delete_press = pick_legend_delete_row(at, leg_now).is_some();
            }
            let clicked_pos = ui.input(|i| i.pointer.primary_clicked().then(|| i.pointer.interact_pos()).flatten());
            if let Some(at) = clicked_pos.filter(|p| interact_clip.contains(*p)) {
                if let Some(row_id) = pick_legend_delete_row(at, leg_now) {
                    self.hide_legend_row(row_id);
                    return interaction;
                }
            }
        }

        let pressed: Option<Pos2> = ui.input(|i| i.pointer.press_origin().filter(|_| i.pointer.primary_pressed()));
        if pressed.is_some_and(|at| {
            interact_clip.contains(at)
                && paper.contains(at)
                && !painted.iter().any(|(item, placed, moved)| {
                    let rect = placed.translate(*moved);
                    if self.drawing.selected_item == Some(*item) {
                        rect.expand(10.0).contains(at)
                    } else {
                        rect.contains(at)
                    }
                })
        }) {
            self.drawing.selected_item = None;
        }
        for (item, placed, moved) in painted {
            let now = placed.translate(moved);
            let hit_now = now.intersect(interact_clip);
            let item_id = ui.scope_id().with(("sheet_item", item));
            let dragging_item = ui.ctx().is_being_dragged(item_id);
            let handle_active = item == SheetItem::Legend
                && self.drawing.selected_item == Some(item)
                && (0..4).any(|i| ui.ctx().is_being_dragged(ui.scope_id().with(("legend_resize", i))));
            let skip_body = (!dragging_item && !hit_now.is_positive())
                || (item == SheetItem::Legend && (legend_delete_press || handle_active));
            if !skip_body {
                let interact_r = if hit_now.is_positive() { hit_now } else { now };
                let response = ui.interact(interact_r, item_id, egui::Sense::drag());
                if response.drag_started() {
                    self.drawing.selected_item = Some(item);
                }
                if response.hovered() || response.dragged() {
                    interaction.hovered_item = Some(item);
                    if !interaction.hovered_legend_delete {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
                    }
                }
                if response.dragged_by(egui::PointerButton::Primary) {
                    if item == SheetItem::Legend {
                        self.drawing.canvas_legend_drag_active = true;
                    }
                    let wanted = moved + response.drag_delta();
                    let kept = if item == SheetItem::Legend {
                        wanted
                    } else {
                        kept_on_paper(wanted, placed, paper)
                    };
                    if kept != moved && kept.x.is_finite() && kept.y.is_finite() {
                        self.begin_sheet_item_drag(item);
                        let mm = kept / px_per_mm;
                        self.drawing.item_offsets_mm.insert(item, [mm.x, mm.y]);
                    }
                }
            }
            // Register resize handles AFTER the body interaction so handles win hit-testing
            // on the inner 3px overlap strip even when a legend corner sits flush with `interact_clip`.
            if item == SheetItem::Legend && self.drawing.selected_item == Some(item) {
                let (h_hover, h_drag) = self.resize_legend_handles(ui, now, paper, px_per_mm, interact_clip);
                interaction.hovered_resize_handle |= h_hover;
                self.drawing.canvas_legend_drag_active |= h_drag;
            }
        }
        interaction
    }

    // Four independent corner drags with NO upper size cap and NO text/badge font coupling.
    fn resize_legend_handles(
        &mut self,
        ui: &egui::Ui,
        now: Rect,
        paper: Rect,
        px_per_mm: f32,
        interact_clip: Rect,
    ) -> (bool, bool) {
        let mut hovered_or_dragged = false;
        let mut active_drag = false;
        let base_anchor = Pos2::new(
            paper.left() + self.drawing.sheet.legend_rect.x_mm as f32 * px_per_mm,
            paper.top() + self.drawing.sheet.legend_rect.y_mm as f32 * px_per_mm,
        );
        for (index, corner) in [now.left_top(), now.right_top(), now.left_bottom(), now.right_bottom()].into_iter().enumerate() {
            let sign = Vec2::new(if index % 2 == 0 { -1.0 } else { 1.0 }, if index < 2 { -1.0 } else { 1.0 });
            let handle_id = ui.scope_id().with(("legend_resize", index));
            let raw_handle = Rect::from_center_size(corner + sign * 3.0, Vec2::splat(12.0));
            let handle_rect = raw_handle.intersect(interact_clip);
            let dragging_this = ui.ctx().is_being_dragged(handle_id);
            if !dragging_this && !handle_rect.is_positive() {
                continue;
            }
            let interact_r = if handle_rect.is_positive() { handle_rect } else { raw_handle };
            let response = ui.interact(interact_r, handle_id, egui::Sense::drag());
            if response.hovered() || response.dragged() {
                hovered_or_dragged = true;
                ui.ctx().set_cursor_icon(if index == 0 || index == 3 { egui::CursorIcon::ResizeNwSe } else { egui::CursorIcon::ResizeNeSw });
            }
            if response.dragged_by(egui::PointerButton::Primary) {
                active_drag = true;
                let delta = response.drag_delta();
                let minimum = Vec2::new(16.0, 12.0) * px_per_mm;
                let size = (now.size() + delta * sign).max(minimum);
                let change = size - now.size();
                let new_min = now.min + Vec2::new(if index % 2 == 0 { -change.x } else { 0.0 }, if index < 2 { -change.y } else { 0.0 });
                let offset = new_min - base_anchor;
                if (size != now.size() || new_min != now.min)
                    && size.x.is_finite()
                    && size.y.is_finite()
                    && offset.x.is_finite()
                    && offset.y.is_finite()
                {
                    let new_wh = [(size.x / px_per_mm).min(100_000.0), (size.y / px_per_mm).min(100_000.0)];
                    self.begin_sheet_item_drag(SheetItem::Legend);
                    self.drawing.legend_size_mm = Some(new_wh);
                    self.drawing.item_offsets_mm.insert(
                        SheetItem::Legend,
                        [offset.x / px_per_mm, offset.y / px_per_mm],
                    );
                    self.drawing.mark_user_composed();
                }
            }
        }
        (hovered_or_dragged, active_drag)
    }

    pub(crate) fn use_sheet_select_tool(&mut self) {
        if self.drawing.map_adjust_active {
            return;
        }
        self.drawing.coord_callout_mode = false;
        self.home_map.legend_focus = false;
        self.show_status_message("항목을 눌러 옮기거나, 모서리를 끌어 가로·세로를 바꾸세요.");
    }
}

#[cfg(test)]
#[path = "gui_tab_drawing_items_tests.rs"]
mod tests;
