//! 홈에 올 때 아직 모르는 조사의 구역·유구 수를 센다 — C++ `SurveyFacts::probeCountsIfUnknown`·`probeBlockFor`·
//! `countLayers`(core/SurveyFacts.cpp:166-230). 로컬 고정 드라이브의 GPKG 만, 앱에 열린 파일은 건드리지 않고, 읽기만 한다.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use crate::qt_ini::IniFile;
use crate::recent_surveys::normalized_path;
use crate::sqlite_read::open_survey_read_only;
use crate::survey_facts::{lookup_in, now_ms, store_counts};

/// 세지 않는 까닭(ProbeBlock).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeBlock {
    None,
    Disabled,
    EmptyPath,
    Remote,
    NotFixedDrive,
    OpenInApp,
    MissingOrEmpty,
}

/// probeEnabled — KA_HGIS_HOME_PROBE=0 이면 끈다.
#[must_use]
pub fn probe_enabled() -> bool {
    std::env::var("KA_HGIS_HOME_PROBE").map_or(true, |v| v != "0")
}

/// 드라이브 글자의 종류(GetDriveTypeW 를 .NET DriveInfo 로 — unsafe 없이). 이 PC 의 드라이브를 한 번에 읽는다.
#[must_use]
pub fn drive_kinds() -> HashMap<char, String> {
    let script = "[IO.DriveInfo]::GetDrives() | ForEach-Object { $_.Name.Substring(0,1) + '=' + $_.DriveType }";
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    strata_types::process::no_window(&mut cmd);
    let Ok(out) = cmd.output() else { return HashMap::new() };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().split_once('=').and_then(|(d, k)| Some((d.chars().next()?.to_ascii_uppercase(), k.trim().to_owned()))))
        .collect()
}

/// probeBlockFor — `drive_kind` 는 드라이브 글자 → "Fixed"·"Removable"·"Network"…, `open` 은 앱에 열린 조사들.
pub fn probe_block_for(path: &str, open: &[String], drive_kind: &dyn Fn(char) -> Option<String>) -> ProbeBlock {
    if !probe_enabled() {
        return ProbeBlock::Disabled;
    }
    let clean = normalized_path(path);
    if clean.is_empty() {
        return ProbeBlock::EmptyPath;
    }
    if clean.starts_with("//") {
        return ProbeBlock::Remote;
    }
    if cfg!(windows) {
        let letter = clean.chars().next().filter(|_| clean.as_bytes().get(1) == Some(&b':'));
        match letter.and_then(|d| drive_kind(d.to_ascii_uppercase())).as_deref() {
            Some("Network") => return ProbeBlock::Remote,
            Some("Fixed") => {}
            _ => return ProbeBlock::NotFixedDrive,
        }
    }
    if open.iter().any(|o| crate::recent_surveys::same_path(o, &clean)) {
        return ProbeBlock::OpenInApp;
    }
    match std::fs::metadata(&clean) {
        Ok(m) if m.is_file() && m.len() > 0 => ProbeBlock::None,
        _ => ProbeBlock::MissingOrEmpty,
    }
}

/// Tables whose presence in `gpkg_contents` + `sqlite_master` marks a GeoPackage as a Strata survey
/// (`target/cpp-ref/src/app/MainWindowFiles.cpp:2982-2993`).
pub const SURVEY_MARKER_TABLES: [&str; 4] = [
    "survey_area",
    "feature_poly",
    "trial_trench",
    "control_points",
];

/// Fast SQLite table-name-only probe for whether `path` is a Strata survey GeoPackage.
///
/// Queries `sqlite_master` and `gpkg_contents` metadata only without scanning feature rows or
/// decoding WKB geometries (`MainWindowFiles.cpp:2982-2993`). Uses `open_survey_read_only` so
/// probing never writes sidecar files beside the user's file.
#[must_use]
pub fn is_survey_file(path: &Path) -> bool {
    let Ok(conn) = open_survey_read_only(path) else {
        return false;
    };
    let has_contents = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'gpkg_contents' LIMIT 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .is_ok();
    if !has_contents {
        return false;
    }
    conn.query_row(
        "SELECT 1 FROM gpkg_contents c \
         INNER JOIN sqlite_master m ON m.type = 'table' AND m.name = c.table_name \
         WHERE c.data_type = 'features' \
           AND c.table_name IN ('survey_area', 'feature_poly', 'trial_trench', 'control_points') \
         LIMIT 1",
        [],
        |r| r.get::<_, i64>(0),
    )
    .is_ok()
}

