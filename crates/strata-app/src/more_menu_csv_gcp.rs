//! CSV control point preview & undoable import into `control_points`
//! (`MainWindow.cpp:2538-2578`, `KaControlCsvBox.h:7-12`, `KaControlCsvBox.cpp:9-26`).

use std::collections::BTreeMap;
use std::path::Path;

use eframe::egui;
use strata_engine::Transformer;
use strata_storage::csv_control_points::{import_control_points_csv_checked, ControlPointRow};
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::survey_gpkg_ddl::SURVEY_LAYERS;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_types::crs::{CrsCode, WorkCrs};
use strata_types::schema::DomainLayerKey;

use crate::app_state::StrataAppState;
use crate::app_state_layer_remove::UndoStep;

#[derive(Debug, Clone, Default)]
pub(crate) struct ControlCsvPreview {
    pub(crate) ok: bool,
    pub(crate) points: Vec<ControlPointRow>,
    pub(crate) swap_suggested: bool,
    pub(crate) summary: String,
    pub(crate) error: Option<String>,
}

fn dialog_id() -> egui::Id {
    egui::Id::new("ka_more_menu_csv_gcp_pending")
}

fn inside_box(x: f64, y: f64, b: [f64; 4]) -> bool {
    x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]
}

/// Parses CSV bytes with `strata_storage::csv_control_points` and checks whether X/Y are swapped
/// relative to the Korea extent in `work_crs` (via PROJ `Transformer`) or WGS84 lon/lat.
#[must_use]
pub(crate) fn preview_control_csv(bytes: &[u8], work_crs: WorkCrs) -> ControlCsvPreview {
    let parsed = import_control_points_csv_checked(bytes);
    if parsed.points.is_empty() {
        return ControlCsvPreview {
            ok: false,
            points: Vec::new(),
            swap_suggested: false,
            summary: String::new(),
            error: Some(
                parsed
                    .warnings
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "CSV에서 유효한 기준점 좌표를 찾지 못했습니다.".to_owned()),
            ),
        };
    }

    let work_epsg = CrsCode::from(work_crs).epsg_number();
    let korea_work = Transformer::new(4326, work_epsg)
        .and_then(|t| t.transform_box([124.5, 33.0, 132.0, 39.5]))
        .ok();
    let korea_wgs84 = [124.5_f64, 33.0, 132.0, 39.5];

    let mut normal_hits = 0_usize;
    let mut swapped_hits = 0_usize;
    for pt in &parsed.points {
        let hit_norm = korea_work.is_some_and(|b| inside_box(pt.x, pt.y, b))
            || inside_box(pt.x, pt.y, korea_wgs84);
        let hit_swap = korea_work.is_some_and(|b| inside_box(pt.y, pt.x, b))
            || inside_box(pt.y, pt.x, korea_wgs84);
        if hit_norm {
            normal_hits += 1;
        }
        if hit_swap {
            swapped_hits += 1;
        }
    }
    let swap_suggested = normal_hits == 0 && swapped_hits > 0;
    let first = &parsed.points[0];
    let mut lines = vec![
        // Verbatim from target/cpp-ref/src/core/ControlPointCsv.cpp:553-555
        "이 프로그램은 X를 동쪽, Y를 북쪽으로 읽습니다. 한국 측량 성과표는 흔히 X=북쪽, Y=동쪽입니다. 그 값이면 X·Y 교환을 고르세요.".to_owned(),
        format!("첫 기준점: {} (X={:.3}, Y={:.3}, Z={:.3})", first.point_id, first.x, first.y, first.z),
        format!("작업 좌표계: {}", work_crs.auth_id()),
    ];
    if parsed.skipped_rows > 0 {
        lines.push(format!("건너뛴 행: {}개", parsed.skipped_rows));
    }
    if swap_suggested {
        lines.push("X·Y가 바뀐 것 같습니다. 현재 작업 좌표계 범위 밖이지만 X·Y를 바꾸면 국내 범위에 들어옵니다.".to_owned());
    }
    ControlCsvPreview {
        ok: true,
        points: parsed.points,
        swap_suggested,
        summary: lines.join("\n"),
        error: None,
    }
}

fn ensure_control_points_table(app: &mut StrataAppState) -> usize {
    app.left_layers.ensure_domain_layer(DomainLayerKey::ControlPoints);
    if let Some(idx) = app.survey_tables.iter().position(|t| t.table == "control_points") {
        return idx;
    }
    let cols = SURVEY_LAYERS
        .iter()
        .find(|l| l.id == "control_points")
        .map(|l| {
            l.fields
                .iter()
                .map(|f| (f.name.to_owned(), if f.real { "REAL" } else { "TEXT" }.to_owned()))
                .collect()
        })
        .unwrap_or_default();
    let srs_id = CrsCode::from(app.work_crs).epsg_number() as i32;
    app.survey_tables.push(SurveyFileTable {
        table: "control_points".to_owned(),
        srs_id,
        geometry_type: "POINT".to_owned(),
        columns: cols,
        layer: LayerEditBuffer::new(DomainLayerKey::ControlPoints),
        baseline: Vec::new(),
    });
    app.survey_tables.len() - 1
}

