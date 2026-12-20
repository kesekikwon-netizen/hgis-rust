//! Right-map pairing, link overlay, and vector alignment task polling.
//! C++ `target/cpp-ref/src/app/KaAlignMapTool.cpp:464-555`, `KaImageView.cpp:29-86`.
use super::align_source_pane::mark;
use super::{
    align_snap::{Operation, Resolution},
    align_snap_sources::Sources,
    gui_ribbon_align::{
        active_ui_mut,
        vector::{aligned_look, gpkg_any_exists, remove_gpkg_files, VectorPurpose, SAVE_NOTICE_KO},
    },
};
use crate::app_state::StrataAppState;
use crate::gui_tab_map::{s2w, w2s};
use crate::ref_vector::data::LoadSpec;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

impl StrataAppState {
    pub(crate) fn retire_preview(&mut self, path: PathBuf) {
        self.align.retired_previews.push(path);
        self.drain_retired_previews();
    }

    pub(crate) fn drain_retired_previews(&mut self) {
        if self.printing.job.0.is_some() || self.drawing.pdf.0.is_some() {
            return;
        }
        self.align.retired_previews.retain(|p| {
            remove_gpkg_files(p);
            gpkg_any_exists(p)
        });
    }

    pub(crate) fn flush_align_previews_sync(&mut self) {
        self.stop_align_session();
        for p in self.align.retired_previews.drain(..) {
            remove_gpkg_files(&p);
        }
    }

    pub(crate) fn on_align_work_crs_changed(&mut self) {
        let current_epsg = strata_types::crs::CrsCode::from(self.work_crs).epsg_number();
        let Some(v) = &mut self.align.vector else { return };
        if v.map_epsg == current_epsg {
            return;
        }
        v.map_epsg = current_epsg;
        v.task.0 = None;
        v.snap.cancel();
        v.drag = None;
        v.target_cursor = None;
        let had_preview = self.align.applied || v.preview.is_some();
        let had_state = had_preview || !self.align.pairs.is_empty() || self.align.pending_source.is_some();
        self.align.pairs.clear();
        self.align.pending_source = None;
        self.align.transform = None;
        if had_preview {
            self.restore_vector_layer(false);
            self.align.applied = false;
        }
        if had_state {
            self.show_status_message("작업 좌표계가 바뀌어 찍은 점을 초기화했습니다.");
        }
    }

    pub(crate) fn apply_pending_align_view(&mut self, ctx: &egui::Context) {
        if let Some((epsg, extent)) = self.align.pending_view.take() {
            if epsg == strata_types::crs::CrsCode::from(self.work_crs).epsg_number() {
                self.home_map.set_view_extent(extent);
                self.home_map.viewport.meters_per_pixel *= 1.25;
                self.home_map.note_view();
                ctx.request_repaint();
            }
        }
    }

