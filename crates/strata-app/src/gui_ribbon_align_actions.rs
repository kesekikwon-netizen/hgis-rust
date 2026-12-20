//! Real raster and vector/CAD alignment actions, target/cpp-ref/src/app/MainWindowAlign.cpp:627-880.
use std::path::PathBuf;
use std::sync::mpsc;

use super::gui_ribbon_align::{
    raster::{Outcome, Purpose, RasterSession, Task},
    vector::{remove_gpkg_files, validate_fit, write_aligned_vector_gpkg, VectorOriginal, VectorPurpose, VectorSession, VectorTask},
    AlignSessionState,
};
use crate::app_state::user_files::USER_PREFIX;
use crate::app_state::StrataAppState;
use crate::ref_vector::data::Look;
use crate::ribbon::SubToolsMode;
use strata_canvas2d::map_tools::MapToolKind;
use strata_types::crs::CrsCode;

impl StrataAppState {
    fn vector_save_dir(&self, original: &VectorOriginal, chosen: Option<PathBuf>) -> PathBuf {
        if let Some(dir) = chosen {
            return dir;
        }
        if let Some(dir) = self.survey_path.as_ref().and_then(|p| p.parent()) {
            return dir.to_path_buf();
        }
        let imports = std::env::temp_dir().join("strata_user_imports");
        if let Some(parent) = original.spec.file.parent().filter(|p| *p != imports) {
            return parent.to_path_buf();
        }
        std::env::temp_dir()
    }

