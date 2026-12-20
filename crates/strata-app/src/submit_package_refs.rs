//! App version line and reference layer descriptions for `README_submit.txt`
//! (`target/cpp-ref/src/core/SubmitReadme.cpp:33-90, 118-119`).

use std::collections::HashSet;
use std::path::Path;

use chrono::{DateTime, Local};
use strata_types::schema::LegendGroup;

use crate::app_state::picture_layers::PICTURE_PREFIX;
use crate::app_state::StrataAppState;
use crate::basemap_tiles::TileKind;
use crate::ref_tile_layers::{history::MAP_1919, DAEDONGYEOJIDO, TERRAIN_MAP};

/// App line written to `README_submit.txt` (`SubmitReadme.cpp:118-119`); never emits `(unknown)`.
pub(super) fn submit_app_line() -> String {
    let ver = env!("CARGO_PKG_VERSION");
    match option_env!("STRATA_GIT_REV")
        .map(str::trim)
        .filter(|rev| !rev.is_empty() && *rev != "unknown")
    {
        Some(rev) => format!("Strata {ver} ({rev})"),
        None => format!("Strata {ver}"),
    }
}

fn file_modified_date(path: &Path) -> String {
    std::fs::metadata(path)
        .ok()
        .filter(|meta| meta.is_file())
        .and_then(|meta| meta.modified().ok())
        .map(|time| DateTime::<Local>::from(time).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "모름".to_owned())
}

/// Verbatim host terms from `target/cpp-ref/src/core/SubmitReadme.cpp:33-40`.
fn terms_for_host(host: &str) -> &'static str {
    let h = host.to_ascii_lowercase();
    if h.contains("vworld") {
        "VWorld 공간정보 오픈플랫폼(국토교통부) 이용 조건"
    } else if h.contains("ngii") || h.contains("nsdi") {
        "국토지리정보원 국토정보플랫폼 이용 조건"
    } else if h.contains("openstreetmap") {
        "© OpenStreetMap 기여자, ODbL"
    } else if h.contains("google") {
        "Google 지도 이용 약관"
    } else {
        "제공처 이용 조건"
    }
}

enum OnlineStatus {
    Source(&'static str, &'static str),
    /// Keyed-only online layer whose required API key is missing, so it is never drawn.
    SkippedUnkeyed,
    NotOnline,
}

fn online_source(key: &str, vworld_key: &str, history_key: &str) -> OnlineStatus {
    // Only the host is recorded — API keys live in URL path/query (`SubmitReadme.cpp:54`).
    let has_vworld = !vworld_key.trim().is_empty();
    let has_history = !history_key.trim().is_empty();
    if key == "vworld_satellite" || key == "vworld_base" {
        // `basemap_tiles.rs:101, 108` — falls back to public xdworld XYZ when VWorld key is empty.
        return if has_vworld {
            OnlineStatus::Source("api.vworld.kr", "wmts")
        } else {
            OnlineStatus::Source("xdworld.vworld.kr", "xyz")
        };
    }
    if key == "vworld_cadastral_wms" {
        return if has_vworld {
            OnlineStatus::Source("api.vworld.kr", "wms")
        } else {
            OnlineStatus::SkippedUnkeyed
        };
    }
    if key == DAEDONGYEOJIDO.key {
        return OnlineStatus::Source("map.ngii.go.kr", "wms");
    }
    if key == TERRAIN_MAP.key {
        return OnlineStatus::Source("tile.opentopomap.org", "xyz");
    }
    if key == MAP_1919.key {
        return if has_history {
            OnlineStatus::Source("hgis.history.go.kr", "wmts")
        } else {
            OnlineStatus::SkippedUnkeyed
        };
    }
    OnlineStatus::NotOnline
}

