//! Easy-draw mode (`target/cpp-ref/src/app/MainWindowEditing.cpp:1035-1085`,
//! `target/cpp-ref/src/core/LayerOps.cpp:1917-1944`).

use std::time::{SystemTime, UNIX_EPOCH};

use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::CrsCode;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::left_layer_panel::LayerTreeEntry;

pub(crate) const EASY_DRAW_NAME: &str = "쉽게그리기";
pub(crate) const EASY_DRAW_NO_SURVEY_MSG: &str = "먼저 「새 조사」로 저장 위치를 만드세요.";
pub(crate) const EASY_DRAW_STATUS_MSG: &str =
    "쉽게그리기 — 꼭짓점에 대면 바로, 선 위에서는 잠깐 멈추면 점이 찍힙니다. 우클릭·Enter로 완료";

impl StrataAppState {
    fn next_user_poly_key(&self) -> String {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let base = format!("user_poly_{ms}");
        if !self.survey_tables.iter().any(|t| t.table == base)
            && !self.left_layers.entries.iter().any(|e| e.layer_key == base)
        {
            return base;
        }
        let mut suffix = 1usize;
        loop {
            let candidate = format!("{base}_{suffix}");
            if !self.survey_tables.iter().any(|t| t.table == candidate)
                && !self
                    .left_layers
                    .entries
                    .iter()
                    .any(|e| e.layer_key == candidate)
            {
                return candidate;
            }
            suffix += 1;
        }
    }

    /// Start easy-draw mode: ensure snap is on, reuse or create the `쉽게그리기` user polygon
    /// layer in `self.work_crs`, enter polygon capture, and emit the exact C++ status message.
    pub(crate) fn start_easy_draw(&mut self) {
        // target/cpp-ref/src/app/MainWindowEditing.cpp:1037-1043
        self.home_map.cad.snap_enabled = true;
        if self.survey_path.is_none() {
            self.show_status_message(EASY_DRAW_NO_SURVEY_MSG);
            return;
        }
        // target/cpp-ref/src/app/MainWindowEditing.cpp:1045-1055
        let existing = self
            .left_layers
            .entries
            .iter()
            .find(|e| {
                e.label_ko == EASY_DRAW_NAME
                    && e.layer_key.starts_with("user_poly")
                    && self.survey_tables.iter().any(|t| t.table == e.layer_key)
            })
            .map(|e| e.layer_key.clone());

        let key = existing.unwrap_or_else(|| {
            // target/cpp-ref/src/core/LayerOps.cpp:1932-1944
            let key = self.next_user_poly_key();
            let srs_id = i32::try_from(CrsCode::from(self.work_crs).epsg_number()).unwrap_or(5187);
            let columns = vec![
                ("uid".to_owned(), "TEXT".to_owned()),
                ("kind".to_owned(), "TEXT".to_owned()),
                ("period".to_owned(), "TEXT".to_owned()),
                ("note".to_owned(), "TEXT".to_owned()),
                ("created_at".to_owned(), "TEXT".to_owned()),
                ("updated_at".to_owned(), "TEXT".to_owned()),
            ];
            let mut layer = LayerEditBuffer::default();
            layer.visible = true;
            self.survey_tables.push(SurveyFileTable {
                table: key.clone(),
                srs_id,
                geometry_type: "POLYGON".to_owned(),
                columns,
                baseline: Vec::new(),
                layer,
            });
            self.left_layers.entries.insert(
                0,
                LayerTreeEntry {
                    layer_key: key.clone(),
                    label_ko: EASY_DRAW_NAME.to_owned(),
                    group: LegendGroup::SurveyData,
                    visible: true,
                    opacity: 1.0,
                    brightness: 0.0,
                    read_only: false,
                    snap_enabled: true,
                    feature_count: 0,
                },
            );
            key
        });

        // target/cpp-ref/src/app/MainWindowEditing.cpp:1072-1080
        self.begin_edit_layer(&key, EASY_DRAW_NAME);
        self.draw_sketch.easy_draw = true;
        self.draw_sketch.clear_dwell();
        self.home_map.cad.snap_enabled = true;
        self.show_status_message(EASY_DRAW_STATUS_MSG);
    }
}

#[cfg(test)]
#[path = "easy_draw_tests.rs"]
mod tests;