/// countLayers — GPKG 의 survey_area, feature_poly + feature_line 도형 수(읽기만). GPKG 가 아니면 None.
#[must_use]
pub fn count_layers(path: &str) -> Option<(i32, i32)> {
    let conn = open_survey_read_only(Path::new(path)).ok()?;
    let (has_contents, has_area, has_poly, has_line) = {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table' \
                 AND name IN ('gpkg_contents', 'survey_area', 'feature_poly', 'feature_line')",
            )
            .ok()?;
        let names = stmt.query_map([], |r| r.get::<_, String>(0)).ok()?;
        let (mut contents, mut area, mut poly, mut line) = (false, false, false, false);
        for name in names.flatten() {
            match name.as_str() {
                "gpkg_contents" => contents = true,
                "survey_area" => area = true,
                "feature_poly" => poly = true,
                "feature_line" => line = true,
                _ => {}
            }
        }
        (contents, area, poly, line)
    };
    if !has_contents {
        return None;
    }
    let count = |present: bool, t: &str| {
        if present {
            conn.query_row(&format!("SELECT count(*) FROM \"{t}\""), [], |r| r.get::<_, i64>(0))
                .unwrap_or(0)
        } else {
            0
        }
    };
    let as_i32 = |n: i64| i32::try_from(n).unwrap_or(i32::MAX);
    let areas = count(has_area, "survey_area");
    let features = count(has_poly, "feature_poly").saturating_add(count(has_line, "feature_line"));
    Some((as_i32(areas), as_i32(features)))
}

/// probeCountsIfUnknown — 아직 개수를 모르는 조사를 `max` 개까지 세어 기록한다. 기록한 수.
///
/// # Errors
/// ini 를 읽거나 쓰지 못함.
pub fn probe_counts_if_unknown(ini: &Path, paths: &[String], open: &[String], max: usize, drive_kind: &dyn Fn(char) -> Option<String>) -> io::Result<usize> {
    if !probe_enabled() {
        return Ok(0);
    }
    let mut file = IniFile::read(ini)?;
    let (mut stored, mut tried) = (0, 0);
    for path in paths {
        if tried >= max {
            break;
        }
        let mut facts = lookup_in(&file, path); // 기록이 맞으면 검수·꾸러미 칸은 그대로 둔다.
        if facts.has_counts() || probe_block_for(path, open, drive_kind) != ProbeBlock::None {
            continue;
        }
        tried += 1;
        let Some((areas, features)) = count_layers(path) else { continue };
        (facts.areas, facts.features, facts.counted_at_ms) = (areas, features, now_ms());
        store_counts(&mut file, path, &facts);
        stored += 1;
    }
    if stored > 0 {
        file.write(ini)?;
    }
    Ok(stored)
}

#[cfg(test)]
#[path = "survey_facts_probe_tests.rs"]
mod tests;

#[cfg(test)]
mod is_survey_file_tests {
    use super::is_survey_file;

    #[test]
    fn table_name_probe_distinguishes_survey_and_plain_gpkg_without_sidecars() {
        let dir = tempfile::tempdir().expect("tempdir");
        let survey = dir.path().join("demo.gpkg");
        std::fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../samples/demo_survey/demo.gpkg"),
            &survey,
        )
        .expect("copy demo");
        assert!(is_survey_file(&survey));
        assert!(!dir.path().join("demo.gpkg-wal").exists());
        assert!(!dir.path().join("demo.gpkg-shm").exists());

        let other = dir.path().join("other.gpkg");
        let conn = rusqlite::Connection::open(&other).expect("sqlite");
        conn.execute_batch(
            "CREATE TABLE gpkg_contents (table_name TEXT NOT NULL, data_type TEXT NOT NULL);
             CREATE TABLE parcels (fid INTEGER PRIMARY KEY);
             INSERT INTO gpkg_contents (table_name, data_type) VALUES ('parcels', 'features');",
        )
        .expect("seed non-survey gpkg");
        drop(conn);
        assert!(!is_survey_file(&other));

        let plain = dir.path().join("not_sqlite.gpkg");
        std::fs::write(&plain, b"not a database").expect("write");
        assert!(!is_survey_file(&plain));
        assert!(!is_survey_file(&dir.path().join("missing.gpkg")));
    }
}
