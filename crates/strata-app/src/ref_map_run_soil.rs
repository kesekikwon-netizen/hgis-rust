//! Soil-specific 4-tier local/online resolution and `ka-hgis-scope.json` provenance helpers:
//! Tier 0 (`kept_soil_map`) -> Tier 1 (shared `soil_library_dir`) -> Tier 2 (online NAAS WFS)
//! -> Tier 3 (legacy C++ `토양도_흙토람.gpkg` fallback with zero-proliferation derived reuse).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use strata_engine::{PolygonRings, Scope};
use strata_refmap::soil_local::{find_legacy_cpp_gpkgs, prepare_from_legacy_gpkg, prepare_from_library};
use strata_refmap::soil_prepare;
use strata_refmap::transfer::{Download, Prepared, Stopped, Why};

use super::super::{same_scope, RefMapKind, SCOPE_NOTE, SOIL};

pub(super) const SOIL_LIB_DONE: &str = "공용 토양도 보관 폴더에서 분포지형을 불러왔습니다.";
pub(super) const SOIL_LEGACY_DONE: &str = "조사 폴더의 기존 토양도(흙토람)를 불러왔습니다. 전체 갱신은 '토양' 우클릭 → '분포지형 내려받기'를 이용하세요.";
pub(super) const SOIL_LIB_MISS_OFFLINE: &str = "공용 토양도 보관 폴더에서 이 범위의 분포지형 자료를 찾지 못했고, 인터넷 접속이 꺼져 있어 토양도 서버에 연결할 수 없습니다.";
pub(super) const SOIL_UNAVAILABLE_HOW: &str = "흙토람(국립농업과학원) 분포지형 서버 점검 중에는 '토양' 우클릭 → VWorld 토양 주제도(배수등급·유효토심·심토토성·자갈함량·산림입지토양도), DEM 기반 지형분류도, 공용 토양도 보관 폴더, 또는 SHP·GPKG 불러오기를 이용하세요.";

/// Provenance recorded in `ka-hgis-scope.json` beside a prepared reference map.
pub(super) enum ScopeNote {
    Standard { complete: bool },
    SoilLibrary { library_dir: String },
    LegacyCpp { origin: String, mtime_secs: u64, size: u64 },
}

/// Completed single-file manual soil import (`토양도 파일 불러오기(SHP·GPKG)`).
pub(crate) struct LocalSoilImportDone {
    pub(crate) file_name: String,
    pub(crate) result: Result<(PathBuf, Option<[f64; 4]>, u32), String>,
}

/// Completed reference-map worker result decoupled from `Prepared.warnings`.
pub(super) struct DoneOutcome {
    pub(super) prepared: Prepared,
    pub(super) done_status: Option<String>,
    pub(super) note: ScopeNote,
    /// True when an already-derived legacy file was reused in-place (skip writing a new scope note).
    pub(super) reused_existing: bool,
}

fn normalized_dir_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let trimmed = raw.trim_end_matches('/');
    if cfg!(windows) { trimmed.to_ascii_lowercase() } else { trimmed.to_owned() }
}

pub(super) fn write_outcome_scope_note(
    folder: &Path,
    radius: f64,
    scope: &[PolygonRings],
    note: &ScopeNote,
) -> std::io::Result<()> {
    let json = match note {
        ScopeNote::Standard { complete } => serde_json::json!({
            "radius_m": radius,
            "complete": complete,
            "scope": scope,
            "source": "standard",
        }),
        ScopeNote::SoilLibrary { library_dir } => serde_json::json!({
            "radius_m": radius,
            "complete": true,
            "scope": scope,
            "source": "soil_library",
            "library_dir": library_dir,
        }),
        ScopeNote::LegacyCpp { origin, mtime_secs, size } => serde_json::json!({
            "radius_m": radius,
            "complete": false,
            "scope": scope,
            "source": "legacy_cpp",
            "legacy_origin": origin,
            "legacy_mtime_secs": mtime_secs,
            "legacy_size": size,
        }),
    };
    std::fs::write(folder.join(SCOPE_NOTE), json.to_string())
}

