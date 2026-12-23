//! Canvas keys after popup owners, target/cpp-ref/src/app/KaCaptureMapTool.cpp:379-391.
use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;
use eframe::egui::{self, Key};
use strata_canvas2d::map_tools::MapToolKind;

enum EscapeAction {
    AlignPoint,
    Capture,
    DragCancel,
    Vertex,
    Tool,
}

enum CanvasAction {
    Escape(EscapeAction),
    FinishCapture,
    UndoCaptureVertex(Key),
    DeleteAlignPoint(Key),
    DeleteMapSelection,
    BackspaceMap,
    DeleteSheetSelection(Key),
}

impl CanvasAction {
    fn key(&self) -> Key {
        match self {
            Self::Escape(_) => Key::Escape,
            Self::FinishCapture => Key::Enter,
            Self::UndoCaptureVertex(key)
            | Self::DeleteSheetSelection(key)
            | Self::DeleteAlignPoint(key) => *key,
            Self::DeleteMapSelection => Key::Delete,
            Self::BackspaceMap => Key::Backspace,
        }
    }
}

#[must_use]
pub(crate) struct PendingCanvasInput {
    owner: (MapToolKind, MainTab),
    action: Option<CanvasAction>,
    history: Option<HistoryAction>,
    parcel: Option<crate::app_state::parcel_copy_keys::ParcelKeyAction>,
    modal_escape: Option<ActiveModalDialog>,
}

pub(super) enum HistoryAction {
    Undo,
    RedoMap,
}

impl HistoryAction {
    fn key(&self) -> Key {
        match self {
            Self::Undo => Key::Z,
            Self::RedoMap => Key::Y,
        }
    }
}

impl StrataAppState {
    fn local_popup_or_dialog_open(&self) -> bool {
        self.home_map.section_split_open || self.home_map.select_menu_open
    }

    fn canvas_overlay_open(&self) -> bool {
        self.modal_window_open() || self.local_popup_or_dialog_open() || self.app_popup_menu_open() || self.ribbon.app_bar.address_popup_open
    }

    fn canvas_owner_lost(&self, tool: MapToolKind, tab: MainTab) -> bool {
        self.active_tool != tool || self.active_tab != tab || self.modals.active.is_some() || self.canvas_overlay_open()
    }

    /// Centralized dismissal of `self.modals.active` (Escape / `@close_modal`) so closing a modal
    /// cancels any running background worker instead of leaking it (`S3-OPT`). Never skips
    /// `close_prompt_open` (unsaved-changes close prompt stays verbatim).
    pub(crate) fn close_active_modal(&mut self) {
        use std::sync::atomic::Ordering::Release;
        let Some(kind) = self.modals.active else { return };
        match kind {
            ActiveModalDialog::ExportSubmitPackage => (self.submit_phase, self.modals.submit_result_banner, self.modals.active) = (None, None, None),
            ActiveModalDialog::TopographicImport => {
                crate::dialogs_modal::cancel_topo_import_modal_jobs(self);
                self.modals.active = None;
            }
            ActiveModalDialog::GeoTiffExporting if self.modals.geotiff_export.running => self.modals.geotiff_export.cancel.store(true, Release),
            ActiveModalDialog::DemHillshade if self.modals.dem_hillshade.running => {
                self.modals.dem_hillshade.cancel.store(true, Release);
                self.modals.dem_hillshade.status = "음영기복 생성을 취소하는 중…".to_owned();
            }
            ActiveModalDialog::PdfPreparing => match self.drawing.pdf.0.as_ref() {
                Some(job) => job.cancel.store(true, Release),
                None => self.modals.active = None,
            },
            ActiveModalDialog::VectorStyle => {
                self.finish_vector_style(false);
                self.modals.active = None;
            }
            ActiveModalDialog::AccountSettings => (self.accounts.pending_portal_retry, self.accounts.validation_error, self.modals.active) = (None, None, None),
            _ => self.modals.active = None,
        }
    }