    pub(crate) fn poll_align_vector_task(&mut self, ctx: &egui::Context) {
        self.drain_retired_previews();
        self.on_align_work_crs_changed();
        if self.active_tab != crate::app_state::MainTab::Map || self.active_tool != strata_canvas2d::map_tools::MapToolKind::GeorefAlign || !self.align_split_shown() {
            self.align.cancel_target_action();
        }
        let Some(session) = &mut self.align.vector else { return };
        let Some(task) = session.task.0.take() else { return };
        let result = match task.receive.try_recv() {
            Err(TryRecvError::Empty) => {
                session.task.0 = Some(task);
                ctx.request_repaint_after(Duration::from_millis(30));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("맞춘 도면을 다시 열지 못했습니다".to_owned()),
            Ok(res) => res,
        };
        let orig = session.original.clone();
        let current_epsg = strata_types::crs::CrsCode::from(self.work_crs).epsg_number();
        let current_label = self.left_layers.entries.iter().find(|r| r.layer_key == orig.key).map(|r| r.label_ko.clone());
        let valid = task.work_epsg == current_epsg && task.pairs == self.align.pairs && current_label.is_some() && self.ref_vectors.file_of(&orig.key) == Some(task.expected_file.as_path());
        if !valid {
            if let Ok(out) = result {
                self.retire_preview(out.file);
            }
            self.show_status_message("점을 다시 찍고 이동하세요.");
            return;
        }
        let Some(label) = current_label else { return };
        let out = match result {
            Ok(o) => o,
            Err(why) => {
                let lead = if matches!(task.purpose, VectorPurpose::Save) { "맞춘 결과를 저장하지 못했습니다" } else { "도면을 옮기지 못했습니다" };
                self.show_status_message(format!("{lead} — {why}"));
                return;
            }
        };
        let new_spec = LoadSpec { file: out.file.clone(), table: out.table, work_epsg: current_epsg, look: aligned_look(&orig.spec.look), label: orig.spec.label };
        self.show_user_vector_layer(&orig.key, &label, new_spec);
        if let Some(row) = self.left_layers.entries.iter_mut().find(|r| r.layer_key == orig.key) {
            row.visible = true;
            row.opacity = 1.0;
            self.home_map.real_survey.layer_visible.insert(row.label_ko.clone(), true);
        }
        self.align.pending_view = Some((current_epsg, out.bbox));
        self.home_map.korea_view_pending = false;
        self.home_map.survey_view_pending = false;
        self.align.applied = true;
        self.align.transform = Some(out.fit);
        self.is_dirty = true;
        match task.purpose {
            VectorPurpose::Apply { save } => {
                if let Some(old) = self.align.vector.as_mut().and_then(|s| s.preview.replace(out.file)) {
                    self.retire_preview(old);
                }
                if save {
                    let dir = self.align.vector.as_mut().and_then(|s| s.pending_save_dir.take());
                    if let Err(why) = self.start_vector_worker(VectorPurpose::Save, dir) {
                        self.show_status_message(format!("맞춘 결과를 저장하지 못했습니다 — {why}"));
                    }
                } else {
                    self.show_status_message(format!("이동 완료 · {}점", self.align.pairs.len()));
                }
            }
            VectorPurpose::Save => {
                let saved_str = out.file.display().to_string();
                let old = self.align.vector.as_mut().and_then(|s| { s.saved = true; s.preview.take() });
                if let Some(p) = old {
                    self.retire_preview(p);
                }
                self.stop_align_session();
                self.status_bar_hint = format!("맞춤 저장: {saved_str}");
                self.home_map.draw_guide_message = Some(SAVE_NOTICE_KO.to_owned());
            }
        }
        ctx.request_repaint();
    }

    pub(crate) fn handle_align_map_input(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) -> bool {
        if !self.align_split_shown() || self.active_tool != strata_canvas2d::map_tools::MapToolKind::GeorefAlign {
            return false;
        }
        self.on_align_work_crs_changed();
        let sources = Sources::capture(self);
        let blocked = !response.enabled() || self.modal_window_open() || self.app_popup_menu_open();
        let Some(s) = active_ui_mut(&mut self.align.raster, &mut self.align.vector) else { return false };
        *s.map_rect = Some(rect);
        *s.target_cursor = None;
        if s.busy || blocked {
            s.snap.cancel();
            *s.drag = None;
            return true;
        }
        if s.snap.prepare(sources) && matches!(*s.drag, Some((false, _))) {
            *s.drag = None;
        }
        if s.snap.waiting() {
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
        if response.hovered() || response.dragged_by(egui::PointerButton::Primary) {
            *s.target_cursor = ui.input(|i| i.pointer.hover_pos()).filter(|at| rect.contains(*at));
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if response.secondary_clicked() {
            self.align.pending_source = None;
            *s.drag = None;
            s.snap.cancel();
            self.status_bar_hint = self.align.status_text();
            return true;
        }
        if self.align.pending_source.is_none() && response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(at) = ui.input(|i| i.pointer.press_origin()) {
                *s.drag = self.align.pairs.iter().enumerate().find(|(_, p)| w2s(rect, &self.home_map.viewport, p.map).distance(at) <= 10.0).map(|(index, _)| (false, index));
            }
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            if let (Some((false, index)), Some(at)) = (s.drag.take(), response.interact_pointer_pos()) {
                if rect.contains(at) {
                    let raw = s2w(rect, &self.home_map.viewport, at);
                    let reach = self.home_map.cad.snap_tolerance_px * self.home_map.viewport.meters_per_pixel;
                    s.snap.defer(Operation::Move(index), raw, reach, &self.align.pairs, self.align.pending_source);
                }
            }
        } else if response.clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                if self.align.pending_source.is_some() {
                    let raw = s2w(rect, &self.home_map.viewport, at);
                    let reach = self.home_map.cad.snap_tolerance_px * self.home_map.viewport.meters_per_pixel;
                    s.snap.defer(Operation::Pick, raw, reach, &self.align.pairs, self.align.pending_source);
                } else {
                    self.status_bar_hint = "왼쪽 도면에서 먼저 모서리를 찍으세요".to_owned();
                }
            }
        }
        if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            let outcome = s.snap.take_ready_action(&self.align.pairs, self.align.pending_source);
            let pending = s.snap.has_action();
            match outcome {
                Ok(Some((Operation::Pick, point))) => { self.align.accept_map(point); self.status_bar_hint = self.align.status_text(); }
                Ok(Some((Operation::Move(index), point))) => { self.align.move_pair(index, false, point); self.status_bar_hint = self.align.status_text(); }
                Err(why) => self.show_status_message(why),
                Ok(None) if pending => self.status_bar_hint = "도면을 정리하는 중…".to_owned(),
                Ok(None) => {}
            }
        }
        true
    }

    fn align_target_preview(&self, rect: Rect) -> Option<([f64; 2], bool)> {
        let ui = self.align.ui_ref()?;
        let raw = s2w(rect, &self.home_map.viewport, ui.target_cursor?);
        let reach = self.home_map.cad.snap_tolerance_px * self.home_map.viewport.meters_per_pixel;
        match ui.snap.resolve(&Sources::capture(self), raw, reach) {
            Resolution::Ready { point, snapped } => Some((point, snapped)),
            Resolution::Waiting | Resolution::Failed(_) => None,
        }
    }

    pub(crate) fn paint_align_marks(&self, p: &egui::Painter, rect: Rect) {
        if !self.align_split_shown() { return; }
        let preview = self.align_target_preview(rect);
        let drag = self.align.ui_ref().and_then(|u| u.drag);
        for (index, pair) in self.align.pairs.iter().enumerate() {
            let point = if drag == Some((false, index)) { preview.map_or(pair.map, |(point, _)| point) } else { pair.map };
            mark(p, w2s(rect, &self.home_map.viewport, point), index, false);
        }
        if let Some((point, true)) = preview {
            p.circle(w2s(rect, &self.home_map.viewport, point), 8.0, Color32::from_white_alpha(220), Stroke::new(2.0, Color32::from_rgb(30, 103, 198)));
        }
    }

    pub(crate) fn paint_align_links(&self, ctx: &egui::Context) {
        if !self.align_split_shown() { return; }
        let Some(ui) = self.align.ui_ref() else { return };
        let (Some(source), Some(map)) = (ui.source_rect, ui.map_rect) else { return };
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("alignment_links"))).with_clip_rect(source.union(map));
        let preview = self.align_target_preview(map);
        for (index, pair) in self.align.pairs.iter().enumerate() {
            let target = if ui.drag == Some((false, index)) { preview.map_or(pair.map, |(point, _)| point) } else { pair.map };
            let Some(a) = self.align.source_screen(source, pair.src) else { continue };
            let b = w2s(map, &self.home_map.viewport, target);
            if source.contains(a) && map.contains(b) { link(&p, a, b, false); }
        }
        if let (Some(point), Some(cursor)) = (self.align.pending_source, ui.target_cursor) {
            if let Some(a) = self.align.source_screen(source, point) {
                link(&p, a, preview.map_or(cursor, |(point, _)| w2s(map, &self.home_map.viewport, point)), true);
            }
        }
    }
}

fn link(p: &egui::Painter, a: Pos2, b: Pos2, pending: bool) {
    let colour = if pending { Color32::from_rgb(234, 88, 12) } else { Color32::from_rgb(30, 103, 198) };
    let stroke = Stroke::new(2.4, colour);
    if pending {
        for shape in egui::Shape::dashed_line(&[a, b], stroke, 6.0, 4.0) { p.add(shape); }
    } else {
        p.line_segment([a, b], stroke);
    }
    let direction = b - a;
    if direction.length() > 4.0 {
        let unit = direction.normalized();
        let normal = Vec2::new(-unit.y, unit.x) * 5.0;
        for end in [b - unit * 12.0 + normal, b - unit * 12.0 - normal] { p.line_segment([b, end], stroke); }
    }
}