fn has_visible_vworld_layer(app: &StrataAppState) -> bool {
    let active_basemap = app.basemap_kind_to_paint();
    app.left_layers.entries.iter().any(|entry| {
        if !app.home_map.real_survey.is_layer_visible(&entry.label_ko) {
            return false;
        }
        match entry.layer_key.as_str() {
            "vworld_satellite" => active_basemap == Some(TileKind::Satellite),
            "vworld_base" => active_basemap == Some(TileKind::Base),
            "vworld_cadastral_wms" => true,
            _ => false,
        }
    })
}

/// Lists visible reference, cadastral, and active basemap layers actually drawn onto the sheet
/// for `README_submit.txt` (`SubmitReadme.cpp:66-90`).
pub(crate) fn submit_reference_lines(app: &mut StrataAppState) -> Vec<String> {
    // Query the VWorld credential store lazily only when a visible VWorld layer will be listed.
    let vworld_key = if has_visible_vworld_layer(app) {
        app.vworld_api_key.get_with_change().0.to_owned()
    } else {
        String::new()
    };
    let history_key = app.history_gis_key.clone();
    submit_reference_lines_with(app, &vworld_key, &history_key)
}

pub(crate) fn submit_reference_lines_with(
    app: &StrataAppState,
    vworld_key: &str,
    history_key: &str,
) -> Vec<String> {
    let today = Local::now().format("%Y-%m-%d").to_string();
    let active_basemap = app.basemap_kind_to_paint();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut lines = Vec::new();

    for entry in &app.left_layers.entries {
        if !matches!(
            entry.group,
            LegendGroup::Cadastral | LegendGroup::ReferenceMap | LegendGroup::Basemap
        ) {
            continue;
        }
        if !app.home_map.real_survey.is_layer_visible(&entry.label_ko) {
            continue;
        }
        // Omit picture layers until Drawing Studio actually renders pictures onto sheets.
        if entry.layer_key.starts_with(PICTURE_PREFIX) {
            continue;
        }
        if entry.layer_key == "vworld_satellite" && active_basemap != Some(TileKind::Satellite) {
            continue;
        }
        if entry.layer_key == "vworld_base" && active_basemap != Some(TileKind::Base) {
            continue;
        }
        if !seen.insert(entry.layer_key.as_str()) {
            continue;
        }

        if entry.layer_key.starts_with(crate::heritage_run::KEY_PREFIX) {
            let date = app
                .ref_vectors
                .file_of(&entry.layer_key)
                .map(file_modified_date)
                .unwrap_or_else(|| "모름".to_owned());
            // Verbatim from `SubmitReadme.cpp:48-49`.
            lines.push(format!(
                "- 「{}」 · 국가유산 공간정보(인트라넷에서 받음) · 받은 날짜 {date} · 배포 제한 자료라 원본 파일은 넣지 않았습니다",
                entry.label_ko
            ));
            continue;
        }

        match online_source(&entry.layer_key, vworld_key, history_key) {
            OnlineStatus::Source(host, provider) => {
                // Verbatim from `SubmitReadme.cpp:55-56`.
                lines.push(format!(
                    "- 「{}」 · 온라인 지도 {host} ({provider}) · 도면에 그린 날 {today} · {}",
                    entry.label_ko,
                    terms_for_host(host)
                ));
                continue;
            }
            OnlineStatus::SkippedUnkeyed => continue,
            OnlineStatus::NotOnline => {}
        }

        if let Some(file) = app.ref_vectors.file_of(&entry.layer_key) {
            let file_name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| entry.label_ko.clone());
            let date = file_modified_date(file);
            // Verbatim from `SubmitReadme.cpp:59-60`.
            lines.push(format!(
                "- 「{}」 · 파일 {file_name} · 파일 날짜 {date}",
                entry.label_ko
            ));
            continue;
        }

        // Fallback for non-file reference/cadastral entries (e.g. `cadastral_copied`, `SubmitReadme.cpp:62`).
        lines.push(format!(
            "- 「{}」 · {}",
            entry.label_ko,
            entry.group.label_ko()
        ));
    }

    lines
}
