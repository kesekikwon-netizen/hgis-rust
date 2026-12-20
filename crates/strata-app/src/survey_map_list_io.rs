//! Serde DTOs, atomic JSON sidecar I/O, and workspace fingerprint helpers for `survey_map_list`.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::feature_style::StyleMode;
use crate::real_survey::{LabelView, MAX_LABEL_SIZE_TENTHS, MIN_LABEL_SIZE_TENTHS};
use crate::survey_style::{DomainStyle, LabelRule};

pub(super) const VERSION: u32 = 1;
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct KeptRow {
    pub(super) key: String,
    pub(super) title: String,
    pub(super) visible: bool,
    pub(super) opacity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) file: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) table: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) raw_local: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) knock_out_white: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct StyleDto {
    pub(super) fill: [u8; 4],
    pub(super) stroke: [u8; 4],
    pub(super) stroke_width_mm: f32,
    pub(super) marker_size_mm: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) casing: Option<([u8; 4], f32)>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) mode: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) dashed: bool,
}

impl StyleDto {
    pub(super) fn from_style(s: DomainStyle) -> Self {
        let mode = match s.mode { StyleMode::Single => "single", StyleMode::ByKind => "by_kind", StyleMode::Preset => "preset" };
        Self { fill: s.fill, stroke: s.stroke, stroke_width_mm: s.stroke_width_mm, marker_size_mm: s.marker_size_mm, casing: s.casing, mode: mode.to_owned(), dashed: s.dashed }
    }

    pub(super) fn into_style(self) -> Option<DomainStyle> {
        if !(self.stroke_width_mm.is_finite() && self.stroke_width_mm > 0.0 && self.marker_size_mm.is_finite() && self.marker_size_mm > 0.0) {
            return None;
        }
        let mode = match self.mode.as_str() { "by_kind" => StyleMode::ByKind, "preset" => StyleMode::Preset, _ => StyleMode::Single };
        let casing = self.casing.filter(|&(_, w)| w.is_finite() && w > 0.0);
        Some(DomainStyle { fill: self.fill, stroke: self.stroke, stroke_width_mm: self.stroke_width_mm, marker_size_mm: self.marker_size_mm, casing, mode, dashed: self.dashed })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum LabelRuleDto {
    NameWithArea { field: String },
    Area1,
    Area2,
    Field { field: String },
    Empty,
    None,
}

impl LabelRuleDto {
    fn from_rule(rule: &LabelRule) -> Self {
        match rule {
            LabelRule::NameWithArea(f) => Self::NameWithArea { field: f.clone() },
            LabelRule::Area1 => Self::Area1,
            LabelRule::Area2 => Self::Area2,
            LabelRule::Field(f) => Self::Field { field: f.clone() },
            LabelRule::Empty => Self::Empty,
            LabelRule::None => Self::None,
        }
    }

    fn into_rule(self) -> LabelRule {
        match self {
            Self::NameWithArea { field } if !field.is_empty() => LabelRule::NameWithArea(field),
            Self::NameWithArea { .. } | Self::Area1 => LabelRule::Area1,
            Self::Area2 => LabelRule::Area2,
            Self::Field { field } if !field.is_empty() => LabelRule::Field(field),
            Self::Field { .. } | Self::Empty => LabelRule::Empty,
            Self::None => LabelRule::None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct LabelViewDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) rule: Option<LabelRuleDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) size_tenths: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) color_rgb: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) halo: Option<bool>,
}

impl LabelViewDto {
    pub(super) fn from_view(v: &LabelView) -> Option<Self> {
        let dto = Self { rule: v.rule.as_ref().map(LabelRuleDto::from_rule), size_tenths: v.size_tenths, color_rgb: v.color_rgb, halo: v.halo };
        (dto.rule.is_some() || dto.size_tenths.is_some() || dto.color_rgb.is_some() || dto.halo.is_some()).then_some(dto)
    }

