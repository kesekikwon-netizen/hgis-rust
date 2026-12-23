//! One-click merged survey-area EPSG:5179 ESRI Shapefile export (`검수·제출`, `→ 제출 5179`, `Ctrl+E`).
//!
//! Owner decision 2026-12-22: replaces the multi-step review modal on direct click with automatic
//! GEOS dissolve (`make_valid` + `unary_union`) of all visible drawn survey-area polygons into one
//! unified feature (`POLYGON` / `MULTIPOLYGON`), PROJ-reprojected to EPSG:5179 and written atomically.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use strata_engine::{
    dissolve_polygons_wkt, export_memory_layer_to_epsg5179_shp_cancellable, reproject_polygon_wkt,
    MemoryFeature, MemoryFieldDef, MemoryFieldKind, MemoryGeomType, MemoryLayerExport, MemoryValue,
    SubmitEncoding, Transformer,
};
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::submit_package_run::folder_name_part;
use crate::survey_area_setup::is_survey_area_key;

use super::export5179::{
    is_export5179_running, native_path, report_export_failure, target_conflicts_with_loaded,
    RepaintOnDrop,
};
use super::ui_state::{with_ui_state, Export5179JobState, Export5179Outcome};

const NO_SURVEY_AREA_MSG: &str = "내보낼 조사구역이 없습니다. 먼저 조사구역을 그려 주세요.";
const ALREADY_RUNNING_MSG: &str =
    "이미 EPSG:5179 SHP 내보내기를 실행하고 있습니다. 끝난 뒤 다시 시도하세요.";
const MERGED_CANCELLED_MSG: &str = "조사구역 EPSG:5179 내보내기가 취소되었습니다.";
const DBF_TEXT_MAX_BYTES: usize = 254;

struct MergedSurveySnapshot {
    work_epsg: u32,
    polygons: Vec<(u32, String)>,
    survey_name: String,
    site_name: String,
    note: String,
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes { return s.to_owned(); }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) { end -= 1; }
    s[..end].to_owned()
}

fn ring_to_polygon_wkt(pts: &[[f64; 2]]) -> Option<String> {
    if pts.len() < 3 || pts.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) { return None; }
    let mut ring: Vec<[f64; 2]> = pts.to_vec();
    if ring.first() != ring.last() { ring.push(ring[0]); }
    if ring.len() < 4 { return None; }
    let body = ring.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(", ");
    Some(format!("POLYGON (({body}))"))
}

fn scoped_metadata_draft(app: &StrataAppState, table_name: &str, fid: i64) -> Option<BTreeMap<String, String>> {
    let card = app.home_map.card.as_ref().filter(|c| c.table == table_name && c.fid == fid)?;
    if app.home_map.card_drafts.is_empty() { return None; }
    let table = app.survey_tables.iter().find(|t| t.table == table_name)?;
    let feat = table.layer.features.iter().find(|f| f.fid == card.fid)?;
    let mut attrs = feat.attributes.clone();
    for field in ["survey_name", "site_name", "note"] {
        if let Some(text) = app.home_map.card_drafts.get(field) {
            if let Ok(Some(changes)) = crate::feature_card::card_value(table, card.fid, field, text) {
                for (col, val) in changes {
                    if let Some(v) = val { attrs.insert(col, v); } else { attrs.remove(&col); }
                }
            }
        }
    }
    Some(attrs)
}