    pub(super) fn pending_canvas_input(&self, ctx: &egui::Context) -> PendingCanvasInput {
        // Window rejection owns Escape, not the background tool (target/cpp-ref/src/app/KaSubmitDialog.cpp:23,99).
        let modal_escape = self.modals.active.filter(|kind| {
            !matches!(
                kind,
                ActiveModalDialog::PaperSetup
                    | ActiveModalDialog::About
                    | ActiveModalDialog::PdfPreparing
                    | ActiveModalDialog::VectorStyle
            ) && !self.non_search_overlay_modal_open()
                && !self.local_popup_or_dialog_open()
                && !self.app_popup_menu_open()
                && !self.ribbon.app_bar.address_popup_open
                && !egui::Popup::is_any_open(ctx)
                && ctx.input(|i| i.key_pressed(Key::Escape))
        });
        let escape = self.pending_canvas_escape(ctx).map(CanvasAction::Escape);
        let action = if ctx.input(|i| i.key_pressed(Key::Escape)) {
            escape
        } else if !ctx.egui_wants_keyboard_input() && self.modals.active.is_none() && !self.canvas_overlay_open() {
            ctx.input(|i| {
                if self.capture_active() {
                    if i.key_pressed(Key::Enter) {
                        Some(CanvasAction::FinishCapture)
                    } else if i.key_pressed(Key::Delete) {
                        Some(CanvasAction::UndoCaptureVertex(Key::Delete))
                    } else if i.key_pressed(Key::Backspace) {
                        Some(CanvasAction::UndoCaptureVertex(Key::Backspace))
                    } else {
                        None
                    }
                } else if self.active_tool == MapToolKind::GeorefAlign {
                    if i.key_pressed(Key::Delete) { Some(CanvasAction::DeleteAlignPoint(Key::Delete)) }
                    else if i.key_pressed(Key::Backspace) { Some(CanvasAction::DeleteAlignPoint(Key::Backspace)) }
                    else { None }
                } else if self.active_tab == MainTab::Map {
                    if i.key_pressed(Key::Delete) { Some(CanvasAction::DeleteMapSelection) }
                    else if i.key_pressed(Key::Backspace) { Some(CanvasAction::BackspaceMap) }
                    else { None }
                } else if self.active_tab == MainTab::Drawing {
                    if i.key_pressed(Key::Delete) { Some(CanvasAction::DeleteSheetSelection(Key::Delete)) }
                    else if i.key_pressed(Key::Backspace) { Some(CanvasAction::DeleteSheetSelection(Key::Backspace)) }
                    else { None }
                } else { None }
            })
        } else {
            None
        };
        PendingCanvasInput {
            owner: (self.active_tool, self.active_tab),
            action,
            history: None,
            parcel: None,
            modal_escape,
        }
    }

    fn pending_canvas_escape(&self, ctx: &egui::Context) -> Option<EscapeAction> {
        // target/cpp-ref/src/app/KaRegionLocator.cpp:106-120: popup/modal Escape never reaches the canvas.
        if !ctx.input(|i| i.key_pressed(Key::Escape)) || self.modals.active.is_some() || self.canvas_overlay_open() {
            None
        } else if !ctx.egui_wants_keyboard_input() && self.active_tool == MapToolKind::GeorefAlign {
            Some(EscapeAction::AlignPoint)
        } else if !ctx.egui_wants_keyboard_input() && self.modals.active.is_none() && self.capture_active() {
            Some(EscapeAction::Capture)
        } else if self.home_map.held_vertex.is_some() || self.home_map.select_box.is_some() {
            Some(EscapeAction::DragCancel)
        } else if !ctx.egui_wants_keyboard_input() && self.home_map.active_vertex.is_some() {
            Some(EscapeAction::Vertex)
        } else if !ctx.egui_wants_keyboard_input() && self.home_map.inline_rename.is_none() {
            Some(EscapeAction::Tool)
        } else {
            None
        }
    }
}

impl PendingCanvasInput {
    pub(super) fn with_history(mut self, app: &StrataAppState, ctx: &egui::Context, history: Option<HistoryAction>) -> Self {
        // target/cpp-ref/src/app/MainWindowUndo.cpp:325-484: keep the original shortcut routing and edit-before-history order.
        if !ctx.input(|i| i.key_pressed(Key::Escape)) && !ctx.egui_wants_keyboard_input() && !app.canvas_overlay_open() {
            self.history = history;
        }
        self
    }

