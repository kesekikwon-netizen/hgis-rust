//! Sheet move/resize, legend-row hide, and placement history
//! (`target/cpp-ref/src/app/KaDrawingStudio.cpp:3362-3407,3476-3507`).
//! Box size/position history is strictly decoupled from independent `Text` typography settings.

use crate::app_state::StrataAppState;
use crate::tab_drawing::SheetItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlacedItem {
    Decoration(SheetItem),
    Coordinate,
}

#[derive(Debug, Clone, PartialEq)]
struct ItemMove {
    item: SheetItem,
    offset: Option<[f32; 2]>,
    legend_size: Option<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq)]
enum SheetCommand {
    Move(ItemMove),
    HideLegendRow(String),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SheetUndo {
    commands: Vec<SheetCommand>,
    drag: Option<ItemMove>,
    pub(crate) placed: Vec<PlacedItem>,
}

impl SheetUndo {
    // Removed layout items no longer own commands (target/cpp-ref/src/app/KaDrawingStudio.cpp:3494-3503).
    pub(crate) fn forget_item(&mut self, item: SheetItem) {
        self.commands.retain(|cmd| match cmd {
            SheetCommand::Move(before) => before.item != item,
            SheetCommand::HideLegendRow(_) => item != SheetItem::Legend,
        });
        if self.drag.as_ref().is_some_and(|before| before.item == item) {
            self.drag = None;
        }
        self.placed
            .retain(|placed| *placed != PlacedItem::Decoration(item));
    }
}

impl StrataAppState {
    fn sheet_item_move(&self, item: SheetItem) -> ItemMove {
        ItemMove {
            item,
            offset: self.drawing.item_offsets_mm.get(&item).copied(),
            legend_size: (item == SheetItem::Legend)
                .then_some(self.drawing.legend_size_mm)
                .flatten(),
        }
    }

    // One snapshot per gesture, not per frame (target/cpp-ref/src/app/KaDrawingStudio.cpp:3362-3407).
    pub(crate) fn begin_sheet_item_drag(&mut self, item: SheetItem) {
        if self
            .drawing
            .undo
            .drag
            .as_ref()
            .is_some_and(|before| before.item == item)
        {
            return;
        }
        self.finish_sheet_item_drag();
        self.drawing.undo.drag = Some(self.sheet_item_move(item));
    }

    /// Pins any prior auto-sized (`None`) legend move snapshots to explicit `(size_mm, rebase_dx)`
    /// when independent `Text` typography changes, so `Ctrl+Z` never re-couples box size to font size.
    pub(crate) fn pin_unpinned_legend_undo(&mut self, size_mm: [f32; 2], rebase_dx: f32) {
        let pin = |m: &mut ItemMove| {
            if m.item == SheetItem::Legend && m.legend_size.is_none() {
                m.legend_size = Some(size_mm);
                let cur = m.offset.unwrap_or([0.0, 0.0]);
                m.offset = Some([cur[0] + rebase_dx, cur[1]]);
            }
        };
        if let Some(d) = self.drawing.undo.drag.as_mut() {
            pin(d);
        }
        for cmd in &mut self.drawing.undo.commands {
            if let SheetCommand::Move(m) = cmd {
                pin(m);
            }
        }
    }

    /// Records hiding one legend row for chronological `Ctrl+Z` restoration.
    pub(crate) fn push_hide_legend_row_undo(&mut self, row_id: String) {
        self.finish_sheet_item_drag();
        self.drawing.undo.commands.push(SheetCommand::HideLegendRow(row_id));
    }

    // O(1) each frame; a click without a change adds no command (target/cpp-ref/src/app/KaDrawingStudio.cpp:3386-3390).
    pub(crate) fn finish_sheet_item_drag(&mut self) {
        if let Some(before) = self.drawing.undo.drag.take() {
            if self.sheet_item_move(before.item) != before {
                self.drawing.undo.commands.push(SheetCommand::Move(before));
            }
        }
    }

    pub(crate) fn undo_sheet_action(&mut self) {
        self.finish_sheet_item_drag();
        if self.drawing.coord_callouts.is_empty() {
            self.drawing
                .undo
                .placed
                .retain(|placed| *placed != PlacedItem::Coordinate);
        }
        if self.drawing.coord_callout_mode
            || self.drawing.undo.placed.last() == Some(&PlacedItem::Coordinate)
        {
            return self.undo_last_coord_callout();
        }
        while let Some(cmd) = self.drawing.undo.commands.pop() {
            match cmd {
                SheetCommand::HideLegendRow(row_id) => {
                    if self.drawing.hidden_legend_rows.remove(&row_id) {
                        return self.show_status_message("숨긴 범례 항목을 되돌렸습니다.");
                    }
                }
                SheetCommand::Move(before) => {
                    if !self.sheet_item_on(before.item) {
                        continue;
                    }
                    match before.offset {
                        Some(offset) => {
                            self.drawing.item_offsets_mm.insert(before.item, offset);
                        }
                        None => {
                            self.drawing.item_offsets_mm.remove(&before.item);
                        }
                    }
                    if before.item == SheetItem::Legend {
                        self.drawing.legend_size_mm = before.legend_size;
                    }
                    return self.show_status_message("한 단계 되돌렸습니다.");
                }
            }
        }
        while let Some(placed) = self.drawing.undo.placed.last().copied() {
            let item = match placed {
                PlacedItem::Decoration(item) => item,
                PlacedItem::Coordinate => return self.undo_last_coord_callout(),
            };
            self.drawing.undo.placed.pop();
            if !self.sheet_item_on(item) {
                continue;
            }
            self.remove_sheet_item(item);
            return self.show_status_message("방금 넣은 항목을 되돌렸습니다.");
        }
        self.show_status_message("되돌릴 것이 없습니다.");
    }
}