/// Tier 0 cache lookup for `SOIL`: respects `library_dir` provenance so changing or clearing
/// `soil_library_dir` automatically invalidates an old library-derived cache without UI-thread I/O.
pub(super) fn kept_soil_map(
    survey_folder: &Path,
    kind: &RefMapKind,
    scope: &[PolygonRings],
    active_library_dir: Option<&Path>,
) -> Option<PathBuf> {
    let active_key = active_library_dir.map(normalized_dir_key);
    let mut newest: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(survey_folder).ok()?.flatten() {
        let folder = entry.path();
        let is_ours = folder.is_dir()
            && folder.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ka-hgis-reference-"));
        let file = folder.join(kind.file_name);
        if !is_ours || !file.is_file() {
            continue;
        }
        let Some(note) = std::fs::read(folder.join(SCOPE_NOTE)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else {
            continue;
        };
        let same_radius = note["radius_m"].as_f64().is_some_and(|r| (r - kind.radius_m).abs() < 1e-6);
        let whole = note["complete"].as_bool() == Some(true);
        let source_ok = match note["source"].as_str() {
            Some("soil_library") => note["library_dir"].as_str().zip(active_key.as_deref()).is_some_and(|(a, b)| a == b),
            Some("legacy_cpp") => false,
            _ => true,
        };
        let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if let (true, true, true, true, Some(written)) = (same_radius, whole, source_ok, same_scope(&note["scope"], scope), written) {
            if newest.as_ref().is_none_or(|(known, _)| written > *known) && strata_engine::table_facts(&file, kind.table).is_ok() {
                newest = Some((written, file));
            }
        }
    }
    newest.map(|(_, file)| file)
}

fn kept_legacy_derived(
    survey_folder: &Path,
    scope: &[PolygonRings],
    origin: &str,
    mtime_secs: u64,
    size: u64,
) -> Option<(PathBuf, u64)> {
    let mut newest: Option<(SystemTime, PathBuf, u64)> = None;
    for entry in std::fs::read_dir(survey_folder).ok()?.flatten() {
        let folder = entry.path();
        let is_ours = folder.is_dir()
            && folder.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ka-hgis-reference-"));
        let file = folder.join(SOIL.file_name);
        if !is_ours || !file.is_file() {
            continue;
        }
        let Some(note) = std::fs::read(folder.join(SCOPE_NOTE)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else {
            continue;
        };
        let is_legacy = note["source"].as_str() == Some("legacy_cpp");
        let same_radius = note["radius_m"].as_f64().is_some_and(|r| (r - SOIL.radius_m).abs() < 1e-6);
        let same_origin = note["legacy_origin"].as_str() == Some(origin)
            && note["legacy_mtime_secs"].as_u64() == Some(mtime_secs)
            && note["legacy_size"].as_u64() == Some(size);
        let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if let (true, true, true, true, Some(written)) = (is_legacy, same_radius, same_origin, same_scope(&note["scope"], scope), written) {
            if newest.as_ref().is_none_or(|(known, _, _)| written > *known) {
                if let Ok(facts) = strata_engine::table_facts(&file, SOIL.table) {
                    newest = Some((written, file, facts.rows));
                }
            }
        }
    }
    newest.map(|(_, file, rows)| (file, rows))
}

fn legacy_fingerprint(survey_folder: &Path, file: &Path) -> (String, u64, u64) {
    let origin = file
        .strip_prefix(survey_folder)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/");
    let meta = std::fs::metadata(file).ok();
    let mtime_secs = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let size = meta.map_or(0, |m| m.len());
    (origin, mtime_secs, size)
}

fn try_legacy_fallback(
    scope: &Scope,
    requested: &Path,
    survey_folder: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<Option<DoneOutcome>, Stopped> {
    let shape = scope.polygons().ok();
    for legacy_file in find_legacy_cpp_gpkgs(survey_folder) {
        let (origin, mtime_secs, size) = legacy_fingerprint(survey_folder, &legacy_file);
        if let Some(ref rings) = shape {
            if let Some((reused, rows)) = kept_legacy_derived(survey_folder, rings, &origin, mtime_secs, size) {
                let folder = reused.parent().unwrap_or(survey_folder).to_path_buf();
                return Ok(Some(DoneOutcome {
                    prepared: Prepared { folder, gpkg: reused, rows, warnings: Vec::new() },
                    done_status: Some(SOIL_LEGACY_DONE.to_owned()),
                    note: ScopeNote::LegacyCpp { origin, mtime_secs, size },
                    reused_existing: true,
                }));
            }
        }
        if let Some(prepared) = prepare_from_legacy_gpkg(scope, requested, &legacy_file, stop)? {
            return Ok(Some(DoneOutcome {
                prepared,
                done_status: Some(SOIL_LEGACY_DONE.to_owned()),
                note: ScopeNote::LegacyCpp { origin, mtime_secs, size },
                reused_existing: false,
            }));
        }
    }
    Ok(None)
}

/// Executes Tiers 1 -> 2 -> 3 for `SOIL` off the UI thread.
pub(super) fn run_soil_worker(
    scope: &Scope,
    requested: &Path,
    survey_folder: &Path,
    library_dir: Option<&Path>,
    is_online: bool,
    download: Download<'_>,
    stop: &dyn Fn() -> bool,
) -> Result<DoneOutcome, Stopped> {
    // Tier 1: user-configured shared soil landform library folder (works offline and online).
    if let Some(lib) = library_dir {
        if let Some(prepared) = prepare_from_library(scope, requested, Some(survey_folder), lib, stop)? {
            return Ok(DoneOutcome {
                prepared,
                done_status: Some(SOIL_LIB_DONE.to_owned()),
                note: ScopeNote::SoilLibrary { library_dir: normalized_dir_key(lib) },
                reused_existing: false,
            });
        }
    }
    // Tier 2: online NAAS (흙토람) WFS exact C++ route when online.
    let mut naas_service_error: Option<String> = None;
    if is_online {
        match soil_prepare::prepare(scope, requested, download, stop) {
            Ok(prepared) => {
                let complete = prepared.warnings.is_empty();
                return Ok(DoneOutcome {
                    prepared,
                    done_status: None,
                    note: ScopeNote::Standard { complete },
                    reused_existing: false,
                });
            }
            Err(Stopped::Cancelled(m)) => return Err(Stopped::Cancelled(m)),
            Err(Stopped::Failed(Why::Service, reason)) => naas_service_error = Some(reason),
            Err(other) => return Err(other),
        }
    }
    // Tier 3: legacy C++ `토양도_흙토람.gpkg` fallback (offline or NAAS service/503 outage).
    if let Some(legacy) = try_legacy_fallback(scope, requested, survey_folder, stop)? {
        return Ok(legacy);
    }
    if let Some(reason) = naas_service_error {
        return Err(Stopped::Failed(Why::Service, reason));
    }
    let msg = if library_dir.is_some() { SOIL_LIB_MISS_OFFLINE } else { SOIL.offline };
    Err(Stopped::Failed(Why::Service, msg.to_owned()))
}
