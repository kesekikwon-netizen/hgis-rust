//! 조사 레이어 면적 — C++ `MeasureOps::geometryAreaSquareMeters`(타원체 없음: 레이어 좌표계의 평면 넓이),
//! `showLayerAreaSummary`(MainWindowContextMenus.cpp:450-481), 시굴격자가 덮을 조사구역 고르기
//! `trenchFillFromSurveyLayer`·`TrenchGridGenerator::pickAutoFillArea`(MainWindow.cpp:1780-1798,
//! TrenchGridGenerator.cpp:170-228). 도형은 열어 둔 표의 편집 버퍼(저장 안 한 것 포함)에서 읽는다.

use std::cell::RefCell;
use std::collections::HashMap;

use strata_storage::edit_buffer::{FeatureRecord, FeatureSnapshot};
use strata_storage::survey_gpkg_read::SurveyFileTable;

use crate::app_state::StrataAppState;

struct TrenchAreaCache {
    snapshot: FeatureSnapshot,
    selected: Vec<i64>,
    area_m2: f64,
}

thread_local! {
    static TRENCH_AREA_CACHE: RefCell<Option<TrenchAreaCache>> = const { RefCell::new(None) };
    static LAYER_AREA_CACHE: RefCell<HashMap<String, (u64, f64)>> = RefCell::new(HashMap::new());
}

/// 도형 하나의 평면 넓이(면이 아니거나 비었으면 0).
pub(crate) fn feature_area_m2(f: &FeatureRecord) -> f64 {
    if f.wkt_geom.trim().is_empty() {
        return 0.0;
    }
    strata_engine::wkt_area(&f.wkt_geom).map_or(0.0, f64::abs)
}

/// Cached per-table planar area keyed by table name and monotonic `SharedFeatureRows::revision()`.
fn layer_area_m2(t: &SurveyFileTable) -> f64 {
    let rev = t.layer.features.revision();
    if let Some(area) = LAYER_AREA_CACHE.with(|c| {
        c.try_borrow().ok().and_then(|m| m.get(&t.table).filter(|(r, _)| *r == rev).map(|(_, a)| *a))
    }) {
        return area;
    }
    let area: f64 = t.layer.features.iter().map(feature_area_m2).sum();
    LAYER_AREA_CACHE.with(|c| {
        if let Ok(mut m) = c.try_borrow_mut() {
            if m.len() >= 64 && !m.contains_key(&t.table) {
                m.clear();
            }
            m.insert(t.table.clone(), (rev, area));
        }
    });
    area
}

/// QLocale(한국어) `%L1` 의 소수 둘 — 천 단위 쉼표.
pub(crate) fn grouped2(v: f64) -> String {
    let s = format!("{:.2}", v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((s.as_str(), "00"));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out}.{frac}", if v < 0.0 { "-" } else { "" })
}

impl StrataAppState {
    /// 범례 이름의 조사 표.
    fn table_for_label(&self, label: &str) -> Option<&SurveyFileTable> {
        let key = self.left_layers.entries.iter().find(|e| e.label_ko == label).map(|e| e.layer_key.as_str())?;
        self.survey_tables.iter().find(|t| t.table == key)
    }

    /// `LayerOps::findByLayerKey(project, "survey_area")` — 첫 조사구역 표.
    fn survey_area_table(&self) -> Option<&SurveyFileTable> {
        let key = self.left_layers.entries.iter().find(|e| e.layer_key == "survey_area").map(|e| e.layer_key.as_str())?;
        self.survey_tables.iter().find(|t| t.table == key)
    }

    /// 「면적 확인」·「면적·조사 비율 확인」 글. 조사 표가 아니면 None.
    pub(crate) fn layer_area_summary(&self, label: &str, show_ratio: bool) -> Option<String> {
        let t = self.table_for_label(label)?;
        let area = layer_area_m2(t);
        let mut text = format!("{label}\n도형 {}개 · 합계 면적 {} ㎡", t.layer.features.len(), grouped2(area));
        if show_ratio {
            let survey = self.survey_area_table().map_or(0.0, layer_area_m2);
            if survey > 0.0 && survey.is_finite() {
                text.push_str(&format!(
                    "\n전체 조사구역 면적 합계 대비 {}%\n(면이 겹치면 겹친 부분도 합계에 포함됩니다.)",
                    grouped2(100.0 * area / survey)
                ));
            } else {
                text.push_str("\n비율을 보려면 조사구역을 먼저 그려 주세요.");
            }
        }
        Some(text)
    }

    /// 시굴격자가 덮을 조사구역의 넓이 — 첫 조사구역 표에서 pickAutoFillArea. 조사구역이 없으면 0.
    /// `FeatureSnapshot::same_revision` + 선택 fid 집합으로 프레임당 반복 union 계산을 피한다.
    pub(crate) fn trench_survey_area_m2(&self) -> f64 {
        let Some(t) = self.survey_area_table() else {
            TRENCH_AREA_CACHE.with(|c| {
                if let Ok(mut slot) = c.try_borrow_mut() {
                    *slot = None;
                }
            });
            return 0.0;
        };
        let mut selected: Vec<i64> = self
            .all_selected()
            .into_iter()
            .filter(|(table, _)| table == &t.table)
            .map(|(_, fid)| fid)
            .collect();
        selected.sort_unstable();
        selected.dedup();
        let snapshot = t.layer.snapshot();
        if let Some(cached) = TRENCH_AREA_CACHE.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|slot| slot.as_ref().filter(|e| e.snapshot.same_revision(&snapshot) && e.selected == selected).map(|e| e.area_m2))
        }) {
            return cached;
        }
        let area_m2 = pick_auto_fill_area_m2(&t.layer.features, &selected);
        TRENCH_AREA_CACHE.with(|c| {
            if let Ok(mut slot) = c.try_borrow_mut() {
                *slot = Some(TrenchAreaCache { snapshot, selected, area_m2 });
            }
        });
        area_m2
    }
}

/// `TrenchGridGenerator::pickAutoFillArea`(useAll = false)의 넓이 — 도형이 있는 조사구역 가운데 고른 것들(없거나
/// 하나도 안 맞으면 fid 가 가장 큰 하나)을 합친 넓이. 저장 안 한 도형의 음수 fid 는 「가장 큰 fid」가 되지 않는다(C++ 그대로).
pub(crate) fn pick_auto_fill_area_m2(features: &[FeatureRecord], selected: &[i64]) -> f64 {
    let valid: Vec<&FeatureRecord> = features.iter().filter(|f| !f.wkt_geom.trim().is_empty()).collect();
    let mut used: Vec<&FeatureRecord> = valid.iter().filter(|f| selected.contains(&f.fid)).copied().collect();
    if used.is_empty() {
        used.extend(valid.iter().max_by_key(|f| f.fid).copied());
    }
    let wkts: Vec<String> = used.iter().map(|f| f.wkt_geom.clone()).collect();
    strata_engine::union_area(&wkts).unwrap_or(0.0)
}

#[cfg(test)]
#[path = "survey_measure_tests.rs"]
mod tests;
