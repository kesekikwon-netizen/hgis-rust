//! User-configured shared NAAS 분포지형 (`soil_type_geo`) SHP/GPKG archive folder actions
//! (persisted in `strata-rust.ini`, never touching `ka-hgis.ini` or `--snap` environments).

use std::path::PathBuf;

use crate::app_state::StrataAppState;

impl StrataAppState {
    /// Opens a folder picker to configure the shared local soil landform library folder.
    pub(crate) fn pick_soil_library_dir(&mut self) {
        if cfg!(test) {
            return;
        }
        let mut dialog = rfd::FileDialog::new().set_title("공용 분포지형 토양도 보관 폴더 선택");
        // Never call `is_dir()` on UNC shares on the UI thread (Windows SMB timeout freeze).
        if let Some(current) = self.ref_maps.soil_library_dir.as_deref() {
            let raw = current.to_string_lossy();
            if !strata_storage::recent_surveys::is_unc_path(&raw) && current.is_dir() {
                dialog = dialog.set_directory(current);
            }
        }
        if let Some(picked) = dialog.pick_folder() {
            self.set_soil_library_dir(Some(picked));
        }
    }

    /// Applies and persists the shared soil landform library folder (used by UI and tests).
    /// Invalid paths (non-UTF-8, empty, or containing control chars) are ignored without clearing
    /// an already-configured library folder.
    pub(crate) fn set_soil_library_dir(&mut self, dir: Option<PathBuf>) {
        if let Some(ref p) = dir {
            let valid = p.to_str().is_some_and(|s| {
                !s.trim().is_empty() && !s.chars().any(|c| matches!(c, '\r' | '\n' | '\0'))
            });
            if !valid {
                return;
            }
        }
        self.ref_maps.soil_library_dir = dir.clone();
        if self.snap.is_none() {
            if let Some(rust_ini) = self
                .settings_ini
                .as_deref()
                .and_then(crate::user_settings::rust_settings_ini_from_shared)
            {
                crate::rust_settings::save_soil_library_dir(&rust_ini, dir.as_deref());
            }
        }
        match dir {
            Some(path) => {
                self.show_status_message(format!(
                    "공용 토양도 보관 폴더를 지정했습니다: {} (「토양」 클릭 시 자동 반영)",
                    path.display()
                ));
            }
            None => {
                self.show_status_message("공용 토양도 보관 폴더 설정을 해제했습니다.");
            }
        }
    }

    /// Clears the shared soil landform library folder setting.
    pub(crate) fn clear_soil_library_dir(&mut self) {
        self.set_soil_library_dir(None);
    }
}