    pub(super) fn into_view(self) -> Option<LabelView> {
        let size_tenths = self.size_tenths.filter(|&t| t > 0).map(|t| t.clamp(MIN_LABEL_SIZE_TENTHS, MAX_LABEL_SIZE_TENTHS));
        let view = LabelView { rule: self.rule.map(LabelRuleDto::into_rule), size_tenths, color_rgb: self.color_rgb, halo: self.halo };
        (view.rule.is_some() || view.size_tenths.is_some() || view.color_rgb.is_some() || view.halo.is_some()).then_some(view)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct KeptList {
    pub(super) version: u32,
    #[serde(default)]
    pub(super) rows: Vec<KeptRow>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) layer_styles: BTreeMap<String, StyleDto>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) label_views: BTreeMap<String, LabelViewDto>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) layer_visible: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) label_visible: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) workspace_base_sha256: Option<String>,
}

impl KeptList {
    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.layer_styles.is_empty() && self.label_views.is_empty() && self.layer_visible.is_empty() && self.label_visible.is_empty()
    }
}

/// The list beside a survey file: `<name>.strata-maps.json`.
pub(crate) fn list_path(survey: &Path) -> PathBuf {
    survey.with_extension("strata-maps.json")
}

/// Canonical SHA-256 of the survey's QGIS base workspace XML (`qgis_projects`/`.qgz`/`.qgs`), if any.
pub(super) fn workspace_base_sha256(survey: &Path) -> Option<String> {
    strata_storage::qgis_project::read_workspace_xml_with_fallback(survey).ok().flatten().map(|ws| ws.base_sha256)
}

pub(super) fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn read_list(path: &Path) -> Option<KeptList> {
    let list = serde_json::from_slice::<KeptList>(&std::fs::read(path).ok()?).ok()?;
    (list.version == VERSION).then_some(list)
}

/// Removes `path` only when it parses as a valid v1 sidecar (preserving unreadable or newer sidecars).
pub(super) fn remove_if_owned(path: &Path) -> io::Result<()> {
    if !path.exists() || read_list(path).is_none() { return Ok(()); }
    match std::fs::remove_file(path) { Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e), _ => Ok(()) }
}

fn unique_tmp_path(target: &Path, suffix: &str) -> PathBuf {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("strata-maps.json");
    parent.join(format!(".{name}.{}.{}.{suffix}", std::process::id(), TMP_SEQ.fetch_add(1, Ordering::Relaxed)))
}

fn create_unique_tmp(target: &Path) -> io::Result<(PathBuf, File)> {
    for _ in 0..32 {
        let tmp = unique_tmp_path(target, "tmp");
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "failed to allocate sidecar temp file"))
}

/// Writes `bytes` to `target` atomically via sibling `.tmp` + `sync_all` + rename (Windows backup-swap).
pub(super) fn atomic_write_json(target: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) { std::fs::create_dir_all(parent)?; }
    let (tmp, mut file) = create_unique_tmp(target)?;
    if let Err(err) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    drop(file);
    if std::fs::rename(&tmp, target).is_ok() { return Ok(()); }
    let (backup, had_target) = (unique_tmp_path(target, "bak"), target.exists());
    if had_target {
        if let Err(err) = std::fs::rename(target, &backup) { let _ = std::fs::remove_file(&tmp); return Err(err); }
    }
    if let Err(err) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        if had_target { let _ = std::fs::rename(&backup, target); }
        return Err(err);
    }
    if had_target { let _ = std::fs::remove_file(&backup); }
    Ok(())
}

/// Checks whether a text column in `table` holds at least one non-empty string cell.
pub(super) fn table_column_has_text(file: &Path, table: &str, facts: &strata_engine::TableFacts, column: &str) -> bool {
    if !facts.columns.iter().any(|(n, k)| n == column && *k == strata_engine::ColumnKind::Text) { return false; }
    let mut found = false;
    let _ = strata_engine::read_table(file, table, &[column], &mut |row| {
        if matches!(row.cells.first(), Some(strata_engine::Cell::Text(s)) if !s.trim().is_empty()) {
            found = true;
            return false;
        }
        true
    });
    found
}

/// Resolves `<folder>/측량등고선/<stem>/contours.gpkg` for `contour:<stem>:{lines,points}`.
pub(super) fn contour_fallback_file(folder: &Path, key: &str) -> Option<PathBuf> {
    let rest = key.strip_prefix("contour:")?;
    let stem = rest.strip_suffix(":lines").or_else(|| rest.strip_suffix(":points"))?;
    if stem.is_empty() || stem == "." || stem == ".." || stem.contains(['/', '\\']) { return None; }
    let candidate = folder.join("측량등고선").join(stem).join("contours.gpkg");
    candidate.is_file().then_some(candidate)
}