    pub(crate) fn start_vector_worker(&mut self, purpose: VectorPurpose, chosen_dir: Option<PathBuf>) -> Result<(), String> {
        let fit = self.align.report().affine.ok_or("점 배치로 변환을 만들 수 없습니다")?;
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        validate_fit(fit, work_epsg)?;
        let session = self.align.vector.as_mut().ok_or("맞출 도면이 없습니다")?;
        if session.task.0.is_some() {
            return Err("도면을 정리하는 중…".to_owned());
        }
        if session.map_epsg != work_epsg {
            return Err("작업 좌표계가 바뀌어 점을 다시 찍고 이동하세요.".to_owned());
        }
        let orig = session.original.clone();
        let expected_file = self.ref_vectors.file_of(&orig.key).ok_or("맞출 도면이 없습니다")?.to_path_buf();
        let current_label = self.left_layers.entries.iter().find(|r| r.layer_key == orig.key).map_or_else(|| orig.label_ko.clone(), |r| r.label_ko.clone());
        let is_save = matches!(purpose, VectorPurpose::Save);
        let dest_dir = if is_save { self.vector_save_dir(&orig, chosen_dir) } else { std::env::temp_dir().join("strata_align_preview") };
        let stem = is_save.then_some(current_label);
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let result = write_aligned_vector_gpkg(&orig.spec, orig.view_epsg, fit, work_epsg, &dest_dir, stem.as_deref());
            if let Err(mpsc::SendError(Ok(out))) = send.send(result) {
                remove_gpkg_files(&out.file);
            }
        });
        if let Some(s) = &mut self.align.vector {
            s.task.0 = Some(VectorTask { receive, expected_file, work_epsg, pairs: self.align.pairs.clone(), purpose });
        }
        if !is_save {
            self.align.applied = false;
        }
        Ok(())
    }

    pub(crate) fn save_align_vector_to_dir(&mut self, chosen_dir: Option<PathBuf>) -> (String, String) {
        if self.align.vector.as_ref().is_some_and(|s| s.snap.has_action() || s.drag.is_some()) {
            return (String::new(), "도면을 정리하는 중…".to_owned());
        }
        if let Some(s) = &mut self.align.vector {
            if let Some(task) = s.task.0.as_mut() {
                if let VectorPurpose::Apply { save } = &mut task.purpose {
                    *save = true;
                    s.pending_save_dir = chosen_dir;
                }
                return (String::new(), "도면을 정리하는 중…".to_owned());
            }
        }
        if self.align.pairs.len() < 2 && !self.align.applied {
            return ("맞추기 — 점을 2곳 이상 찍은 뒤 저장하세요.".to_owned(), "점을 2곳 이상 찍은 뒤 저장하세요.".to_owned());
        }
        match self.start_vector_worker(VectorPurpose::Save, chosen_dir) {
            Ok(()) => (String::new(), "도면을 정리하는 중…".to_owned()),
            Err(why) => (format!("맞춘 결과를 저장하지 못했습니다 — {why}"), why),
        }
    }

    pub(crate) fn restore_vector_layer(&mut self, restore_visibility: bool) {
        let Some(session) = &mut self.align.vector else { return };
        let orig = session.original.clone();
        let old_preview = session.preview.take();
        let need_swap = old_preview.is_some()
            || self.ref_vectors.spec_of(&orig.key).is_none_or(|s| (&s.file, &s.table, &s.look) != (&orig.spec.file, &orig.spec.table, &orig.spec.look));
        let row_label = self.left_layers.entries.iter().find(|r| r.layer_key == orig.key).map(|r| r.label_ko.clone());
        if need_swap && self.ref_vectors.has(&orig.key) {
            let label = row_label.clone().unwrap_or_else(|| orig.label_ko.clone());
            self.show_user_vector_layer(&orig.key, &label, orig.spec);
            if row_label.is_none() { self.left_layers.entries.retain(|r| r.layer_key != orig.key); }
        }
        if let Some(row) = self.left_layers.entries.iter_mut().find(|r| r.layer_key == orig.key) {
            let vis = restore_visibility && orig.visible;
            (row.visible, row.opacity) = (vis, orig.opacity);
            self.home_map.real_survey.layer_visible.insert(row.label_ko.clone(), vis);
        }
        if let Some(p) = old_preview { self.retire_preview(p); }
    }

    pub(crate) fn apply_align_move(&mut self) -> Result<(), String> {
        if self.align.ui_ref().is_some_and(|u| u.snap.has_action() || u.drag.is_some()) {
            return Err("도면을 정리하는 중…".to_owned());
        }
        if self.align.pairs.len() < 2 {
            return Err("점을 2개 이상 찍은 뒤 「이동」을 누르세요".to_owned());
        }
        if self.align.vector.is_some() {
            return self.start_vector_worker(VectorPurpose::Apply { save: false }, None);
        }
        let fit = self.align.report().affine.ok_or("점 배치로 변환을 만들 수 없습니다")?;
        let session = self.align.raster.as_mut().ok_or("맞출 도면이 없습니다")?;
        if session.task.0.is_some() {
            return Err("도면을 정리하는 중…".to_owned());
        }
        let key = session.original.key.clone();
        let expected_file = self.pictures.layers.iter().find(|l| l.key == key).ok_or("맞출 도면이 없습니다")?.file.clone();
        let source = session.original.file.clone();
        let root = self
            .survey_path
            .as_ref()
            .and_then(|p| p.parent())
            .map(std::path::Path::to_path_buf)
            .or_else(|| source.parent().map(std::path::Path::to_path_buf))
            .ok_or("백업 폴더가 없습니다")?
            .join("정합백업");
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let result = strata_engine::create_aligned_raster(&source, &root, [fit.c, fit.a, fit.b, fit.f, fit.d, fit.e], work_epsg)
                .map(|out| Outcome::Applied(out, fit))
                .map_err(|why| why.0);
            if let Err(mpsc::SendError(Ok(Outcome::Applied(out, _)))) = send.send(result) {
                drop(out.restore());
            }
        });
        session.task.0 = Some(Task { receive, expected_file, work_epsg, pairs: self.align.pairs.clone(), purpose: Purpose::Apply { save: false } });
        self.align.applied = false;
        Ok(())
    }

    pub(crate) fn restore_align_originals(&mut self) -> (bool, String) {
        self.align.cancel_target_action();
        if self.align.vector.is_some() {
            if self.align.vector.as_ref().is_some_and(|s| s.task.0.is_some()) {
                return (false, "도면을 정리하는 중…".to_owned());
            }
            if let Some(s) = &mut self.align.vector {
                s.map_epsg = CrsCode::from(self.work_crs).epsg_number();
            }
            self.align.pairs.clear();
            self.align.pending_source = None;
            self.align.applied = false;
            self.align.transform = None;
            self.restore_vector_layer(false);
            return (true, "도면을 맞추기 전 자리로 되돌렸습니다".to_owned());
        }
        let Some(session) = &mut self.align.raster else { return (true, "되돌릴 맞추기가 없습니다".to_owned()) };
        if session.task.0.is_some() {
            return (false, "도면을 정리하는 중…".to_owned());
        }
        let Some(out) = session.result.clone() else {
            self.align.pairs.clear();
            self.align.pending_source = None;
            self.align.applied = false;
            self.align.transform = None;
            return (true, "찍은 점을 지웠습니다. 그림 파일은 아직 바뀌지 않았습니다".to_owned());
        };
        let expected_file = out.file().to_path_buf();
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let source = session.original.file.clone();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || drop(send.send(strata_engine::picture_info(&source).map_err(|why| why.0).map(|_| Outcome::Restored))));
        session.task.0 = Some(Task { receive, expected_file, work_epsg, pairs: self.align.pairs.clone(), purpose: Purpose::Restore });
        (true, "도면을 정리하는 중…".to_owned())
    }

    pub(crate) fn save_align_result(&mut self) -> (String, String) {
        if self.align.vector.is_some() {
            return self.save_align_vector_to_dir(None);
        }
        if self.align.raster.as_ref().is_some_and(|session| session.snap.has_action() || session.drag.is_some()) {
            return (String::new(), "도면을 정리하는 중…".to_owned());
        }
        if let Some(task) = self.align.raster.as_mut().and_then(|session| session.task.0.as_mut()) {
            if let Purpose::Apply { save } = &mut task.purpose {
                *save = true;
            }
            return (String::new(), "도면을 정리하는 중…".to_owned());
        }
        if self.align.pairs.len() < 2 && !self.align.applied {
            return ("맞추기 — 점을 2곳 이상 찍은 뒤 저장하세요.".to_owned(), "점을 2곳 이상 찍은 뒤 저장하세요.".to_owned());
        }
        if self.align.applied {
            let path = self.align.saved_path.clone().unwrap_or_default();
            self.stop_align_session();
            return ("맞춰 두었습니다. 이 도면은 참고용이니 제출할 구역은 그리기로 직접 그리세요.".to_owned(), format!("맞춤 저장: {path}"));
        }
        match self.apply_align_move() {
            Ok(()) => {
                if let Some(task) = self.align.raster.as_mut().and_then(|s| s.task.0.as_mut()) {
                    task.purpose = Purpose::Apply { save: true };
                }
                (String::new(), "도면을 정리하는 중…".to_owned())
            }
            Err(why) => (format!("도면을 옮기지 못했습니다 — {why}"), why),
        }
    }

    pub(crate) fn stop_align_session(&mut self) {
        if self.align.raster.as_ref().is_some_and(|session| session.result.is_none()) {
            self.restore_picture_placement();
        }
        if self.align.vector.as_ref().is_some_and(|session| !session.saved) {
            self.restore_vector_layer(true);
        }
        let pending_view = self.align.pending_view.take();
        self.align.end_session();
        self.align.pending_view = pending_view;
        self.ribbon.sub_toolbar_visible = false;
        self.ribbon.sub_mode = SubToolsMode::None;
        if self.active_tool == MapToolKind::GeorefAlign {
            self.active_tool = MapToolKind::Pan;
        }
        self.drain_retired_previews();
    }

    pub(crate) fn alignable_layer_name(&self) -> Option<String> {
        let sel = self.right_inspector.selected_layer_key.as_deref()?;
        let key = self.left_layers.entries.iter().find(|r| r.layer_key == sel).or_else(|| self.left_layers.entries.iter().find(|r| r.label_ko == sel)).map_or(sel, |r| r.layer_key.as_str());
        if self.pictures.layers.iter().any(|l| l.key == key) {
            return Some(key.to_owned());
        }
        if key.starts_with(USER_PREFIX) && !key.starts_with("user:buffer_") && self.ref_vectors.spec_of(key).is_some_and(|s| matches!(s.look, Look::Points { .. } | Look::Lines { .. } | Look::Polygons { .. })) {
            return Some(key.to_owned());
        }
        None
    }

    pub(crate) fn start_align_session(&mut self, target: &str) {
        self.stop_align_session();
        let retired_previews = std::mem::take(&mut self.align.retired_previews);
        if let Some(raster) = RasterSession::capture(self, target) {
            let key = raster.original.key.clone();
            self.align = AlignSessionState { target_layer: Some(key.clone()), raster: Some(raster), retired_previews, ..Default::default() };
            if let Some(layer) = self.pictures.layers.iter_mut().find(|layer| layer.key == key) { layer.align_pending = true; }
        } else if let Some(vector) = VectorSession::capture(self, target) {
            let key = vector.original.key.clone();
            self.align = AlignSessionState { target_layer: Some(key.clone()), vector: Some(vector), retired_previews, ..Default::default() };
            if let Some(row) = self.left_layers.entries.iter_mut().find(|r| r.layer_key == key) {
                row.visible = false;
                self.home_map.real_survey.layer_visible.insert(row.label_ko.clone(), false);
            }
        } else {
            self.align.retired_previews = retired_previews;
            self.show_status_message("JPG·PNG·DXF 도면을 고르거나, 목록에서 도면을 선택한 뒤 다시 누르세요.");
            return;
        }
        self.active_tab = crate::app_state::MainTab::Map;
        self.ribbon.toggle_sub_mode(SubToolsMode::Align);
        self.active_tool = MapToolKind::GeorefAlign;
        self.status_bar_hint = self.align.status_text();
    }

    pub(crate) fn hide_sub_tools(&mut self) {
        if self.ribbon.sub_mode == SubToolsMode::Align {
            self.stop_align_session();
            return;
        }
        if self.ribbon.sub_mode == SubToolsMode::Draw {
            self.stop_capture_tool();
        }
        self.ribbon.sub_toolbar_visible = false;
        self.ribbon.sub_mode = SubToolsMode::None;
    }
}

#[cfg(test)]
#[path = "align_raster_workflow_tests.rs"]
mod raster_tests;

#[cfg(test)]
#[path = "align_vector_tests.rs"]
mod vector_tests;

#[cfg(test)]
#[path = "align_vector_tests_b.rs"]
mod vector_tests_b;
