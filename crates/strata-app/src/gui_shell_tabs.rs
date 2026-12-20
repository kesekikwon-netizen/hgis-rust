//! Centralized workspace tab-switch lifecycle (`target/cpp-ref/src/app/MainWindow.cpp:1080-1122`,
//! `MainWindowExport.cpp:233-240`, `KaDrawSketchTools.cpp:265-299`).

use crate::app_state::{MainTab, StrataAppState};
use crate::ribbon::SubToolsMode;

impl StrataAppState {
    /// Centralized tab transition entry point (`MainWindow.cpp:1080-1122`).
    /// Reconciles any earlier direct `active_tab` write first so leaving hooks are never skipped.
    pub(crate) fn switch_active_tab(&mut self, next: MainTab) {
        self.reconcile_active_tab_transition();
        if self.active_tab == next {
            return;
        }
        self.active_tab = next;
        self.reconcile_active_tab_transition();
    }

    /// Whether `layer_key` currently uses Drawing-tab `layout_labels` mode (numbered badges or
    /// `<1:5,000` site names instead of Map-tab site labels; `LayerLabelControls.cpp:98-102`).
    #[must_use]
    pub(crate) fn layout_labels_active_for(&self, layer_key: &str) -> bool {
        self.drawing.layout_labels_active && layer_key.starts_with(crate::heritage_run::KEY_PREFIX)
    }

    /// Reconciles transitions from any caller (including untouched tab-bar clicks in
    /// `gui_ribbon_tabs.rs` and ribbon handlers) before status bar and central panels paint.
    pub(crate) fn reconcile_active_tab_transition(&mut self) {
        let to_drawing = self.active_tab == MainTab::Drawing;
        if self.drawing.layout_labels_active != to_drawing {
            self.drawing.layout_labels_active = to_drawing;
            if self
                .left_layers
                .entries
                .iter()
                .any(|entry| self.layout_labels_active_for(&entry.layer_key))
            {
                self.drawing.map_cache_epoch = self.drawing.map_cache_epoch.wrapping_add(1);
            }
        }
        let prev = self.last_active_tab;
        let next = self.active_tab;
        if prev == next {
            return;
        }
        self.last_active_tab = next;

        if prev == MainTab::Drawing {
            self.leave_drawing_tab();
        }

        if next == MainTab::Map {
            self.resume_parked_sketch();
        } else {
            // Snapshot any prior Map guide message so it never leaks into `drawing.status`.
            self.drawing.seen_guide = self.home_map.draw_guide_message.clone();
            if !self.park_sketch_for_other_tab() {
                self.hide_sub_tools();
            }
        }

        if next == MainTab::Drawing {
            // C++ `KaDrawingStudio::refreshMapFromProject` / `invalidateCache` (`MainWindow.cpp:1114-1118`).
            self.drawing.map_cache_epoch = self.drawing.map_cache_epoch.wrapping_add(1);
            self.sync_sheet_status();
        }
    }

    /// Clears transient Drawing-tab chrome and status banner when leaving Drawing
    /// (`target/cpp-ref/src/app/MainWindowExport.cpp:233-240`).
    fn leave_drawing_tab(&mut self) {
        self.finish_sheet_item_drag();
        self.drawing.context_menu_pos = None;
        self.drawing.sheet_set_menu_open = false;
        // Equality guard matches C++ `:238`: never clobber a new Map-bound ribbon message.
        if self.home_map.draw_guide_message.is_some()
            && self.home_map.draw_guide_message == self.drawing.status
        {
            self.home_map.draw_guide_message = None;
        }
        self.drawing.status = None;
        self.drawing.seen_guide = self.home_map.draw_guide_message.clone();
    }

    /// C++ `MainWindow::parkSketchForOtherTab` (`KaDrawSketchTools.cpp:265-280`): keep an unfinished
    /// capture sketch on the Map tab while hiding the map-only drawing sub-toolbar.
    fn park_sketch_for_other_tab(&mut self) -> bool {
        let keep = self.ribbon.sub_mode == SubToolsMode::Draw
            && Self::is_capture_tool(self.active_tool)
            && !self.draw_sketch.points.is_empty();
        if keep {
            let was_visible = std::mem::replace(&mut self.ribbon.sub_toolbar_visible, false);
            if was_visible {
                self.show_status_message(format!(
                    "그리던 도형(점 {}개)은 지도 탭에 그대로 있습니다.",
                    self.draw_sketch.points.len()
                ));
            }
        }
        keep
    }

    /// C++ `MainWindow::resumeParkedSketch` (`KaDrawSketchTools.cpp:283-299`): show a parked drawing
    /// row again when returning to Map, or close stale draw mode if capture stopped meanwhile.
    fn resume_parked_sketch(&mut self) {
        if self.ribbon.sub_mode == SubToolsMode::Draw && !self.ribbon.sub_toolbar_visible {
            if Self::is_capture_tool(self.active_tool) {
                self.ribbon.sub_toolbar_visible = true;
                if !self.draw_sketch.points.is_empty() {
                    self.show_status_message(format!(
                        "그리던 도형에 이어서 점을 찍으세요 (점 {}개).",
                        self.draw_sketch.points.len()
                    ));
                }
            } else {
                self.hide_sub_tools();
            }
        }
    }

    /// Syncs `LeftLayerPanel.entries[..].visible` from `real_survey.layer_visible` where present
    /// so `layer_rows()` reflects live check state for `offContext` dimming.
    pub(crate) fn sync_layer_panel_visibility(&mut self) {
        let visible = &self.home_map.real_survey.layer_visible;
        for entry in &mut self.left_layers.entries {
            if let Some(&vis) = visible.get(&entry.label_ko) {
                entry.visible = vis;
            }
        }
    }
}