/// Inserts parsed CSV control points into `control_points` as ONE undoable edit step.
/// Returns `(added_count, total_count)`.
pub(crate) fn import_control_points(
    app: &mut StrataAppState,
    points: &[ControlPointRow],
    swap_xy: bool,
) -> (usize, usize) {
    let idx = ensure_control_points_table(app);
    let now = crate::feature_form::now_text();
    let additions: Vec<(String, BTreeMap<String, String>)> = points
        .iter()
        .map(|p| {
            let (x, y) = if swap_xy { (p.y, p.x) } else { (p.x, p.y) };
            let mut attrs = BTreeMap::new();
            attrs.insert("point_id".to_owned(), p.point_id.clone());
            attrs.insert("x".to_owned(), format!("{x}"));
            attrs.insert("y".to_owned(), format!("{y}"));
            attrs.insert("z".to_owned(), format!("{}", p.z));
            attrs.insert("origin".to_owned(), "CSV".to_owned());
            attrs.insert("uid".to_owned(), uuid::Uuid::new_v4().to_string());
            attrs.insert("created_at".to_owned(), now.clone());
            attrs.insert("updated_at".to_owned(), now.clone());
            (format!("POINT ({x} {y})"), attrs)
        })
        .collect();
    let added = additions.len();
    if added == 0 {
        return (0, app.survey_tables[idx].layer.features.len());
    }
    let _ = app.survey_tables[idx]
        .layer
        .change_add_delete(&[], additions, &[]);
    app.redo_tables.clear();
    app.undo_tables
        .push(UndoStep::Table("control_points".to_owned()));
    app.is_dirty = true;
    let total = app.survey_tables[idx].layer.features.len();
    app.after_layer_edit("control_points");
    app.show_status_message(format!("CSV 기준점 {added}개 저장 (합 {total})"));
    (added, total)
}

pub(crate) fn open_from_path(app: &mut StrataAppState, ctx: &egui::Context, path: &Path) {
    let Ok(bytes) = std::fs::read(path) else {
        app.show_status_message("기준점 CSV를 읽지 못했습니다.".to_owned());
        return;
    };
    let preview = preview_control_csv(&bytes, app.work_crs);
    if !preview.ok {
        let detail = preview
            .error
            .unwrap_or_else(|| "파일 형식이나 좌표 칸을 확인하지 못했습니다.".to_owned());
        app.show_status_message(format!("기준점 CSV를 읽지 못했습니다: {detail}"));
        return;
    }
    ctx.data_mut(|d| d.insert_temp(dialog_id(), preview));
}

pub(crate) fn open_dialog(app: &mut StrataAppState, ctx: &egui::Context) {
    let picked = rfd::FileDialog::new()
        .set_title("CSV 기준점")
        .add_filter("CSV (*.csv)", &["csv"])
        .pick_file();
    if let Some(path) = picked {
        open_from_path(app, ctx, &path);
    }
}

pub(crate) fn render_dialog(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(preview) = ctx.data(|d| d.get_temp::<ControlCsvPreview>(dialog_id())) else {
        return;
    };
    let mut choice: Option<Option<bool>> = None; // Some(Some(swap)) | Some(None=cancel)
    let heading = if preview.swap_suggested {
        "X·Y가 바뀐 것 같습니다.".to_owned()
    } else {
        format!("기준점 {}개를 읽었습니다.", preview.points.len())
    };
    egui::Window::new("기준점 미리보기")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.heading(heading);
            ui.add_space(4.0);
            ui.label(&preview.summary);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("이대로 가져오기").clicked() {
                    choice = Some(Some(false));
                }
                if ui.button("X·Y 바꿔서 가져오기").clicked() {
                    choice = Some(Some(true));
                }
                if ui.button("취소").clicked() {
                    choice = Some(None);
                }
            });
        });
    if let Some(outcome) = choice {
        ctx.data_mut(|d| d.remove::<ControlCsvPreview>(dialog_id()));
        if let Some(swap_xy) = outcome {
            import_control_points(app, &preview.points, swap_xy);
        }
    }
}

#[cfg(test)]
#[path = "more_menu_csv_gcp_tests.rs"]
mod tests;
