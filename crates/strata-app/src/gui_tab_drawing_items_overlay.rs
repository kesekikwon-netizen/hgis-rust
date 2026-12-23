//! Post-paint overlay rendering and pure-mm rect helpers for interactive Drawing Studio items.
//! Split from `gui_tab_drawing_items.rs` so selection frames and resize handles always paint
//! ON TOP of the map, legend, and title block using the current frame's exact coordinates.

use eframe::egui::{self, Rect, Stroke, Vec2};

use super::gui_tab_drawing_frame::SheetFrame;
use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;
use crate::tab_drawing::SheetItem;

/// Hover summary returned by Pass 1 (`handle_sheet_item_interactions`) and consumed by Pass 2
/// (`paint_sheet_item_overlays`) after all sheet items have been painted.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct SheetItemInteraction {
    pub(crate) hovered_item: Option<SheetItem>,
    pub(crate) hovered_resize_handle: bool,
    pub(crate) hovered_legend_delete: bool,
}

/// The offset that keeps `placed` on the paper when it is moved by `wanted`.
pub(crate) fn kept_on_paper(wanted: Vec2, placed: Rect, paper: Rect) -> Vec2 {
    let along = |wanted: f32, low: f32, high: f32| wanted.max(low).min(high.max(low));
    Vec2::new(
        along(wanted.x, paper.left() - placed.left(), paper.right() - placed.right()),
        along(wanted.y, paper.top() - placed.top(), paper.bottom() - placed.bottom()),
    )
}

/// The frame of the selected item with a handle at each corner (the C++ selection of a layout item).
pub(crate) fn paint_selection(painter: &egui::Painter, item: Rect) {
    let (gold, frame) = (ui_colors::gold_solid(), item.expand(3.0));
    painter.rect_stroke(frame, 1.0, Stroke::new(1.5, gold), egui::StrokeKind::Middle);
    for corner in [frame.left_top(), frame.right_top(), frame.left_bottom(), frame.right_bottom()] {
        let handle = Rect::from_center_size(corner, Vec2::splat(6.0));
        painter.rect_filled(handle, 0.0, gold);
        painter.rect_stroke(handle, 0.0, Stroke::new(1.0, ui_colors::gold_ink()), egui::StrokeKind::Middle);
    }
}

impl StrataAppState {
    /// How far the user moved `item`, in screen points at `(paper, px_per_mm)`.
    pub(crate) fn sheet_item_offset_for(
        &self,
        item: SheetItem,
        placed: Rect,
        paper: Rect,
        px_per_mm: f32,
    ) -> Vec2 {
        self.drawing.item_offsets_mm.get(&item).map_or(Vec2::ZERO, |[x, y]| {
            let wanted = Vec2::new(*x, *y) * px_per_mm;
            if item == SheetItem::Legend {
                wanted
            } else {
                kept_on_paper(wanted, placed, paper)
            }
        })
    }

    /// How far the user moved an item, in screen points for `SheetFrame`.
    pub(crate) fn sheet_item_offset(&self, item: SheetItem, placed: Rect, f: &SheetFrame) -> Vec2 {
        self.sheet_item_offset_for(item, placed, f.sheet_rect, f.px_per_mm)
    }

    /// Records both current-frame screen rect (for Pass 2 overlays & tests) and pure-mm base rect
    /// (for 0-frame-lag hit projection on the next frame regardless of pan/zoom).
    pub(crate) fn record_sheet_item_rect(
        &mut self,
        f: &SheetFrame,
        item: SheetItem,
        placed: Rect,
        moved: Vec2,
    ) {
        self.drawing.item_rects.push((item, placed, moved));
        self.drawing.item_base_mm.push((item, f.rect_to_mm(placed)));
    }

    /// Pass 2 overlay painter: runs AFTER map, legend, chrome, and coordinate points so the gold
    /// selection frame, 4 corner handles, and hover outline always render on top with 0-frame lag,
    /// and remain smoothly visible during middle-mouse sheet pan.
    pub(crate) fn paint_sheet_item_overlays(
        &self,
        f: &SheetFrame,
        interaction: SheetItemInteraction,
    ) {
        if !f.interactive || self.drawing.map_adjust_active || self.drawing.coord_callout_mode {
            return;
        }
        let desk_painter = f.p.with_clip_rect(f.interact_rect);
        let allow_hover = !self.drawing.sheet_middle_panning
            && !self.drawing.rail_pointer_owns
            && self.drawing.context_menu_pos.is_none()
            && !interaction.hovered_resize_handle
            && !interaction.hovered_legend_delete;
        for &(item, placed, moved) in &self.drawing.item_rects {
            let now = placed.translate(moved);
            if self.drawing.selected_item == Some(item) {
                paint_selection(&desk_painter, now);
            }
            if allow_hover && interaction.hovered_item == Some(item) {
                desk_painter.rect_stroke(
                    now.expand(2.0),
                    2.0,
                    Stroke::new(1.0, ui_colors::gold_solid()),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
}
