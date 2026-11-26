//! `[print]` INI persistence (6 keys matching C++ `KaPrintDialog.cpp:534-561`).

use std::path::Path;

use strata_layout::sheet_composer::SheetPaperSize;
use strata_storage::qt_ini::{escaped_string, read_string, IniFile};

use crate::app_state::StrataAppState;

const SECTION: &str = "print";

/// `[print]` section values matching C++ `QSettings` keys:
/// `printer`, `sheet` (None=unset, Some(0)=A4, Some(1)=A3), `overlap` (10.0), `dpi` (300),
/// `marks` (true), `overview` (true).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PrintIniSettings {
    pub(crate) printer: String,
    pub(crate) sheet: Option<i32>,
    pub(crate) overlap: f64,
    pub(crate) dpi: u32,
    pub(crate) marks: bool,
    pub(crate) overview: bool,
}

impl Default for PrintIniSettings {
    fn default() -> Self {
        Self {
            printer: String::new(),
            sheet: None,
            overlap: 10.0,
            dpi: 300,
            marks: true,
            overview: true,
        }
    }
}

impl PrintIniSettings {
    #[must_use]
    pub(crate) fn paper_size(&self) -> SheetPaperSize {
        if self.sheet == Some(1) { SheetPaperSize::A3 } else { SheetPaperSize::A4 }
    }
}

fn parse_bool(raw: &str, default: bool) -> bool {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => true,
        "false" | "0" | "no" => false,
        _ => default,
    }
}

/// Reads `[print]` 6 keys from `IniFile` (`KaPrintDialog.cpp:534-550`).
pub(crate) fn load_print_settings(path: &Path) -> Result<PrintIniSettings, String> {
    let ini = IniFile::read(path).map_err(|e| e.to_string())?;
    let mut s = PrintIniSettings::default();
    if let Some(v) = ini.value(SECTION, "printer") {
        s.printer = read_string(v).trim().to_owned();
    }
    if let Some(v) = ini.value(SECTION, "sheet") {
        if let Ok(parsed) = v.trim().parse::<i32>() {
            if parsed == 0 || parsed == 1 {
                s.sheet = Some(parsed);
            }
        }
    }
    if let Some(v) = ini.value(SECTION, "overlap") {
        if let Ok(parsed) = v.trim().parse::<f64>() {
            if parsed.is_finite() {
                s.overlap = parsed.clamp(0.0, 30.0);
            }
        }
    }
    if let Some(v) = ini.value(SECTION, "dpi") {
        if let Ok(parsed) = v.trim().parse::<u32>() {
            if parsed == 300 || parsed == 600 {
                s.dpi = parsed;
            }
        }
    }
    if let Some(v) = ini.value(SECTION, "marks") {
        s.marks = parse_bool(v, s.marks);
    }
    if let Some(v) = ini.value(SECTION, "overview") {
        s.overview = parse_bool(v, s.overview);
    }
    Ok(s)
}

/// Writes `[print]` 6 keys to `IniFile` atomically (`KaPrintDialog.cpp:552-561`).
pub(crate) fn save_print_settings(path: &Path, settings: &PrintIniSettings) -> Result<(), String> {
    let mut ini = IniFile::read(path).map_err(|e| e.to_string())?;
    let printer = settings.printer.trim();
    if !printer.is_empty() {
        ini.set_value(SECTION, "printer", &escaped_string(printer));
    }
    if let Some(raw_sheet) = settings.sheet {
        let sheet = i32::from(raw_sheet == 1);
        ini.set_value(SECTION, "sheet", &sheet.to_string());
    }
    let overlap = if settings.overlap.is_finite() {
        settings.overlap.clamp(0.0, 30.0)
    } else {
        10.0
    };
    ini.set_value(SECTION, "overlap", &overlap.to_string());
    let dpi = if settings.dpi == 600 { 600 } else { 300 };
    ini.set_value(SECTION, "dpi", &dpi.to_string());
    ini.set_value(SECTION, "marks", if settings.marks { "true" } else { "false" });
    ini.set_value(SECTION, "overview", if settings.overview { "true" } else { "false" });
    ini.write(path).map_err(|e| e.to_string())
}

impl StrataAppState {
    /// Initializes print tab defaults on open (`KaPrintDialog.cpp:219-223`): loads `[print]` INI
    /// once if attached and evaluates `single_sheet` from `fit.actualSize` without clobbering
    /// a session choice on revisit.
    pub(crate) fn prepare_print_tab_open(&mut self) {
        if !self.printing.ini_loaded {
            if let Some(path) = self.settings_ini.clone() {
                match load_print_settings(&path) {
                    Ok(loaded) => self.printing.apply_ini_settings(&loaded),
                    Err(why) => {
                        self.show_status_message(format!("인쇄 설정을 읽지 못했습니다: {why}"));
                    }
                }
            }
            self.printing.ini_loaded = true;
        }
        let drawing_mm = [self.drawing.sheet.width_mm, self.drawing.sheet.height_mm];
        if !self.printing.single_sheet_user_chosen
            && self.printing.single_sheet_default_drawing_mm != Some(drawing_mm)
        {
            self.printing.single_sheet = self.printing.default_single_sheet_for(drawing_mm);
            self.printing.single_sheet_default_drawing_mm = Some(drawing_mm);
        }
    }

    /// Persists `[print]` INI settings after a successful print or tiled PDF save without silent drops.
    pub(crate) fn save_print_settings_to_ini(&mut self) {
        let Some(path) = self.settings_ini.clone() else {
            return;
        };
        let settings = self.printing.to_ini_settings();
        if let Err(why) = save_print_settings(&path, &settings) {
            self.show_status_message(format!("인쇄 설정을 저장하지 못했습니다: {why}"));
        }
    }
}

#[cfg(test)]
#[path = "print_settings_ini_tests.rs"]
mod tests;
