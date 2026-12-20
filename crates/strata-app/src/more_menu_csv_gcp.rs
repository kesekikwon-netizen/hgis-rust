//! CSV control point preview & undoable import into `control_points`
//! (`MainWindow.cpp:2538-2578`, `ControlPointCsv.cpp:399-400,508-524,553-555`,
//! `KaControlCsvBox.cpp:9-26`).

use std::collections::BTreeMap;
use std::path::Path;

use eframe::egui::{self, Color32};
use strata_engine::Transformer;
use strata_storage::csv_control_points::decode_korean_text;
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_ddl::SURVEY_LAYERS;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::{CrsCode, WorkCrs};
use strata_types::schema::DomainLayerKey;

use super::ui_state;
use crate::app_state::StrataAppState;
use crate::app_state_layer_remove::UndoStep;

/// Parsed CSV row preserving absent Z as `None` (`ControlPointCsv.cpp:399-400`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CsvControlPoint {
    pub(crate) point_id: String,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ControlCsvPreview {
    pub(crate) ok: bool,
    pub(crate) points: Vec<CsvControlPoint>,
    pub(crate) swap_suggested: bool,
    pub(crate) summary: String,
    pub(crate) error: Option<String>,
}

fn parse_csv_rows(bytes: &[u8]) -> (Vec<CsvControlPoint>, usize, Option<String>) {
    let text = decode_korean_text(bytes);
    let mut points = Vec::new();
    let mut skipped = 0_usize;
    let mut first_warn = None;
    for (idx, raw) in text.lines().enumerate() {
        let trimmed = raw.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = trimmed.split([',', '\t']).map(str::trim).collect();
        if idx == 0 {
            let c0 = cols[0].to_ascii_uppercase();
            let c1 = cols.get(1).copied().unwrap_or("").to_ascii_uppercase();
            if c0 == "ID" || c1 == "X" || c0.contains("NAME") {
                continue;
            }
        }
        if cols.len() < 3 {
            skipped += 1;
            first_warn.get_or_insert_with(|| format!("[Line {}] 열 개수 미달로 건너뜁니다.", idx + 1));
            continue;
        }
        let (Ok(x), Ok(y)) = (cols[1].replace(',', "").parse::<f64>(), cols[2].replace(',', "").parse::<f64>()) else {
            skipped += 1;
            first_warn.get_or_insert_with(|| format!("[Line {}] 숫자 파싱 실패로 건너뜁니다.", idx + 1));
            continue;
        };
        if !x.is_finite() || !y.is_finite() {
            skipped += 1;
            first_warn.get_or_insert_with(|| format!("[Line {}] 유한하지 않은 좌표(NaN/Inf)를 건너뜁니다.", idx + 1));
            continue;
        }
        let z = cols
            .get(3)
            .filter(|s| !s.is_empty())
            .and_then(|s| s.replace(',', "").parse::<f64>().ok())
            .filter(|v| v.is_finite());
        points.push(CsvControlPoint { point_id: cols[0].to_owned(), x, y, z });
    }
    (points, skipped, first_warn)
}

fn inside_box(x: f64, y: f64, b: [f64; 4]) -> bool {
    x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]
}

fn is_wgs84_pair(lon: f64, lat: f64) -> bool {
    lon.is_finite() && lat.is_finite() && lon.abs() <= 180.0 && lat.abs() <= 90.0
}

fn dist_to_extent(x: f64, y: f64, e: [f64; 4]) -> f64 {
    let dx = (e[0] - x).max(0.0).max(x - e[2]);
    let dy = (e[1] - y).max(0.0).max(y - e[3]);
    dx.hypot(dy)
}

fn to_work_point(x: f64, y: f64, swap_xy: bool, target_epsg: u32) -> Result<[f64; 2], String> {
    let (a, b) = if swap_xy { (y, x) } else { (x, y) };
    if !a.is_finite() || !b.is_finite() {
        return Err("유한하지 않은 좌표(NaN/Inf)입니다.".to_owned());
    }
    // Validate target CRS via PROJ — unknown CRS is always an error, never pass-through.
    let _check = Transformer::new(target_epsg, target_epsg).map_err(|e| format!("지원하지 않는 좌표계 EPSG:{target_epsg}: {}", e.0))?;
    let out = if is_wgs84_pair(a, b) {
        let tr = Transformer::new(4326, target_epsg).map_err(|e| format!("좌표 변환기 생성 실패: {}", e.0))?;
        tr.transform([a, b]).map_err(|e| format!("좌표 변환 실패: {}", e.0))?
    } else {
        [a, b]
    };
    if !out[0].is_finite() || !out[1].is_finite() {
        return Err("변환된 좌표가 유한하지 않습니다.".to_owned());
    }
    Ok(out)
}

