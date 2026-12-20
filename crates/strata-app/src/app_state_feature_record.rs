//! 「도형 속성」 열기·저장 — C++ `MainWindow::editFeatureAttributes`(MainWindowEditing.cpp:616-776). 값은 그 도형의 편집 버퍼에
//! 「속성 편집」 한 단계로 쓰고(Ctrl+Z 로 되돌림), 파일에는 「저장」(Ctrl+S)이 쓴다. C++ 의 알림 창(KaUserError·
//! QMessageBox)은 창이 생기기 전까지 상태줄에 쓴다.

use crate::app_state::StrataAppState;
use crate::feature_record::FeatureRecordForm;

impl StrataAppState {
    /// Overlay modals other than the region search result/error modals.
    pub(crate) fn non_search_overlay_modal_open(&self) -> bool {
        // The PDF of the sheet holds the app while it is made (KaDrawingPdfProgress.cpp:14 ApplicationModal).
        self.drawing.pdf.0.is_some()
            // target/cpp-ref/src/app/MainWindowSession.cpp:1186-1193: save-before question is modal too.
            || self.save_before.is_some()
            // target/cpp-ref/src/app/KaClosePrompt.cpp:52-56: close confirmation owns input too.
            || self.close_prompt_open
            || self.layer_set_question_open()
            || self.home_map.feature_form.is_some()
            || self.home_map.survey_area_setup.is_some()
            || self.home_map.feature_record.is_some()
            || self.home_map.rename_layer.is_some()
            || self.field_error.is_some()
            || self.home_map.drawn_erase.is_some()
            || self.home_map.merge_ask.is_some()
            || self.home_map.real_survey.trench_replace_ask.is_some()
            // target/cpp-ref/src/app/MainWindowEditing.cpp:365-404,1491-1497, MainWindowOffline.cpp:239-297:
            // layer context menu confirmation/picker dialogs are modal too.
            || self.layer_menu_overlay_open()
            // QInputDialog and QMessageBox questions of the sheet (target/cpp-ref/src/app/KaDrawingStudioSheets.cpp:81-115,160-165).
            || self.drawing.sheet_ask.is_some()
            || self.more_menu_overlay_open()
    }

    /// Higher-priority overlay/confirmation modals outside `self.modals.active`.
    pub(crate) fn overlay_modal_open(&self) -> bool {
        self.non_search_overlay_modal_open()
            // Search result / error modals (target/cpp-ref/src/app/MainWindow.cpp:2801-2806).
            || !self.ribbon.app_bar.search_results_modal.is_empty()
            || self.ribbon.app_bar.search_error_modal.is_some()
    }

    /// True when any overlay or blocking modal outside region search results/errors owns Escape.
    pub(crate) fn non_search_modal_open(&self) -> bool {
        self.non_search_overlay_modal_open()
            || self
                .modals
                .active
                .is_some_and(crate::dialogs_modal::ActiveModalDialog::is_blocking_modal)
    }

    /// C++ 모달 창(조사구역 설정·이름·번호·도형 속성·블로킹 ActiveModalDialog)이 열려 있는가.
    pub(crate) fn modal_window_open(&self) -> bool {
        self.overlay_modal_open()
            || self
                .modals
                .active
                .is_some_and(crate::dialogs_modal::ActiveModalDialog::is_blocking_modal)
    }

    /// 그 표의 도형 `fid` 로 창을 연다.
    pub(crate) fn open_feature_record(&mut self, table: &str, fid: i64) {
        // 카드에 적던 글을 먼저 쓴다 — 창은 연 때의 값을 저장 때 모든 칸에 다시 쓰므로 그 글이 지워지지 않게.
        self.commit_card_typing();
        let name = self.left_layers.entries.iter().find(|e| e.layer_key == table).map(|e| e.label_ko.clone()).unwrap_or_default();
        let Some(t) = self.survey_tables.iter().find(|t| t.table == table) else { return };
        match FeatureRecordForm::new(t, fid, &name) {
            Ok(form) => self.home_map.feature_record = Some(form),
            Err(text) => self.show_status_message(text.to_owned()),
        }
    }

    /// 「취소」 — 아무것도 바꾸지 않는다.
    pub(crate) fn cancel_feature_record(&mut self) {
        self.home_map.feature_record = None;
    }

    /// 「저장」 — 모든 칸을 검사한 뒤(나쁜 숫자면 아무것도 바꾸지 않음) 값과 updated_at(touch)을 한 단계로 쓴다.
    pub(crate) fn save_feature_record(&mut self) {
        let Some(form) = self.home_map.feature_record.take() else { return };
        let Some(idx) = self.survey_tables.iter().position(|t| t.table == form.table) else { return };
        let t = &self.survey_tables[idx];
        let mut values = match form.values(t) {
            Ok(values) => values,
            Err(w) => {
                // KaUserError::warn — the three-part window, and the same words on the status line.
                self.warn_field(crate::app_state::user_error::FieldError::warn(&w.title, &w.text, &w.detail, &w.action));
                self.show_status_message(format!("{} {} {}", w.text, w.detail, w.action));
                return;
            }
        };
        if let Some((col, _)) = t.columns.iter().find(|(c, _)| c.eq_ignore_ascii_case("updated_at")) {
            values.push((col.clone(), Some(crate::feature_form::now_text())));
        }
        if !self.survey_tables[idx].layer.change_attributes(form.fid, &values) {
            // KaEditErrors::show(「속성을 바꾸지 못했습니다.」) — 그 사이 도형이 없어졌을 때.
            self.show_status_message("속성을 바꾸지 못했습니다. 같은 파일을 연 다른 프로그램을 닫은 뒤 다시 저장하세요.".to_owned());
            return;
        }
        self.redo_tables.clear();
        self.undo_tables.push(crate::app_state_layer_remove::UndoStep::Table(form.table.clone()));
        self.is_dirty = true;
        self.after_layer_edit(&form.table);
        self.show_status_message(format!(
            "속성을 바꿨습니다: {} (#{}). Ctrl+Z로 되돌리고, 「저장」(Ctrl+S)으로 파일에 씁니다.",
            form.layer_name, form.fid
        ));
    }
}

#[cfg(test)]
#[path = "app_state_feature_record_tests.rs"]
mod tests;
