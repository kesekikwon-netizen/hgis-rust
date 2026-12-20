//! `dialogs_modal` 에서 옮긴 대화상자 묶음: ExportSubmitPackage.
//!
//! 분할 전에는 `render_active_modal_dialogs` 의 match arm 이었다.

use std::sync::Arc;

use strata_check_export::checklist_engine::{CheckResult, ChecklistEngine};
use crate::app_state::StrataAppState;
use crate::dialogs_modal::render_strata_modal_header;
use eframe::egui::{self, Color32, Pos2, Stroke};
use crate::modal_export_table::paint_export_submit_table;
use crate::modal_export_footer::paint_export_submit_footer;

#[derive(Debug, Clone)]
pub(crate) struct ChecklistSnapshot {
    pub(crate) engine_title: String,
    pub(crate) results: Vec<CheckResult>,
    pub(crate) err_cnt: usize,
    pub(crate) warn_cnt: usize,
    pub(crate) pass_cnt: usize,
    pub(crate) status_txt: String,
    pub(crate) summary_txt: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ChecklistCache {
    pub(crate) key: u64,
    pub(crate) snapshot: Arc<ChecklistSnapshot>,
    #[cfg(test)]
    pub(crate) eval_count: usize,
}

struct Fnv64(u64);

impl Fnv64 {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
        self.0 ^= 0xff;
        self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
}

fn checklist_revision_key(app: &StrataAppState) -> u64 {
    let mut h = Fnv64::new();
    h.u64(u64::from(app.work_crs.epsg_code()));
    h.u64(u64::from(app.is_dirty));
    let rs = &app.home_map.real_survey;
    h.u64(u64::from(rs.heritage_polys.is_empty()));
    h.u64(u64::from(rs.survey_rings.is_empty()));
    h.u64(u64::from(rs.is_layer_visible("조사구역")));
    h.u64(u64::from(rs.trenches.is_empty()));
    h.u64(u64::from(rs.is_layer_visible("시굴격자")));
    h.u64(u64::from(app.home_map.scene.polygons.is_empty()));
    h.u64(app.modals.checklist_recheck_nonce);
    if let Some(p) = &app.survey_path {
        h.bytes(p.to_string_lossy().as_bytes());
    }
    let s = &app.drawing.sheet;
    h.u64(u64::from(app.drawing.user_composed));
    h.u64(s.width_mm.to_bits());
    h.u64(s.height_mm.to_bits());
    h.u64(u64::from(s.scale_denominator));
    h.u64(s.map_frame.x_mm.to_bits());
    h.u64(s.map_frame.y_mm.to_bits());
    h.u64(s.map_frame.width_mm.to_bits());
    h.u64(s.map_frame.height_mm.to_bits());
    h.u64(u64::from(s.legend_visible));
    match app.drawing.sheet_center {
        Some([cx, cy]) => {
            h.u64(1);
            h.u64(cx.to_bits());
            h.u64(cy.to_bits());
        }
        None => {
            h.u64(0);
            h.u64(app.home_map.viewport.center_xy[0].to_bits());
            h.u64(app.home_map.viewport.center_xy[1].to_bits());
        }
    }
    h.u64(app.drawing.removed_items.len() as u64);
    for &item in &app.drawing.removed_items {
        h.u64(item as u64);
    }
    for e in &app.left_layers.entries {
        let is_survey = e.group == strata_types::schema::LegendGroup::SurveyData
            || crate::checklist_state::DOMAIN_KEYS.contains(&e.layer_key.as_str());
        let is_heritage = e.layer_key.starts_with(crate::heritage_run::KEY_PREFIX);
        if is_survey || is_heritage {
            h.bytes(e.layer_key.as_bytes());
            h.bytes(e.label_ko.as_bytes());
            h.u64(u64::from(rs.is_layer_visible(&e.label_ko)));
            h.u64(u64::from(app.ref_vectors.has(&e.layer_key)));
        }
    }
    for t in &app.survey_tables {
        h.bytes(t.table.as_bytes());
        h.u64(t.srs_id as u64);
        h.u64(t.columns.len() as u64);
        for (col_name, col_type) in &t.columns {
            h.bytes(col_name.as_bytes());
            h.bytes(col_type.as_bytes());
        }
        h.u64(t.layer.features.len() as u64);
        for f in &t.layer.features {
            h.u64(f.fid as u64);
            h.bytes(f.wkt_geom.as_bytes());
            for (k, v) in &f.attributes {
                h.bytes(k.as_bytes());
                h.bytes(v.as_bytes());
            }
        }
    }
    h.0
}

pub(crate) fn cached_checklist_snapshot(app: &mut StrataAppState) -> Arc<ChecklistSnapshot> {
    let key = checklist_revision_key(app);
    if let Some(cache) = app.modals.checklist_cache.as_ref().filter(|c| c.key == key) {
        return Arc::clone(&cache.snapshot);
    }
    #[cfg(test)]
    let prev_evals = app.modals.checklist_cache.as_ref().map_or(0, |c| c.eval_count);
    let state_json = app.checklist_state();
    let engine = ChecklistEngine::with_default_rules();
    let results = engine.evaluate(&state_json);
    let snapshot = Arc::new(ChecklistSnapshot {
        engine_title: engine.title().to_owned(),
        err_cnt: ChecklistEngine::failed_count(&results, "error"),
        warn_cnt: ChecklistEngine::failed_count(&results, "warn"),
        pass_cnt: ChecklistEngine::passed_count(&results),
        status_txt: ChecklistEngine::status_bar_text(&results),
        summary_txt: ChecklistEngine::summary_text(&results),
        results,
    });
    app.modals.checklist_cache = Some(ChecklistCache {
        key,
        snapshot: Arc::clone(&snapshot),
        #[cfg(test)]
        eval_count: prev_evals + 1,
    });
    snapshot
}

pub(crate) fn render_export_submit_package(app: &mut StrataAppState, ctx: &egui::Context, open: &mut bool) {
    let full = ctx.screen_rect();
    // screen_rect is already in logical points, so dividing by the native
    // scale again shrank the modal on 150% displays (Task D5).
    let (vis_w, vis_h) = (full.width(), full.height());
    let modal_w = 820.0_f32.min((vis_w - 40.0).max(640.0));
    let modal_h = 540.0_f32.min((vis_h - 60.0).max(420.0));
    let modal_pos = Pos2::new(
        ((vis_w - modal_w) * 0.5).max(16.0),
        ((vis_h - modal_h) * 0.5).max(24.0),
    );
    egui::Window::new("ka_modal_submit")
        .title_bar(false)
        .resizable(false)
        .fixed_pos(modal_pos)
        .fixed_size([modal_w, modal_h])
        .show(ctx, |ui| {
        ui.set_width(modal_w - 24.0);
        ui.set_max_width(modal_w - 24.0);
        render_strata_modal_header(ui, "검수·제출 - Strata", open);
        // KaSubmitDialog 을 열 때 ProjectStateBuilder::fromProject — 개정 키가 바뀔 때만 다시 판정한다(PERF-08).
        let snap = cached_checklist_snapshot(app);
        let err_cnt = snap.err_cnt;
        let warn_cnt = snap.warn_cnt;
        let pass_cnt = snap.pass_cnt;
        let status_txt = snap.status_txt.as_str();
        let results = snap.results.as_slice();

        // KaSubmitDialogPlate.cpp:12-62, 73-94 — 상단 헤드라인 + 3개 카운트 박스(오류 / 주의 / 통과)
        let headline = if err_cnt > 0 {
            format!("오류 {err_cnt}건을 확인하세요 ({status_txt})")
        } else if warn_cnt > 0 {
            format!("오류가 없습니다 ({status_txt})")
        } else {
            "오류와 주의 항목이 없습니다".to_owned()
        };
        ui.label(
            egui::RichText::new(headline)
                .size(15.5)
                .strong()
                .color(Color32::from_rgb(20, 20, 19)),
        );
        ui.label(
            egui::RichText::new(format!(
                "{} · 고치지 않아도 꾸러미는 만들 수 있고, README_submit.txt에 적힙니다.",
                snap.engine_title
            ))
            .size(11.5)
            .color(Color32::from_rgb(94, 93, 89)),
        );
        ui.add_space(4.0);
        ui.columns(3, |cols| {
            for (ci, (lbl, cnt, bg, fg)) in [
                (
                    "오류",
                    err_cnt,
                    Color32::from_rgb(254, 242, 242),
                    Color32::from_rgb(185, 28, 28),
                ),
                (
                    "주의",
                    warn_cnt,
                    Color32::from_rgb(255, 251, 235),
                    Color32::from_rgb(180, 83, 9),
                ),
                (
                    "통과",
                    pass_cnt,
                    Color32::from_rgb(240, 253, 244),
                    Color32::from_rgb(21, 128, 61),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0, fg))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(&mut cols[ci], |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(lbl).size(12.0).strong().color(fg));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(egui::RichText::new("건").size(11.5).color(fg));
                                ui.label(
                                    egui::RichText::new(format!("{cnt}"))
                                        .size(17.0)
                                        .strong()
                                        .color(fg),
                                );
                            });
                        });
                    });
            }
        });

        ui.add_space(4.0);
        // KaSubmitDrawingStrip.cpp:9-12 — 필수 도면 4종(조사구역도·유적위치도·유구배치도·개별유구실측도) 상태 띠
        egui::Frame::NONE
            .fill(Color32::from_rgb(240, 238, 230))
            .stroke(Stroke::new(1.0, Color32::from_rgb(194, 192, 182)))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("필수 도면 4종:")
                            .size(11.0)
                            .strong()
                            .color(Color32::from_rgb(45, 44, 40)),
                    );
                    for (rule_id, name_ko) in [
                        ("REQ_DRAWING_SURVEY_AREA", "조사구역도"),
                        ("REQ_DRAWING_SITE_LOCATION", "유적위치도"),
                        ("REQ_DRAWING_FEATURE_PLAN", "유구배치도"),
                        ("REQ_DRAWING_FEATURE_DETAIL", "개별유구실측도"),
                    ] {
                        let ok = results
                            .iter()
                            .find(|r| r.id == rule_id)
                            .is_some_and(|r| r.passed);
                        let (tag_txt, col) = if ok {
                            (format!("● {name_ko} ({rule_id})"), Color32::from_rgb(21, 128, 61))
                        } else {
                            (format!("▲ {name_ko} 없음 ({rule_id})"), Color32::from_rgb(122, 90, 0))
                        };
                        ui.colored_label(col, egui::RichText::new(tag_txt).size(10.5).strong());
                        ui.separator();
                    }
                });
            });

        ui.add_space(4.0);
        let has_banner = app.submit_phase.is_some() || app.modals.submit_result_banner.is_some();
        let table_h = if has_banner {
            (modal_h - 320.0).clamp(110.0, 210.0)
        } else {
            (modal_h - 260.0).clamp(150.0, 280.0)
        };
        paint_export_submit_table(app, ui, modal_w, table_h, &snap);
        paint_export_submit_footer(app, ui, open,
            status_txt,
        );
        });
}
