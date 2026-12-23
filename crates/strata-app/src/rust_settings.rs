//! Rust-only user settings file (`strata-rust.ini`) next to `ka-hgis.ini` (SND1b).
//!
//! `ka-hgis.ini` is shared with the C++ app and is never touched for Rust-only preferences.
//! Format: UTF-8 `key=value` lines after a first comment line; unknown keys are preserved.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use strata_types::theme_display::SoundLevel;
use strata_types::theme_tokens_base::AppThemeKind;

pub(crate) const HEADER_COMMENT: &str =
    "; Strata Rust app settings (UTF-8, key=value; separate from ka-hgis.ini)";
pub(crate) const KEY_SOUND_LEVEL: &str = "sound_level";
pub(crate) const KEY_APP_THEME: &str = "theme";
pub(crate) const KEY_SOIL_LIBRARY_DIR: &str = "soil_library_dir";

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn sound_level_to_value(level: SoundLevel) -> &'static str {
    match level {
        SoundLevel::Normal => "normal",
        SoundLevel::Quiet => "quiet",
        SoundLevel::Off => "off",
    }
}

fn sound_level_from_value(raw: &str) -> SoundLevel {
    match raw.trim() {
        "normal" => SoundLevel::Normal,
        "quiet" => SoundLevel::Quiet,
        "off" => SoundLevel::Off,
        _ => SoundLevel::Quiet,
    }
}

fn load_ini_value(path: &Path, target_key: &str) -> Option<String> {
    let raw = std::fs::read_to_string(path).ok()?;
    let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let mut found = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == target_key {
                found = Some(v.to_owned());
            }
        }
    }
    found
}

fn save_ini_value(path: &Path, target_key: &str, value: &str) {
    rewrite_ini_key(path, target_key, Some(value));
}

fn remove_ini_value(path: &Path, target_key: &str) {
    if !path.exists() {
        return;
    }
    rewrite_ini_key(path, target_key, None);
}

fn rewrite_ini_key(path: &Path, target_key: &str, new_value: Option<&str>) {
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let mut entries: Vec<String> = Vec::new();
    let mut wrote = false;
    if let Ok(existing) = std::fs::read_to_string(path) {
        let text = existing.strip_prefix('\u{feff}').unwrap_or(&existing);
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
                continue;
            }
            if let Some((raw_k, raw_v)) = line.split_once('=') {
                let key = raw_k.trim();
                if key.is_empty() {
                    continue;
                }
                if key == target_key {
                    if let Some(val) = new_value {
                        if !wrote {
                            entries.push(format!("{target_key}={val}"));
                            wrote = true;
                        }
                    }
                } else {
                    entries.push(format!("{key}={raw_v}"));
                }
            }
        }
    }
    if let Some(val) = new_value {
        if !wrote {
            entries.push(format!("{target_key}={val}"));
        }
    }
    let mut out = String::with_capacity(HEADER_COMMENT.len() + entries.len() * 24 + 2);
    out.push_str(HEADER_COMMENT);
    out.push('\n');
    for entry in &entries {
        out.push_str(entry);
        out.push('\n');
    }
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "strata-rust.ini".to_owned());
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{name}.{}.{seq}.tmp", std::process::id()));
    if std::fs::write(&tmp, out.as_bytes()).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    if std::fs::rename(&tmp, path).is_err() {
        // Windows `rename` can fail when the target already exists; remove and retry cleanly.
        let _ = std::fs::remove_file(path);
        if std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

#[must_use]
pub(crate) fn load_sound_level(path: &Path) -> SoundLevel {
    load_ini_value(path, KEY_SOUND_LEVEL)
        .as_deref()
        .map_or(SoundLevel::Quiet, sound_level_from_value)
}

pub(crate) fn save_sound_level(path: &Path, level: SoundLevel) {
    save_ini_value(path, KEY_SOUND_LEVEL, sound_level_to_value(level));
}

#[must_use]
pub(crate) fn load_app_theme(path: &Path) -> AppThemeKind {
    load_ini_value(path, KEY_APP_THEME)
        .as_deref()
        .map_or(AppThemeKind::Dark, AppThemeKind::from_key)
}

pub(crate) fn save_app_theme(path: &Path, theme: AppThemeKind) {
    save_ini_value(path, KEY_APP_THEME, theme.key());
}

#[must_use]
pub(crate) fn load_soil_library_dir(path: &Path) -> Option<PathBuf> {
    let raw = load_ini_value(path, KEY_SOIL_LIBRARY_DIR)?;
    let decoded = if raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2 {
        serde_json::from_str::<String>(&raw).ok()?
    } else {
        raw.trim().to_owned()
    };
    if decoded.trim().is_empty() || decoded.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
        return None;
    }
    Some(PathBuf::from(decoded))
}

pub(crate) fn save_soil_library_dir(path: &Path, dir: Option<&Path>) {
    let Some(dir) = dir else {
        remove_ini_value(path, KEY_SOIL_LIBRARY_DIR);
        return;
    };
    let Some(text) = dir.to_str() else {
        return;
    };
    if text.trim().is_empty() {
        remove_ini_value(path, KEY_SOIL_LIBRARY_DIR);
        return;
    }
    if text.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
        return;
    }
    let needs_quote = text.starts_with('"') || text != text.trim();
    let encoded = if needs_quote {
        match serde_json::to_string(text) {
            Ok(quoted) => quoted,
            Err(_) => return,
        }
    } else {
        text.to_owned()
    };
    save_ini_value(path, KEY_SOIL_LIBRARY_DIR, &encoded);
}

#[cfg(test)]
#[path = "rust_settings_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "rust_settings_tests_b.rs"]
mod tests_b;
