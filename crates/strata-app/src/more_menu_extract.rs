//! Extract embedded non-domain reference vector tables out of the open survey `.gpkg` into
//! `<survey_dir>/참조지도` (`MainWindowSession.cpp:1066-1114`, `SurveyStorage.cpp:1061-1105`).

use std::path::{Path, PathBuf};

use eframe::egui;
use rusqlite::{Connection, OpenFlags};
use strata_types::schema::DomainLayerKey;

use crate::app_state::StrataAppState;

#[path = "more_menu_extract_sql.rs"]
mod sql;
use sql::{copy_table_to_gpkg, quote_ident};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ExtractAttempt {
    pub(crate) moved: Vec<PathBuf>,
    pub(crate) failed: Vec<String>,
    pub(crate) bytes_before: u64,
    pub(crate) bytes_after: u64,
    pub(crate) error: Option<String>,
}

#[derive(Debug, Clone)]
struct PendingExtract {
    survey_path: PathBuf,
    names: Vec<String>,
}

fn dialog_id() -> egui::Id {
    egui::Id::new("ka_more_menu_extract_pending")
}

fn is_metadata_or_domain(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if ["gpkg_", "rtree_", "sqlite_", "qgis_"].iter().any(|p| lower.starts_with(p))
        || lower == "layer_styles"
    {
        return true;
    }
    DomainLayerKey::from_id(&lower).is_some()
}

fn sanitize_filename(name: &str) -> String {
    let out: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    if out.is_empty() { "layer".to_owned() } else { out }
}

/// Lists non-domain vector feature table names embedded in `survey_path`.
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
        "SELECT table_name FROM gpkg_contents WHERE data_type = 'features' ORDER BY rowid",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
        return Vec::new();
    };
    rows.flatten()
        .filter(|name| !name.is_empty() && !is_metadata_or_domain(name))
        .collect()
}

/// Extracts all embedded non-domain reference vector tables into `output_dir`
/// (`SurveyStorage.cpp:1068-1098`). Original survey is replaced only after `VACUUM` + `quick_check`.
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
    if std::fs::create_dir_all(output_dir).is_err() {
        attempt.error = Some("참조 벡터를 둘 폴더를 만들지 못했습니다.".to_owned());
        return attempt;
    }
    let tables = embedded_reference_vector_names(survey_path);
    if tables.is_empty() {
        attempt.error = Some("조사 파일 안에 있는 참조 벡터가 없습니다.".to_owned());
        return attempt;
    }
    let staged = survey_path.with_extension("gpkg.ka-extract-tmp");
    let _ = std::fs::remove_file(&staged);
    if let Err(err) = strata_storage::survey_gpkg_save::copy_survey_snapshot(survey_path, &staged) {
        attempt.error = Some(err);
        return attempt;
    }
    let result = (|| -> Result<(), String> {
        let conn = Connection::open(&staged).map_err(|e| e.to_string())?;
        for table in &tables {
            let base = sanitize_filename(table);
            let mut dest = output_dir.join(format!("{base}.gpkg"));
            let mut suffix = 2_u32;
            while dest.exists() {
                dest = output_dir.join(format!("{base}_{suffix}.gpkg"));
                suffix += 1;
            }
            if let Err(e) = copy_table_to_gpkg(&conn, table, &dest) {
                let _ = std::fs::remove_file(&dest);
                attempt.failed.push(e);
                continue;
            }
            // Remove R-tree shadow tables if present, then table + metadata.
            let rtree_prefix = format!("rtree_{table}_%");
            let rtree_names: Vec<String> = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE ?1")
                .and_then(|mut s| s.query_map([&rtree_prefix], |r| r.get(0)).map(|it| it.flatten().collect()))
                .unwrap_or_default();
            for rt in rtree_names {
                let _ = conn.execute(&format!("DROP TABLE IF EXISTS {}", quote_ident(&rt)), []);
            }
            let _ = conn.execute(&format!("DROP TABLE IF EXISTS {}", quote_ident(table)), []);
            let _ = conn.execute("DELETE FROM gpkg_geometry_columns WHERE table_name = ?1", [table]);
            let _ = conn.execute("DELETE FROM gpkg_ogr_contents WHERE table_name = ?1", [table]);
            let _ = conn.execute("DELETE FROM gpkg_contents WHERE table_name = ?1", [table]);
            attempt.moved.push(dest);
        }
        conn.execute_batch("VACUUM;").map_err(|e| e.to_string())?;
        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        if check != "ok" {
            return Err(format!("무결성 검사 실패: {check}"));
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&staged);
        attempt.error = Some(e);
        return attempt;
    }
    if attempt.moved.is_empty() {
        let _ = std::fs::remove_file(&staged);
        attempt.error = Some("조사 파일은 그대로 둡니다.".to_owned());
        return attempt;
    }
    let backup = survey_path.with_extension("gpkg.ka-extract-bak");
    let _ = std::fs::remove_file(&backup);
    if std::fs::rename(survey_path, &backup).is_err() || std::fs::rename(&staged, survey_path).is_err() {
        if !survey_path.exists() && backup.exists() {
            let _ = std::fs::rename(&backup, survey_path);
        }
        let _ = std::fs::remove_file(&staged);
        attempt.error = Some("원본 조사 파일을 교체하지 못했습니다.".to_owned());
        return attempt;
    }
    let _ = std::fs::remove_file(&backup);
    attempt.bytes_after = std::fs::metadata(survey_path).map_or(attempt.bytes_before, |m| m.len());
    attempt
}

pub(crate) fn open_dialog(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(survey_path) = app.survey_path.clone().filter(|p| p.is_file()) else {
        app.show_status_message("조사 파일이 없습니다 — 먼저 조사를 열거나 저장한 뒤에 참조 벡터를 밖으로 옮기세요.".to_owned());
        return;
    };
    let names = embedded_reference_vector_names(&survey_path);
    if names.is_empty() {
        app.show_status_message("옮길 참조 벡터가 없습니다 — 조사 파일 안에 들어 있는 참조 벡터가 없습니다.".to_owned());
        return;
    }
    ctx.data_mut(|d| d.insert_temp(dialog_id(), PendingExtract { survey_path, names }));
}

pub(crate) fn render_dialog(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(pending) = ctx.data(|d| d.get_temp::<PendingExtract>(dialog_id())) else {
        return;
    };
    let mut action: Option<bool> = None;
    egui::Window::new("참조 벡터를 조사 파일 밖으로")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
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
        ctx.data_mut(|d| d.remove::<PendingExtract>(dialog_id()));
        if confirmed {
            let out_dir = pending.survey_path.parent().unwrap_or_else(|| Path::new(".")).join("참조지도");
            let attempt = extract_embedded_reference_vectors(&pending.survey_path, &out_dir);
            if let Some(err) = attempt.error {
                app.show_status_message(format!("참조 벡터를 옮기지 못했습니다: {err}"));
            } else {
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