    pub(super) fn with_parcel(mut self, parcel: Option<crate::app_state::parcel_copy_keys::ParcelKeyAction>) -> Self {
        self.parcel = parcel;
        self
    }

    pub(crate) fn apply(self, app: &mut StrataAppState, ctx: &egui::Context) {
        if let Some(kind) = self.modal_escape {
            // Recheck the owner after window-specific input (target/cpp-ref/src/app/KaPaperDialog.cpp:184-194).
            if app.modals.active == Some(kind)
                && !app.non_search_overlay_modal_open()
                && !app.app_popup_menu_open()
                && !app.ribbon.app_bar.address_popup_open
                && !egui::Popup::is_any_open(ctx)
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
            {
                app.close_active_modal();
                ctx.request_repaint();
            }
            return;
        }
        let (tool, tab) = self.owner;
        // target/cpp-ref/src/app/MainWindow.cpp:256-268 and KaCaptureMapTool.cpp:379-391 keep the original editor owner.
        if app.canvas_owner_lost(tool, tab) {
            return;
        }
        if let Some(action) = self.action.filter(|action| ctx.input(|i| i.key_pressed(action.key()))) {
            match action {
                CanvasAction::DeleteAlignPoint(_) => app.delete_selected_align_point(),
                CanvasAction::DeleteMapSelection => {
                    // target/cpp-ref/src/app/MainWindow.cpp:256-268 and MainWindowUndo.cpp:497-500 preserve vertex/legend/map routing.
                    if !app.handle_vertex_delete_key() {
                        app.delete_selected();
                    }
                }
                CanvasAction::BackspaceMap => {
                    // target/cpp-ref/src/app/KaFeatureSelectTool.cpp:158-170: the picked vertex owns Backspace.
                    if !app.handle_vertex_delete_key() {
                        app.home_map.cad.on_backspace(&mut app.home_map.scene);
                    }
                }
                // Menu owners consume the key first (target/cpp-ref/src/app/KaDrawingStudio.cpp:330-336,3512-3522).
                CanvasAction::DeleteSheetSelection(_) => {
                    app.delete_sheet_selection();
                    app.sync_sheet_status();
                }
                CanvasAction::FinishCapture => app.sketch_finish(),
                CanvasAction::UndoCaptureVertex(_) => {
                    app.sketch_undo_vertex();
                }
                CanvasAction::Escape(action) => match action {
                    EscapeAction::AlignPoint => {
                        app.align.cancel_target_action();
                        app.align.pending_source = None;
                        app.status_bar_hint = app.align.status_text();
                    }
                    EscapeAction::Capture => app.sketch_cancel(),
                    EscapeAction::DragCancel => {
                        app.home_map.held_vertex = None;
                        app.home_map.select_box = None;
                    }
                    EscapeAction::Vertex => {
                        // target/cpp-ref/src/app/KaFeatureSelectTool.cpp:164-170 keeps the tool when releasing a picked vertex.
                        app.home_map.active_vertex = None;
                    }
                    EscapeAction::Tool => {
                        app.home_map.cad.on_escape(&mut app.home_map.scene);
                        app.home_map.search_highlight = None;
                        app.ribbon.sub_toolbar_visible = false;
                        app.active_tool = MapToolKind::Pan;
                    }
                },
            }
            ctx.request_repaint();
        }
        if app.canvas_owner_lost(tool, tab) {
            return;
        }
        if let Some(history) = self.history.filter(|history| ctx.input(|i| i.modifiers.ctrl && i.key_pressed(history.key()))) {
            match history {
                // Sheet focus consumes even an empty history; the layer tree keeps map Undo (target/cpp-ref/src/app/KaDrawingStudio.cpp:3476-3531).
                HistoryAction::Undo
                    if app.active_tab == MainTab::Drawing && !app.home_map.legend_focus =>
                {
                    app.undo_sheet_action();
                    app.sync_sheet_status();
                }
                HistoryAction::Undo => app.undo_map_action(),
                HistoryAction::RedoMap => app.redo_map_action(),
            }
            ctx.request_repaint();
        }
        if let Some(parcel) = self.parcel {
            if app.active_tool == tool && app.active_tab == tab && app.execute_parcel_key_action(ctx, parcel) {
                ctx.request_repaint();
            }
        }
    }
}
