//! 주변유적경계 500m·1000m — C++ `runSiteBuffer500/1000`(MainWindowRibbon.cpp:816-839), 쓸 면 레이어 고르기
//! `NearbyHeritageExport::resolveSourceLayer`(NearbyHeritageCollect.cpp:127-142), 경계 만들기
//! `BufferAnalysis::addDistanceRing`(BufferAnalysis.cpp). 도형 셈은 strata-engine(GEOS), 좌표계는 PROJ.
//! Source edits stay in memory; explicit save bakes the result (target/cpp-ref/tests/test_buffer.cpp:166-198).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use strata_engine::Transformer;
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::CrsCode;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::left_layer_panel::LayerTreeEntry;
use crate::real_survey::{
    detect_heritage_dataset_name, spawn_buffer_heritage_worker, BufferHeritageJob, DistanceRing,
    HeritageLayerRef,
};

fn is_polygon_table(t: &SurveyFileTable) -> bool {
    t.geometry_type.to_ascii_uppercase().contains("POLYGON")
}

impl StrataAppState {
    /// resolveSourceLayer — 고른 범례 레이어가 쓸 수 있는 면 레이어면 그것, 아니면 보이는 조사구역, 아니면 처음 쓸 수 있는 조사구역.
    pub(super) fn buffer_source(&self) -> Option<&SurveyFileTable> {
        let usable = |e: &LayerTreeEntry| -> Option<&SurveyFileTable> {
            if e.group != LegendGroup::SurveyData || e.layer_key.starts_with("user:buffer_") {
                return None;
            }
            self.survey_tables.iter().find(|t| t.table == e.layer_key && is_polygon_table(t) && !t.layer.features.is_empty())
        };
        let current = self.right_inspector.selected_layer_key.as_deref();
        if let Some(t) = self.left_layers.entries.iter().filter(|e| Some(e.label_ko.as_str()) == current).find_map(usable) {
            return Some(t);
        }
        let areas: Vec<&LayerTreeEntry> = self.left_layers.entries.iter().filter(|e| e.layer_key == "survey_area").collect();
        areas
            .iter()
            .filter(|e| self.home_map.real_survey.is_layer_visible(&e.label_ko))
            .find_map(|e| usable(e))
            .or_else(|| areas.iter().find_map(|e| usable(e)))
    }

    /// 면들을 작업 좌표계 WKT 로(unionInCrs 의 옮기기). 옮기지 못한 도형은 뺀다.
    /// `None` rejects the source CRS; `Some(empty)` retains valid-source per-feature failure handling
    /// (target/cpp-ref/src/core/BufferAnalysis.cpp:54-87).
    fn work_wkts(&self, t: &SurveyFileTable) -> Option<Vec<String>> {
        let work = strata_types::crs::CrsCode::from(self.work_crs).epsg_number();
        // Owner CRS rule and target/cpp-ref/src/core/BufferAnalysis.cpp:54-78: failed conversion is not identity.
        let source = u32::try_from(t.srs_id).ok()?;
        let tr = if source == work { None } else { Some(strata_engine::Transformer::new(source, work).ok()?) };
        Some(
            t.layer
                .features
                .iter()
                .filter_map(|f| {
                    let parts = wkt_to_parts(&f.wkt_geom).ok().filter(|p| !p.is_empty())?;
                    let parts = match &tr {
                        Some(tr) => crate::checklist_state_geometry::moved(&parts, tr)?,
                        None => parts,
                    };
                    Some(crate::checklist_state_geometry::parts_wkt(&parts))
                })
                .collect(),
        )
    }

