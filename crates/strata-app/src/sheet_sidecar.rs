//! Drawing sheet sidecar persistence (`<survey>.strata-sheets.json`, v1)
//! (`target/cpp-ref/src/app/KaDrawingStudioSheets.cpp:93-170`, `KaDrawingSheetSet.cpp:51-162`).
//! Mirrors `survey_map_list.rs` (`<survey>.strata-maps.json`) sidecar conventions.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::app_state::StrataAppState;
use crate::tab_drawing::DrawingTabState;

#[path = "sheet_sidecar_serde.rs"]
mod serde_dto;

use serde_dto::{apply_active, load_stored, save_active, save_stored, SheetSidecarFile};

/// Sidecar schema version; unknown versions are safely ignored with a warning.
pub(crate) const SHEET_SIDECAR_VERSION: u32 = 1;

static SIDECAR_SEQ: AtomicU64 = AtomicU64::new(0);

/// Returns `<survey>.strata-sheets.json` beside `survey`.
#[must_use]
pub(crate) fn sheet_sidecar_path(survey: &Path) -> PathBuf {
    survey.with_extension("strata-sheets.json")
}

fn has_persisted_sheet_state(d: &DrawingTabState) -> bool {
    if !d.stored_sheets.is_empty()
        || d.user_composed
        || d.sheet_center.is_some()
        || !d.item_offsets_mm.is_empty()
        || d.legend_size_mm.is_some()
        || !d.removed_items.is_empty()
        || !d.hidden_legend_rows.is_empty()
        || !d.coord_callouts.is_empty()
    {
        return true;
    }
    let default = DrawingTabState::default();
    d.title_ko != default.title_ko || d.sheet != default.sheet
}

fn unique_tmp_path(target: &Path) -> PathBuf {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("strata-sheets.json");
    let pid = std::process::id();
    let seq = SIDECAR_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.{pid}.{seq}.tmp"))
}

fn atomic_write_json(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let tmp = unique_tmp_path(target);
    let write_res = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        drop(std::fs::remove_file(&tmp));
        return Err(err.to_string());
    }
    if std::fs::rename(&tmp, target).is_ok() {
        return Ok(());
    }
    // Windows fallback when target already exists and direct rename is rejected.
    let backup = unique_tmp_path(target);
    let had_target = target.exists();
    if had_target {
        if let Err(err) = std::fs::rename(target, &backup) {
            drop(std::fs::remove_file(&tmp));
            return Err(err.to_string());
        }
    }
    if let Err(err) = std::fs::rename(&tmp, target) {
        drop(std::fs::remove_file(&tmp));
        if had_target {
            if let Err(restore_err) = std::fs::rename(&backup, target) {
                return Err(format!(
                    "도면 구성 파일 교체({err}) 및 원본 복구({restore_err})에 실패했습니다."
                ));
            }
        }
        return Err(err.to_string());
    }
    if had_target {
        drop(std::fs::remove_file(&backup));
    }
    Ok(())
}

impl StrataAppState {
    /// Writes `<survey>.strata-sheets.json` atomically, or removes an obsolete sidecar when default/empty
    /// (preserving unreadable or future-version sidecars until the user explicitly edits the drawing).
    pub(crate) fn write_survey_sheet_sidecar(&mut self, survey: &Path) -> Result<(), String> {
        let path = sheet_sidecar_path(survey);
        if !has_persisted_sheet_state(&self.drawing) {
            if self.drawing.preserve_unreadable_sidecar {
                return Ok(());
            }
            return match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            };
        }
        let payload = SheetSidecarFile {
            version: SHEET_SIDECAR_VERSION,
            active: Some(save_active(&self.drawing)),
            stored_sheets: self.drawing.stored_sheets.iter().map(save_stored).collect(),
        };
        let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
        atomic_write_json(&path, text.as_bytes())?;
        self.drawing.preserve_unreadable_sidecar = false;
        Ok(())
    }

    /// Restores active and stored drawing sheets from `<survey>.strata-sheets.json` on survey open.
    pub(crate) fn restore_survey_sheet_sidecar(&mut self) {
        self.drop_sheet_pdf();
        self.drawing = DrawingTabState::default();
        let Some(survey) = self.survey_path.clone() else {
            return;
        };
        let path = sheet_sidecar_path(&survey);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                self.drawing.preserve_unreadable_sidecar = true;
                self.show_status_message(format!("도면 구성 파일을 읽지 못했습니다: {e}"));
                return;
            }
        };
        let parsed: SheetSidecarFile = match serde_json::from_slice(&bytes) {
            Ok(file) => file,
            Err(_) => {
                self.drawing.preserve_unreadable_sidecar = true;
                self.show_status_message(
                    "도면 구성 파일이 손상되어 기본 도면으로 열었습니다.",
                );
                return;
            }
        };
        if parsed.version != SHEET_SIDECAR_VERSION {
            self.drawing.preserve_unreadable_sidecar = true;
            self.show_status_message(format!(
                "지원하지 않는 도면 구성 버전(v{})이라 기본 도면으로 열었습니다.",
                parsed.version
            ));
            return;
        }
        if let Some(active) = parsed.active {
            if !apply_active(&mut self.drawing, active) {
                self.drawing.preserve_unreadable_sidecar = true;
                self.show_status_message(
                    "도면 구성 파일의 활성 용지 값이 손상되어 기본 도면으로 열었습니다.",
                );
            }
        }
        self.drawing.stored_sheets = parsed
            .stored_sheets
            .into_iter()
            .filter_map(load_stored)
            .collect();
    }
}

#[cfg(test)]
#[path = "sheet_sidecar_tests.rs"]
mod tests;