/// Parses CSV bytes and suggests X/Y swap using `survey_extent` distance (`ControlPointCsv.cpp:508-524`)
/// or the Korea box via PROJ `Transformer` when no survey area is drawn yet.
#[must_use]
pub(crate) fn preview_control_csv_with_extent(
    bytes: &[u8],
    work_crs: WorkCrs,
    survey_extent: Option<[f64; 4]>,
) -> ControlCsvPreview {
    let (points, skipped, first_warn) = parse_csv_rows(bytes);
    if points.is_empty() {
        return ControlCsvPreview { ok: false, error: Some(first_warn.unwrap_or_else(|| "CSV에서 유효한 기준점 좌표를 찾지 못했습니다.".to_owned())), ..ControlCsvPreview::default() };
    }
    let work_epsg = CrsCode::from(work_crs).epsg_number();
    let korea_work = match Transformer::new(4326, work_epsg).and_then(|t| t.transform_box([124.5, 33.0, 132.0, 39.5])) {
        Ok(b) => b,
        Err(e) => return ControlCsvPreview { ok: false, error: Some(format!("좌표계 확인 실패: {}", e.0)), ..ControlCsvPreview::default() },
    };
    let korea_wgs84 = [124.5_f64, 33.0, 132.0, 39.5];

    let swap_suggested = if let Some(ext) = survey_extent {
        let mut as_is = 0.0_f64;
        let mut swapped = 0.0_f64;
        let mut counted = 0_usize;
        for pt in &points {
            if let (Ok(p0), Ok(p1)) = (to_work_point(pt.x, pt.y, false, work_epsg), to_work_point(pt.x, pt.y, true, work_epsg)) {
                as_is += dist_to_extent(p0[0], p0[1], ext);
                swapped += dist_to_extent(p1[0], p1[1], ext);
                counted += 1;
            }
        }
        counted > 0 && {
            let (d0, d1) = (as_is / counted as f64, swapped / counted as f64);
            d0 > 1000.0 && d1 + 1000.0 < d0
        }
    } else {
        let (mut norm, mut swap) = (0_usize, 0_usize);
        for pt in &points {
            if inside_box(pt.x, pt.y, korea_work) || inside_box(pt.x, pt.y, korea_wgs84) { norm += 1; }
            if inside_box(pt.y, pt.x, korea_work) || inside_box(pt.y, pt.x, korea_wgs84) { swap += 1; }
        }
        norm == 0 && swap > 0
    };

    let first = &points[0];
    let mut lines = vec![
        // Verbatim from target/cpp-ref/src/core/ControlPointCsv.cpp:553-555
        "이 프로그램은 X를 동쪽, Y를 북쪽으로 읽습니다. 한국 측량 성과표는 흔히 X=북쪽, Y=동쪽입니다. 그 값이면 X·Y 교환을 고르세요.".to_owned(),
        format!("첫 기준점: {} (X={:.3}, Y={:.3}{})", first.point_id, first.x, first.y, first.z.map_or_else(String::new, |z| format!(", Z={z:.3}"))),
        format!("작업 좌표계: {}", work_crs.auth_id()),
    ];
    if skipped > 0 { lines.push(format!("건너뛴 행: {skipped}개")); }
    if swap_suggested { lines.push("X·Y가 바뀐 것 같습니다. 교환한 쪽이 조사구역에 더 가깝습니다.".to_owned()); }
    ControlCsvPreview { ok: true, points, swap_suggested, summary: lines.join("\n"), error: None }
}

fn ensure_control_points_table(app: &mut StrataAppState) -> usize {
    app.left_layers.ensure_domain_layer(DomainLayerKey::ControlPoints);
    if let Some(idx) = app.survey_tables.iter().position(|t| t.table == "control_points") {
        return idx;
    }
    let cols = SURVEY_LAYERS.iter().find(|l| l.id == "control_points").map(|l| {
        l.fields.iter().map(|f| (f.name.to_owned(), if f.real { "REAL" } else { "TEXT" }.to_owned())).collect()
    }).unwrap_or_default();
    let srs_id = CrsCode::from(app.work_crs).epsg_number() as i32;
    app.survey_tables.push(SurveyFileTable {
        table: "control_points".to_owned(), srs_id, geometry_type: "POINT".to_owned(), columns: cols,
        layer: LayerEditBuffer::new(DomainLayerKey::ControlPoints), baseline: Vec::new(),
    });
    app.survey_tables.len() - 1
}