fn first_attr(attrs: &BTreeMap<String, String>, key: &str) -> Option<String> {
    attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn collect_survey_snapshot(app: &StrataAppState) -> Result<MergedSurveySnapshot, String> {
    let work_epsg = CrsCode::from(app.work_crs).epsg_number();
    Transformer::new(work_epsg, 5179)
        .map_err(|e| format!("작업 좌표계(EPSG:{work_epsg})를 EPSG:5179로 변환할 수 없습니다: {}", e.0))?;
    let (mut polygons, mut survey_name, mut site_name, mut note) = (Vec::new(), String::new(), String::new(), String::new());
    let has_legend = !app.left_layers.entries.is_empty();

    for table in app.survey_tables.iter().filter(|t| is_survey_area_key(&t.table)) {
        let visible = match app.left_layers.entries.iter().find(|e| e.layer_key == table.table) {
            Some(e) => app.home_map.real_survey.is_layer_visible(&e.label_ko),
            None => !has_legend,
        };
        if !visible || table.layer.features.is_empty() { continue; }
        let src_epsg = u32::try_from(table.srs_id).ok().filter(|&c| c > 0)
            .ok_or_else(|| format!("「{}」 레이어의 좌표계를 확인할 수 없습니다.", table.table))?;
        if src_epsg != work_epsg {
            Transformer::new(src_epsg, work_epsg)
                .map_err(|e| format!("「{}」 좌표계(EPSG:{src_epsg})를 변환할 수 없습니다: {}", table.table, e.0))?;
        }
        for feat in &table.layer.features {
            let trimmed = feat.wkt_geom.trim();
            if trimmed.is_empty() { continue; }
            polygons.push((src_epsg, trimmed.to_owned()));
            let draft_attrs = scoped_metadata_draft(app, &table.table, feat.fid);
            let attrs = draft_attrs.as_ref().unwrap_or(&feat.attributes);
            if survey_name.is_empty() { if let Some(v) = first_attr(attrs, "survey_name") { survey_name = v; } }
            if site_name.is_empty() { if let Some(v) = first_attr(attrs, "site_name") { site_name = v; } }
            if note.is_empty() { if let Some(v) = first_attr(attrs, "note") { note = v; } }
        }
    }
    if polygons.is_empty() {
        if app.home_map.real_survey.is_layer_visible("조사구역") {
            polygons.extend(app.home_map.real_survey.survey_rings.iter().filter_map(|r| ring_to_polygon_wkt(r)).map(|w| (work_epsg, w)));
        }
        for poly in app.home_map.scene.polygons.iter().filter(|p| is_survey_area_key(&p.layer_key)) {
            if let Some(wkt) = ring_to_polygon_wkt(&poly.world_pts) { polygons.push((work_epsg, wkt)); }
        }
    }
    if polygons.is_empty() { return Err(NO_SURVEY_AREA_MSG.to_owned()); }
    if survey_name.is_empty() {
        if let Some(stem) = app.survey_path.as_ref().and_then(|p| p.file_stem()) {
            survey_name = stem.to_string_lossy().trim().to_owned();
        }
    }
    Ok(MergedSurveySnapshot { work_epsg, polygons, survey_name, site_name, note })
}

pub(crate) fn default_merged_survey_5179_filename(survey_name: &str) -> String {
    let part = folder_name_part(survey_name);
    if part.is_empty() { "조사구역_5179.shp".to_owned() }
    else if part.ends_with("조사구역") { format!("{part}_5179.shp") }
    else { format!("{part}_조사구역_5179.shp") }
}

fn pick_merged_survey_target(app: &StrataAppState, survey_name: &str) -> Option<PathBuf> {
    if let Some(path) = &app.convert_5179_target_override { return Some(path.clone()); }
    if cfg!(test) { return None; }
    rfd::FileDialog::new()
        .set_title("조사구역 병합 EPSG:5179 SHP 저장")
        .set_directory(app.preferred_survey_dir())
        .set_file_name(default_merged_survey_5179_filename(survey_name))
        .add_filter("ESRI Shapefile (*.shp)", &["shp"])
        .save_file()
}

fn run_merged_survey_worker(snap: MergedSurveySnapshot, target: PathBuf, cancel: Arc<AtomicBool>) -> Export5179Outcome {
    let layer_name = "조사구역 (병합)".to_owned();
    let src_count = snap.polygons.len();
    let work = || -> Result<(PathBuf, u64, String), String> {
        let mut work_wkts = Vec::with_capacity(src_count);
        for (src_epsg, wkt) in &snap.polygons {
            if cancel.load(Ordering::Relaxed) { return Err(MERGED_CANCELLED_MSG.to_owned()); }
            let carried = if *src_epsg == snap.work_epsg { wkt.clone() }
            else { reproject_polygon_wkt(wkt, *src_epsg, snap.work_epsg).map_err(|e| e.0)? };
            work_wkts.push(carried);
        }
        if cancel.load(Ordering::Relaxed) { return Err(MERGED_CANCELLED_MSG.to_owned()); }
        let (merged_wkt, area_m2, part_cnt) = dissolve_polygons_wkt(&work_wkts).map_err(|e| e.0)?;
        let geom_type = if part_cnt > 1 { MemoryGeomType::MultiPolygon } else { MemoryGeomType::Polygon };
        let opt_text = |s: &str| {
            let t = truncate_utf8_bytes(s.trim(), DBF_TEXT_MAX_BYTES);
            if t.is_empty() { MemoryValue::Null } else { MemoryValue::Text(t) }
        };
        let fields = vec![
            MemoryFieldDef { name: "fid".to_owned(), kind: MemoryFieldKind::Integer64, width: 0, precision: 0 },
            MemoryFieldDef { name: "survey_name".to_owned(), kind: MemoryFieldKind::String, width: 254, precision: 0 },
            MemoryFieldDef { name: "site_name".to_owned(), kind: MemoryFieldKind::String, width: 254, precision: 0 },
            MemoryFieldDef { name: "area_m2".to_owned(), kind: MemoryFieldKind::Real, width: 20, precision: 3 },
            MemoryFieldDef { name: "part_cnt".to_owned(), kind: MemoryFieldKind::Integer, width: 10, precision: 0 },
            MemoryFieldDef { name: "note".to_owned(), kind: MemoryFieldKind::String, width: 254, precision: 0 },
        ];
        let values = vec![
            MemoryValue::Int(1),
            opt_text(&snap.survey_name),
            opt_text(&snap.site_name),
            MemoryValue::Real(area_m2),
            MemoryValue::Int(src_count as i64),
            opt_text(&snap.note),
        ];
        let spec = MemoryLayerExport {
            title: layer_name.clone(), source_epsg: snap.work_epsg as i32, geom_type, fields,
            features: vec![MemoryFeature { wkt: merged_wkt, values }],
        };
        let (written, count) = export_memory_layer_to_epsg5179_shp_cancellable(&spec, &target, SubmitEncoding::Utf8, Some(&cancel))
            .map_err(|e| e.0)?;
        let summary = if src_count > 1 {
            format!("조사구역 {src_count}개를 1개로 자동 병합해 EPSG:5179 SHP로 내보냈습니다 (면적 {area_m2:.1}㎡): {}", native_path(&written))
        } else {
            format!("조사구역을 EPSG:5179 SHP로 내보냈습니다 (면적 {area_m2:.1}㎡): {}", native_path(&written))
        };
        Ok((written, count, summary))
    };
    match work() {
        Ok((written, count, summary)) => Export5179Outcome { layer_name, summary: Some(summary), result: Ok((written, count)) },
        Err(err) => Export5179Outcome { layer_name, summary: None, result: Err(err) },
    }
}

/// Dissolves all currently drawn visible survey-area polygons into one feature and exports EPSG:5179 SHP.
pub(crate) fn request_export_merged_survey_5179(app: &mut StrataAppState) -> bool {
    if app.modal_window_open() { return false; }
    if is_export5179_running(app) {
        app.show_status_message(ALREADY_RUNNING_MSG);
        return false;
    }
    let snap = match collect_survey_snapshot(app) {
        Ok(s) => s,
        Err(err) => {
            app.show_status_message(err.clone());
            if err != NO_SURVEY_AREA_MSG { report_export_failure(app, "조사구역", &err); }
            return false;
        }
    };
    let Some(target) = pick_merged_survey_target(app, &snap.survey_name) else { return false; };
    if let Some(conflict) = target_conflicts_with_loaded(app, &target) {
        report_export_failure(app, "조사구역", conflict);
        return false;
    }
    let src_count = snap.polygons.len();
    let wake_ctx = with_ui_state(app, |st| st.ctx_wake.clone());
    let worker_ctx = wake_ctx.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_worker = Arc::clone(&cancel);
    let (tx, rx) = mpsc::channel();
    let handle = match std::thread::Builder::new().name("export-5179".to_owned()).spawn(move || {
        let _wake = RepaintOnDrop(worker_ctx);
        let _ = tx.send(run_merged_survey_worker(snap, target, cancel_worker));
    }) {
        Ok(h) => h,
        Err(err) => {
            report_export_failure(app, "조사구역", &format!("내보내기 작업 스레드를 시작하지 못했습니다: {err}"));
            return false;
        }
    };
    with_ui_state(app, |st| {
        st.export5179_job = Some(Export5179JobState { layer_name: "조사구역 (병합)".to_owned(), cancel, rx, handle: Some(handle) });
    });
    if let Some(ctx) = &wake_ctx { ctx.request_repaint(); }
    app.show_status_message(format!("조사구역 {src_count}개를 자동 병합해 EPSG:5179 SHP로 내보내는 중…"));
    true
}

#[cfg(test)]
#[path = "layer_menu_export5179_survey_tests.rs"]
mod tests;