    /// `addDistanceRing` — 경계를 만들고 범례 맨 위에 「주변 Nm」·「주변 Nm 거리」를 (다시) 올린다. 실패하면 까닭.
    pub(crate) fn add_distance_ring(&mut self, meters: u32) -> Result<(), &'static str> {
        let Some(src) = self.buffer_source() else { return Err("면 레이어를 먼저 선택하세요") };
        let wkts = self.work_wkts(src).ok_or("선택한 레이어에 도형이 없습니다")?;
        if wkts.is_empty() {
            return Err("선택한 레이어에 도형이 없습니다");
        }
        let lines = strata_engine::distance_rings(&wkts, f64::from(meters)).map_err(|_| "주변 범위를 만들지 못했습니다")?;
        if lines.is_empty() {
            return Err("범위가 너무 작거나 외곽선을 얻지 못했습니다");
        }
        let labels: Vec<[f64; 2]> = lines.iter().filter_map(|l| strata_engine::ring_label_points(l).ok()).flatten().collect();
        if labels.is_empty() {
            return Err("동서남북 거리 글자를 넣지 못했습니다");
        }
        self.install_distance_ring(meters, DistanceRing { crs: self.work_crs, lines, labels });
        // target/cpp-ref/src/core/BufferAnalysis.cpp:258-291: project layer additions are unsaved work.
        self.is_dirty = true;
        Ok(())
    }

    // target/cpp-ref/src/core/BufferAnalysis.cpp:258-291: creation and saved-layer restoration use the same identity.
    pub(crate) fn install_distance_ring(&mut self, meters: u32, ring: DistanceRing) {
        self.home_map.real_survey.distance_rings.insert(meters, ring);
        let title = format!("주변 {meters}m");
        for (key, label) in [(format!("user:buffer_ring_{meters}"), title.clone()), (format!("user:buffer_label_{meters}"), format!("{title} 거리"))] {
            self.left_layers.entries.retain(|e| e.layer_key != key);
            self.home_map.real_survey.layer_visible.insert(label.clone(), true);
            self.left_layers.entries.insert(
                0,
                LayerTreeEntry {
                    layer_key: key,
                    label_ko: label,
                    group: LegendGroup::SurveyData,
                    visible: true,
                    opacity: 1.0,
                    brightness: 0.0,
                    read_only: false,
                    snap_enabled: true,
                    feature_count: 0,
                },
            );
        }
    }

    fn buffer_site_polygons(&self, work_epsg: u32) -> Option<Vec<Vec<Vec<[f64; 2]>>>> {
        let src = self.buffer_source()?;
        let source_epsg = u32::try_from(src.srs_id).ok()?;
        let tr = if source_epsg == work_epsg {
            None
        } else {
            Some(Transformer::new(source_epsg, work_epsg).ok()?)
        };
        let mut polygons = Vec::new();
        for feat in &src.layer.features {
            let Ok(parts) = wkt_to_parts(&feat.wkt_geom) else { continue };
            let moved = match &tr {
                Some(tr) => match crate::checklist_state_geometry::moved(&parts, tr) {
                    Some(m) => m,
                    None => continue,
                },
                None => parts,
            };
            for part in moved {
                if let WkbGeometry::Polygon(rings) = part {
                    polygons.push(rings);
                }
            }
        }
        (!polygons.is_empty()).then_some(polygons)
    }

    fn buffer_heritage_layers(&self) -> Vec<HeritageLayerRef> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for entry in &self.left_layers.entries {
            if !seen.insert(entry.layer_key.clone()) {
                continue;
            }
            let Some(spec) = self.ref_vectors.spec_of(&entry.layer_key) else {
                continue;
            };
            let Some(ds_name) = detect_heritage_dataset_name(&entry.layer_key, &entry.label_ko) else {
                continue;
            };
            out.push((ds_name, entry.label_ko.clone(), spec.file.clone(), spec.table.clone()));
        }
        out
    }

    /// Cancels any in-flight `run_site_buffer` heritage-count worker without blocking the UI thread.
    pub(crate) fn cancel_buffer_heritage(&mut self) {
        if let Some(job) = self.drawing.pdf.1.buffer_heritage.take() {
            job.cancel.store(true, Ordering::Release);
        }
    }

    /// Non-blocking per-frame poll for the async heritage count started by `run_site_buffer`.
    pub(crate) fn poll_buffer_heritage(&mut self, ctx: &egui::Context) {
        let Some(job) = self.drawing.pdf.1.buffer_heritage.take() else {
            return;
        };
        match job.rx.try_recv() {
            Ok(result) => {
                if self.status_left_message() == job.pending_status.as_str() {
                    let msg = match result {
                        Ok(count) => format!(
                            "주변 {}m 경계를 그렸습니다 — 포함 주변유적 {count}곳 (「엑셀 내보내기」로 저장)",
                            job.meters
                        ),
                        Err(_) => format!("주변 {}m 경계를 그렸습니다", job.meters),
                    };
                    self.show_status_message(msg);
                }
                ctx.request_repaint();
            }
            Err(TryRecvError::Empty) => {
                self.drawing.pdf.1.buffer_heritage = Some(job);
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            Err(TryRecvError::Disconnected) => {
                if self.status_left_message() == job.pending_status.as_str() {
                    self.show_status_message(format!("주변 {}m 경계를 그렸습니다", job.meters));
                }
            }
        }
    }

    /// 버퍼 줄 「500m」·「1000m」 — runSiteBuffer500/1000 (`MainWindowRibbon.cpp:816-839`).
    /// Spatial heritage counting runs off the UI thread so large 500m/1km rings never stall frames.
    pub(crate) fn run_site_buffer(&mut self, meters: u32) {
        self.cancel_buffer_heritage();
        match self.add_distance_ring(meters) {
            Ok(()) => {
                let layers = self.buffer_heritage_layers();
                if layers.is_empty() {
                    self.show_status_message(format!("주변 {meters}m 경계를 그렸습니다"));
                    return;
                }
                let work_epsg = CrsCode::from(self.work_crs).epsg_number();
                let Some(site_polygons) = self.buffer_site_polygons(work_epsg) else {
                    self.show_status_message(format!("주변 {meters}m 경계를 그렸습니다"));
                    return;
                };
                let pending_status = format!("주변 {meters}m 경계를 그렸습니다 — 주변유적 확인 중…");
                self.show_status_message(pending_status.clone());
                let cancel = Arc::new(AtomicBool::new(false));
                let rx = spawn_buffer_heritage_worker(
                    site_polygons,
                    layers,
                    work_epsg,
                    f64::from(meters),
                    Arc::clone(&cancel),
                    self.drawing.pdf.1.ui_ctx.clone(),
                );
                self.drawing.pdf.1.buffer_heritage = Some(Box::new(BufferHeritageJob {
                    meters,
                    pending_status,
                    cancel,
                    rx,
                }));
            }
            // C++ 은 알림 창(「주변유적경계」)이다 — 창이 생기기 전까지 상태줄에.
            Err(why) => self.show_status_message(format!("{meters}m 경계를 그리지 못했습니다. {why}")),
        }
    }
}

#[path = "app_state_buffer_excel.rs"]
pub(crate) mod app_state_buffer_excel;

#[cfg(test)]
#[path = "app_state_buffer_tests.rs"]
mod tests;
