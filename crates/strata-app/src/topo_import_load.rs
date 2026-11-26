//! Real SHP/DXF/GPKG topographic sheet async CRS transformation and reference layer loading
//! (`target/cpp-ref/src/app/KaTopographicImportDialog.cpp:148-220, 524-610`).

use std::path::{Path, PathBuf};

use strata_types::crs::CrsCode;

use crate::app_state::user_error::FieldError;
use crate::app_state::StrataAppState;

#[path = "topo_import_write.rs"]
mod write;
#[path = "topo_import_job.rs"]
pub(crate) mod job;

pub(crate) use job::TopoImportAsyncState;
use job::{TopoImportBatchResult, TopoImportItemSpec};

fn output_dir_for_topo(app: &StrataAppState) -> PathBuf {
    if let Some(survey_dir) = app.survey_path.as_deref().and_then(Path::parent) {
        survey_dir.join("지형도").join("수동추가")
    } else {
        std::env::temp_dir().join("strata-topo-import")
    }
}

/// Starts background PROJ transform + atomic GPKG write for all checked topographic records.
pub(crate) fn start_topo_import_async(app: &mut StrataAppState) -> bool {
    if app.modals.topo_scan_async.import_job.running {
        return false;
    }
    if let Some(reason) = app.modals.topo_blocking_message() {
        app.modals.topo_status_text = reason.to_owned();
        return false;
    }
    let picked = app.modals.topo_checked_rows();
    if picked.is_empty() {
        app.modals.topo_status_text = "추가할 항목에 체크하세요.".to_owned();
        return false;
    }
    let work_epsg = CrsCode::from(app.work_crs).epsg_number();
    let work_auth = app.work_crs.auth_id().to_owned();
    let out_dir = output_dir_for_topo(app);
    let rows_snapshot = app.modals.cached_topo_table_rows().to_vec();

    let mut items = Vec::with_capacity(picked.len());
    let mut pre_errors = Vec::new();
    for row_idx in picked {
        let Some(record) = app.modals.topo_records.get(row_idx).cloned() else {
            continue;
        };
        let crs_idx = app.modals.topo_row_crs_idx.get(row_idx).copied().unwrap_or(0);
        let Some(src_epsg) = rows_snapshot.get(row_idx).and_then(|r| r.choice_epsg(crs_idx)) else {
            pre_errors.push(format!("{}: 좌표계 미선택", record.label_ko()));
            continue;
        };
        items.push(TopoImportItemSpec {
            row_idx,
            record,
            src_epsg,
            work_epsg,
            out_dir: out_dir.clone(),
        });
    }
    app.modals.topo_progress_pct = 0.0;
    app.modals.topo_status_text =
        format!("수치지형도 {}개 레이어를 작업 좌표계({work_auth})로 변환하는 중…", items.len());
    app.modals
        .topo_scan_async
        .import_job
        .start(items, pre_errors, app.survey_path.clone(), work_auth);
    true
}

/// Cancels any active background topographic import worker.
pub(crate) fn cancel_topo_import_job(app: &mut StrataAppState) {
    if app.modals.topo_scan_async.import_job.running {
        app.modals.topo_scan_async.import_job.cancel_active();
        app.modals.topo_progress_pct = 0.0;
        app.modals.topo_status_text = "수치지형도 추가를 취소했습니다.".to_owned();
    }
}

fn apply_topo_import_result(app: &mut StrataAppState, res: TopoImportBatchResult, work_auth: &str) {
    if res.canceled && res.loaded.is_empty() {
        app.modals.topo_imported_count = 0;
        app.modals.topo_progress_pct = 0.0;
        app.modals.topo_status_text = "수치지형도 추가를 취소했습니다.".to_owned();
        return;
    }
    let loaded = res.loaded.len();
    for item in res.loaded {
        app.show_reference_vector_layer(&item.key, &item.title, item.spec);
        if let Some(slot) = app.modals.topo_row_already_loaded.get_mut(item.row_idx) {
            *slot = true;
        }
    }
    app.modals.topo_imported_count = loaded;
    app.modals.topo_progress_pct = 1.0;

    if loaded > 0 {
        app.modals.topo_maps_enabled = true;
        let suffix = if res.errors.is_empty() {
            String::new()
        } else {
            format!(" (실패 {}건)", res.errors.len())
        };
        app.modals.topo_status_text = format!(
            "수치지형도 레이어 {loaded}개를 작업 좌표계({work_auth})로 정합 변환하여 지도에 추가했습니다 ([이미 있음] 표시).{suffix}"
        );
        app.home_map.draw_guide_message = Some(app.modals.topo_status_text.clone());
        app.show_status_message(app.modals.topo_status_text.clone());
        if !res.errors.is_empty() {
            let detail = res.errors.join("\n");
            app.warn_field(FieldError::warn(
                "수치지형도 일부 추가 실패",
                &format!("수치지형도 {loaded}개를 추가했지만 {}개 레이어를 불러오지 못했습니다.", res.errors.len()),
                &detail,
                "오류가 난 원본 파일의 좌표계·형식(SHP/DXF/GPKG)을 확인한 뒤 다시 시도하세요.",
            ));
        }
    } else {
        let detail = if res.errors.is_empty() {
            "수치지형도를 지도에 추가하지 못했습니다.".to_owned()
        } else {
            res.errors.join("\n")
        };
        app.modals.topo_status_text = detail.clone();
        app.warn_field(FieldError::warn(
            "수치지형도 추가 실패",
            "수치지형도를 지도에 추가하지 못했습니다.",
            &detail,
            "원본 파일 경로·좌표계·형식(SHP/DXF/GPKG)을 확인한 뒤 다시 시도하세요.",
        ));
    }
}

/// Polls background topographic import; returns `true` while still running.
pub(crate) fn poll_topo_import_job(app: &mut StrataAppState) -> bool {
    if app.modals.topo_scan_async.import_job.running {
        app.modals.topo_progress_pct = app.modals.topo_scan_async.import_job.progress_fraction();
    }
    if let Some((res, work_auth)) =
        app.modals.topo_scan_async.import_job.poll_for_survey(app.survey_path.as_deref())
    {
        apply_topo_import_result(app, res, &work_auth);
    }
    app.modals.topo_scan_async.import_job.running
}

/// Deterministic test/sync helper: starts async import and pumps until completion.
#[cfg(test)]
pub(crate) fn import_selected_topo_records(app: &mut StrataAppState) {
    if !start_topo_import_async(app) {
        return;
    }
    for _ in 0..1000 {
        if !poll_topo_import_job(app) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
#[path = "topo_import_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "topo_import_resolve_tests.rs"]
mod resolve_tests;
