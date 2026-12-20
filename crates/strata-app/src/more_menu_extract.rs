//! Extract embedded non-domain reference vector tables out of the open survey `.gpkg` into
//! `<survey_dir>/참조지도` (`MainWindowSession.cpp:1066-1114`, `SurveyStorage.cpp:1061-1109`).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32};
use rusqlite::{Connection, OpenFlags};
use strata_types::schema::DomainLayerKey;

use super::ui_state;
use crate::app_state::StrataAppState;
use crate::survey_area_setup::is_survey_area_key;

#[path = "more_menu_extract_sql.rs"]
mod sql;
use sql::{copy_table_to_gpkg, remove_table_from_staged};

const DISTANCE_BUFFER_DESC_PREFIX: &str = "ka-hgis:distance-buffer:";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ExtractAttempt {
    pub(crate) moved_tables: Vec<String>,
    pub(crate) moved: Vec<PathBuf>,
    pub(crate) failed: Vec<String>,
    pub(crate) bytes_before: u64,
    pub(crate) bytes_after: u64,
    pub(crate) error: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct PendingExtract {
    pub(crate) survey_path: PathBuf,
    pub(crate) names: Vec<String>,
}

fn is_metadata_or_owned(name: &str, description: Option<&str>) -> bool {
    let lower = name.to_ascii_lowercase();
    if ["gpkg_", "rtree_", "sqlite_", "qgis_"].iter().any(|p| lower.starts_with(p))
        || lower == "layer_styles"
    {
        return true;
    }
    if is_survey_area_key(&lower) || DomainLayerKey::from_id(&lower).is_some() {
        return true;
    }
    description.is_some_and(|d| d.starts_with(DISTANCE_BUFFER_DESC_PREFIX))
}

fn sanitize_filename(name: &str) -> String {
    let out: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    if out.is_empty() { "layer".to_owned() } else { out }
}

fn create_staging_dir(parent: &Path, prefix: &str) -> Option<PathBuf> {
    let base = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    for i in 0..32_u64 {
        let dir = parent.join(format!("{prefix}{}-{base}-{i}", std::process::id()));
        if std::fs::create_dir(&dir).is_ok() {
            return Some(dir);
        }
    }
    None
}

fn is_transient_lock(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

fn drop_idle_journals(target: &Path) {
    for ext in ["-wal", "-shm", "-journal"] {
        let mut p = target.as_os_str().to_owned();
        p.push(ext);
        let _ = std::fs::remove_file(PathBuf::from(p));
    }
}

/// Lists non-domain, non-survey-area, non-buffer vector feature table names in `survey_path`.
#[must_use]
pub(crate) fn embedded_reference_vector_names(survey_path: &Path) -> Vec<String> {
    if !survey_path.is_file() {
        return Vec::new();
    }
    let Ok(conn) = Connection::open_with_flags(
        survey_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT table_name, description FROM gpkg_contents WHERE data_type = 'features' ORDER BY rowid",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))) else {
        return Vec::new();
    };
    rows.flatten()
        .filter(|(name, desc)| !name.is_empty() && !is_metadata_or_owned(name, desc.as_deref()))
        .map(|(name, _)| name)
        .collect()
}

/// Extracts all embedded non-domain reference vector tables into `output_dir`
/// (`SurveyStorage.cpp:1068-1115`). Stages inside `.ka-survey-gen-XXXXXX` and publishes with
/// Windows lock retry + post-swap idle sidecar cleanup.
pub(crate) fn extract_embedded_reference_vectors(
    survey_path: &Path,
    output_dir: &Path,
) -> ExtractAttempt {
    let mut attempt = ExtractAttempt {
        bytes_before: std::fs::metadata(survey_path).map_or(0, |m| m.len()),
        ..ExtractAttempt::default()
    };
    if !survey_path.is_file() {
        attempt.error = Some("조사 파일이 없습니다.".to_owned());
        return attempt;
    }
    let Some(survey_dir) = survey_path.parent() else {
        attempt.error = Some("조사 폴더를 찾을 수 없습니다.".to_owned());
        return attempt;
    };
    if std::fs::create_dir_all(output_dir).is_err() {
        attempt.error = Some("참조 벡터를 둘 폴더를 만들지 못했습니다.".to_owned());
        return attempt;
    }
    let tables = embedded_reference_vector_names(survey_path);
    if tables.is_empty() {
        attempt.error = Some("조사 파일 안에 있는 참조 벡터가 없습니다.".to_owned());
        return attempt;
    }
    let Some(gen_dir) = create_staging_dir(survey_dir, ".ka-survey-gen-") else {
        attempt.error = Some("다음 세대 조사 파일을 만들 공간이 없습니다.".to_owned());
        return attempt;
    };
    let staged = gen_dir.join("survey.gpkg");
    if let Err(err) = strata_storage::survey_gpkg_save::copy_survey_snapshot(survey_path, &staged) {
        let _ = std::fs::remove_dir_all(&gen_dir);
        attempt.error = Some(err);
        return attempt;
    }

    let stage_res = (|| -> Result<(), String> {
        let mut conn = Connection::open(&staged).map_err(|e| e.to_string())?;
        for table in &tables {
            let base = sanitize_filename(table);
            let mut dest = output_dir.join(format!("{base}.gpkg"));
            let mut suffix = 2_u32;
            while dest.exists() {
                dest = output_dir.join(format!("{base}_{suffix}.gpkg"));
                suffix += 1;
            }
            if let Err(e) = copy_table_to_gpkg(&conn, table, &dest) {
                attempt.failed.push(e);
                continue;
            }
            remove_table_from_staged(&mut conn, table)?;
            attempt.moved_tables.push(table.clone());
            attempt.moved.push(dest);
        }
        conn.execute_batch("VACUUM;").map_err(|e| e.to_string())?;
        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if check != "ok" {
            return Err(format!("무결성 검사 실패: {check}"));
        }
        Ok(())
    })();

    if let Err(e) = stage_res {
        let _ = std::fs::remove_dir_all(&gen_dir);
        attempt.error = Some(e);
        return attempt;
    }
    if attempt.moved.is_empty() {
        let _ = std::fs::remove_dir_all(&gen_dir);
        attempt.error = Some("조사 파일은 그대로 둡니다.".to_owned());
        return attempt;
    }
    let _ = std::fs::OpenOptions::new().write(true).open(&staged).and_then(|f| f.sync_all());
    let mut last_err = None;
    for attempt_no in 0..40_u64 {
        if attempt_no > 0 {
            std::thread::sleep(Duration::from_millis(if attempt_no < 10 { 100 } else { 300 }));
        }
        match std::fs::rename(&staged, survey_path) {
            Ok(()) => {
                drop_idle_journals(survey_path);
                let _ = std::fs::remove_dir_all(&gen_dir);
                attempt.bytes_after = std::fs::metadata(survey_path).map_or(attempt.bytes_before, |m| m.len());
                return attempt;
            }
            Err(e) => {
                let retry = is_transient_lock(&e);
                last_err = Some(e);
                if !retry {
                    break;
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&gen_dir);
    attempt.error = Some(format!(
        "원본 조사 파일을 교체하지 못했습니다: {}",
        last_err.map_or_else(|| "알 수 없는 오류".to_owned(), |e| e.to_string())
    ));
    attempt
}

/// Drops extracted table names from in-memory `survey_tables` and `left_layers` so a subsequent
/// `Ctrl+S` does not recreate them.
pub(crate) fn drop_extracted_from_memory(app: &mut StrataAppState, moved_tables: &[String]) {
    if moved_tables.is_empty() {
        return;
    }
    app.survey_tables.retain(|t| !moved_tables.contains(&t.table));
    app.left_layers.entries.retain(|e| !moved_tables.contains(&e.layer_key));
    app.redo_tables.retain(|keys| !keys.iter().any(|k| moved_tables.contains(k)));
}

pub(crate) fn open_dialog(app: &mut StrataAppState) {
    let Some(survey_path) = app.survey_path.clone().filter(|p| p.is_file()) else {
        app.show_status_message("조사 파일이 없습니다 — 먼저 조사를 열거나 저장한 뒤에 참조 벡터를 밖으로 옮기세요.".to_owned());
        return;
    };
    if app.is_dirty {
        app.show_status_message("저장하지 않은 편집이 있습니다. 먼저 저장한 뒤에 참조 벡터를 밖으로 옮기세요.".to_owned());
        return;
    }
    let names = embedded_reference_vector_names(&survey_path);
    if names.is_empty() {
        app.show_status_message("옮길 참조 벡터가 없습니다 — 조사 파일 안에 들어 있는 참조 벡터가 없습니다.".to_owned());
        return;
    }
    ui_state::set_extract(Some(PendingExtract { survey_path, names }));
}

pub(crate) fn render_dialog(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(pending) = ui_state::get_extract() else {
        return;
    };
    let mut action: Option<bool> = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)).then_some(false);
    egui::Modal::new(egui::Id::unique("ka_more_menu_extract_modal"))
        .backdrop_color(Color32::TRANSPARENT)
        .frame(egui::Frame::window(&ctx.global_style()))
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.heading("참조 벡터를 조사 파일 밖으로");
            ui.add_space(4.0);
            ui.label(format!(
                "조사 파일 안에 있는 참조 벡터 {}개를 바깥 파일로 옮기고, 조사 파일에서 해당 테이블을 뺍니다.",
                pending.names.len()
            ));
            for name in &pending.names {
                ui.label(format!("• {name}"));
            }
            ui.label("조사 구역·유구·유물 등 조사 데이터는 그대로 둡니다. 원본 조사 파일은 검증된 다음 세대로 교체됩니다.");
            ui.horizontal(|ui| {
                if ui.button("예").clicked() { action = Some(true); }
                if ui.button("아니오").clicked() { action = Some(false); }
            });
        });
    if let Some(confirmed) = action {
        ui_state::set_extract(None);
        if confirmed {
            let out_dir = pending.survey_path.parent().unwrap_or_else(|| Path::new(".")).join("참조지도");
            let attempt = extract_embedded_reference_vectors(&pending.survey_path, &out_dir);
            if let Some(err) = attempt.error {
                app.show_status_message(format!("참조 벡터를 옮기지 못했습니다: {err}"));
            } else {
                drop_extracted_from_memory(app, &attempt.moved_tables);
                let saved_kb = attempt.bytes_before.saturating_sub(attempt.bytes_after) / 1024;
                app.show_status_message(format!(
                    "{}개를 참조지도 폴더로 옮겼습니다. 조사 파일이 약 {saved_kb} KB 줄었습니다.",
                    attempt.moved.len()
                ));
            }
        }
    }
}

#[cfg(test)]
#[path = "more_menu_extract_tests.rs"]
mod tests;