/// Validates open survey, target CRS, finite values, transforms WGS84 degrees to target metres
/// via PROJ, omits absent Z (NULL), and inserts as ONE undoable step.
pub(crate) fn import_control_points(
    app: &mut StrataAppState,
    points: &[CsvControlPoint],
    swap_xy: bool,
) -> Result<(usize, usize), String> {
    if app.survey_path.is_none() {
        return Err("조사 파일이 없습니다 — 먼저 조사를 열어 주세요.".to_owned());
    }
    if points.is_empty() {
        return Err("가져올 기준점이 없습니다.".to_owned());
    }
    let target_epsg = match app.survey_tables.iter().find(|t| t.table == "control_points") {
        Some(t) => u32::try_from(t.srs_id).ok().filter(|&id| id > 0)
            .ok_or_else(|| format!("지원하지 않는 좌표계 EPSG:{}", t.srs_id))?,
        None => CrsCode::from(app.work_crs).epsg_number(),
    };
    // Fail closed BEFORE touching layers or undo stacks.
    let _check = Transformer::new(target_epsg, target_epsg)
        .map_err(|e| format!("지원하지 않는 좌표계 EPSG:{target_epsg}: {}", e.0))?;

    let now = crate::feature_form::now_text();
    let mut additions = Vec::with_capacity(points.len());
    for p in points {
        let [x, y] = to_work_point(p.x, p.y, swap_xy, target_epsg)?;
        let mut attrs = BTreeMap::new();
        attrs.insert("point_id".to_owned(), p.point_id.clone());
        attrs.insert("x".to_owned(), format!("{x}"));
        attrs.insert("y".to_owned(), format!("{y}"));
        if let Some(z) = p.z.filter(|v| v.is_finite()) {
            attrs.insert("z".to_owned(), format!("{z}"));
        }
        attrs.insert("origin".to_owned(), "CSV".to_owned());
        attrs.insert("uid".to_owned(), uuid::Uuid::new_v4().to_string());
        attrs.insert("created_at".to_owned(), now.clone());
        attrs.insert("updated_at".to_owned(), now.clone());
        additions.push((format!("POINT ({x} {y})"), attrs));
    }

    let idx = ensure_control_points_table(app);
    let added = additions.len();
    let _ = app.survey_tables[idx].layer.change_add_delete(&[], additions, &[]);
    app.redo_tables.clear();
    app.undo_tables.push(UndoStep::Table("control_points".to_owned()));
    app.is_dirty = true;
    let total = app.survey_tables[idx].layer.features.len();
    app.after_layer_edit("control_points");
    app.show_status_message(format!("CSV 기준점 {added}개 저장 (합 {total})"));
    Ok((added, total))
}

pub(crate) fn open_from_path(app: &mut StrataAppState, path: &Path) {
    if app.survey_path.is_none() {
        app.show_status_message("조사 파일이 없습니다 — 먼저 조사를 열어 주세요.".to_owned());
        return;
    }
    let Ok(bytes) = std::fs::read(path) else {
        app.show_status_message("기준점 CSV를 읽지 못했습니다.".to_owned());
        return;
    };
    let ext = crate::survey_area_setup::survey_area_extent(app);
    let preview = preview_control_csv_with_extent(&bytes, app.work_crs, ext);
    if !preview.ok {
        let detail = preview.error.unwrap_or_else(|| "파일 형식이나 좌표 칸을 확인하지 못했습니다.".to_owned());
        app.show_status_message(format!("기준점 CSV를 읽지 못했습니다: {detail}"));
        return;
    }
    ui_state::set_csv_gcp(Some(preview));
}

pub(crate) fn open_dialog(app: &mut StrataAppState) {
    if app.survey_path.is_none() {
        app.show_status_message("조사 파일이 없습니다 — 먼저 조사를 열어 주세요.".to_owned());
        return;
    }
    if let Some(path) = rfd::FileDialog::new().set_title("CSV 기준점").add_filter("CSV (*.csv)", &["csv"]).pick_file() {
        open_from_path(app, &path);
    }
}

pub(crate) fn render_dialog(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(preview) = ui_state::get_csv_gcp() else { return };
    let mut choice: Option<Option<bool>> = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(None);
    let heading = if preview.swap_suggested { "X·Y가 바뀐 것 같습니다.".to_owned() } else { format!("기준점 {}개를 읽었습니다.", preview.points.len()) };
    egui::Modal::new(egui::Id::unique("ka_more_menu_csv_gcp_modal"))
        .backdrop_color(Color32::TRANSPARENT)
        .frame(egui::Frame::window(&ctx.global_style()))
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.heading(heading);
            ui.add_space(4.0);
            ui.label(&preview.summary);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("이대로 가져오기").clicked() { choice = Some(Some(false)); }
                if ui.button("X·Y 바꿔서 가져오기").clicked() { choice = Some(Some(true)); }
                if ui.button("취소").clicked() { choice = Some(None); }
            });
        });
    if let Some(outcome) = choice {
        ui_state::set_csv_gcp(None);
        if let Some(swap_xy) = outcome {
            if let Err(err) = import_control_points(app, &preview.points, swap_xy) {
                app.show_status_message(format!("기준점 CSV를 불러오지 못했습니다: {err}"));
            }
        }
    }
}

#[cfg(test)]
#[path = "more_menu_csv_gcp_tests.rs"]
mod tests;
