//! Taking an item of a sheet off the paper and putting it back — C++ `handleDeleteKey` and `deleteSelectedItems`
//! (KaDrawingStudio.cpp:3512-3522, 3213-3257), the place buttons (:1606-1660, KaDrawingStudioSheets.cpp:35-69)
//! and `undoLastCoordCallout` (:1806-1821).

use crate::app_state::StrataAppState;
use crate::tab_drawing::SheetItem;

impl StrataAppState {
    /// Whether `item` is on the paper.
    pub(crate) fn sheet_item_on(&self, item: SheetItem) -> bool {
        match item {
            SheetItem::Legend => self.drawing.sheet.legend_visible,
            SheetItem::TitleBlock => self.drawing.sheet.title_block_visible,
            other => !self.drawing.removed_items.contains(&other),
        }
    }

    /// Delete or Backspace on the sheet: while coordinate points are placed the last one goes; else the
    /// selected item leaves the paper until its button puts it back.
    pub(crate) fn delete_sheet_selection(&mut self) {
        if self.drawing.coord_callout_mode {
            return self.undo_last_coord_callout();
        }
        let Some(item) = self.drawing.selected_item.take() else {
            return self.show_status_message("지울 항목을 먼저 선택하세요.");
        };
        self.remove_sheet_item(item);
        self.show_status_message("선택한 항목 1개를 지웠습니다.");
    }

    // Delete and placement Undo end this item's lifetime (target/cpp-ref/src/app/KaDrawingStudio.cpp:3213-3257,3494-3503).
    pub(crate) fn remove_sheet_item(&mut self, item: SheetItem) {
        self.drawing.undo.forget_item(item);
        match item {
            SheetItem::Legend => self.drawing.sheet.legend_visible = false,
            SheetItem::TitleBlock => self.drawing.sheet.title_block_visible = false,
            other => drop(self.drawing.removed_items.insert(other)),
        }
        // Keep other surviving selections (target/cpp-ref/src/app/KaDrawingStudio.cpp:3062-3067).
        if self.drawing.selected_item == Some(item) {
            self.drawing.selected_item = None;
        }
    }

    /// After a change of paper: ends 「지도 조정」 and auto-fits every sheet item (bottom band, legend,
    /// title block, manual legend dimensions, undo history, and north-arrow size) cleanly to the new paper.
    pub(crate) fn sheet_paper_changed(&mut self) {
        self.end_sheet_map_adjust();
        self.drawing.item_offsets_mm.clear();
        self.drawing.legend_size_mm = None;
        self.drawing.last_legend_size_mm = None;
        self.drawing.selected_item = None;
        self.drawing.item_rects.clear();
        self.drawing.item_base_mm.clear();
        self.drawing.legend_row_rects.clear();
        self.drawing.legend_row_rects_mm.clear();
        self.drawing.canvas_legend_drag_active = false;
        self.drawing.panel_legend_drag_active = false;
        self.drawing.undo = Default::default();
        self.reset_sheet_view_transform();
        let max_arrow = (self.drawing.sheet.height_mm * 0.14).clamp(12.0, 80.0);
        if self.drawing.sheet.north_arrow_size_mm > max_arrow {
            self.drawing.sheet.north_arrow_size_mm = max_arrow;
        }
        self.drawing.map_cache_epoch = self.drawing.map_cache_epoch.wrapping_add(1);
    }

    /// The last coordinate point goes.
    pub(crate) fn undo_last_coord_callout(&mut self) {
        let removed = self.drawing.coord_callouts.pop().is_some();
        let placed = &mut self.drawing.undo.placed;
        // WU-14 review requests C/B/A Undo after tool exit, unlike removing all trailing C++ tags
        // (target/cpp-ref/src/app/KaDrawingStudio.cpp:1813-1814). Remove the last point's marker even when buried.
        if let Some(index) = placed
            .iter()
            .rposition(|p| *p == super::gui_tab_drawing_undo::PlacedItem::Coordinate)
        {
            placed.remove(index);
        }
        if self.drawing.coord_callouts.is_empty() {
            placed.retain(|p| *p != super::gui_tab_drawing_undo::PlacedItem::Coordinate);
        }
        if !removed {
            return self.show_status_message("지울 좌표점이 없습니다.");
        }
        match self.drawing.coord_callouts.len() {
            0 => self.show_status_message("좌표점을 모두 지웠습니다."),
            left => self.show_status_message(format!("마지막 좌표점을 지웠습니다. 남은 점 {left}개.")),
        }
    }

    /// The button of `item` puts it on the paper and selects it, ending the other tools of the sheet. An
    /// item that was taken off comes back at the sheet's own place; one still on the paper stays where it is.
    pub(crate) fn put_item_on_sheet(&mut self, item: SheetItem) {
        let present = self.sheet_item_on(item);
        if !present {
            self.drawing.undo.forget_item(item);
            self.drawing.item_offsets_mm.remove(&item);
        }
        // Title blocks are recorded only when newly created (target/cpp-ref/src/app/KaDrawingStudioSheets.cpp:56-61).
        if item != SheetItem::TitleBlock || !present {
            self.drawing
                .undo
                .placed
                .push(super::gui_tab_drawing_undo::PlacedItem::Decoration(item));
        }
        match item {
            SheetItem::Legend => self.drawing.sheet.legend_visible = true,
            SheetItem::TitleBlock => self.drawing.sheet.title_block_visible = true,
            other => drop(self.drawing.removed_items.remove(&other)),
        }
        self.end_sheet_map_adjust();
        self.drawing.coord_callout_mode = false;
        self.drawing.selected_item = Some(item);
        self.drawing.mark_user_composed();
        self.home_map.legend_focus = false;
        let survey = &self.home_map.real_survey;
        let words = match item {
            SheetItem::Legend => "범례를 넣었습니다. 끌어 옮기세요.",
            SheetItem::TitleBlock if survey.survey_name.is_empty() && survey.site_name.is_empty() => "표제란을 넣었습니다. 조사구역에 조사명·유적명이 없어 ―로 두었습니다.",
            SheetItem::TitleBlock => "표제란을 넣었습니다. 끌어 옮기세요. 필요 없으면 Delete로 지웁니다.",
            SheetItem::NorthArrow => "방위표를 넣었습니다. 끌어 옮기세요.",
            SheetItem::ScaleBar => "축척자를 넣었습니다. 끌어 옮기세요.",
            SheetItem::ScaleText => "축척 글자를 넣었습니다. 끌어 옮기세요.",
            SheetItem::CrsLabel => "좌표계를 넣었습니다. 끌어 옮기세요.",
        };
        self.show_status_message(words);
    }
}

#[cfg(test)]
#[path = "gui_tab_drawing_put_tests.rs"]
mod tests;
