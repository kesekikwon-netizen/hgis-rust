//! App version line and reference layer descriptions for `README_submit.txt`
//! (`target/cpp-ref/src/core/SubmitReadme.cpp:33-90, 118-119`).

use std::collections::HashSet;
use std::path::Path;

use chrono::{DateTime, Local};
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::basemap_tiles::TileKind;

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
        .and_then(|meta| meta.modified())
        .map(|time| DateTime::<Local>::from(time).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| "모름".to_owned())
}

fn terms_for_host(host: &str) -> &'static str {
    let h = host.to_ascii_lowercase();
    if h.contains("vworld") {
        "VWorld 공간정보 오픈플랫폼(국토교통부) 이용 조건"
    } else if h.contains("ngii") || h.contains("nsdi") {
        "국토지리정보원 국토정보플랫폼 이용 조건"
    } else if h.contains("openstreetmap") || h.contains("opentopomap") {
        "© OpenStreetMap 기여자, ODbL"
    } else {
        "제공처 이용 조건"
    }
}

fn online_source(key: &str) -> Option<(&'static str, &'static str)> {
    // Only the host is recorded — API keys live in URL path/query (`SubmitReadme.cpp:54`).
    match key {
        "vworld_satellite" | "vworld_base" => Some(("api.vworld.kr", "wmts")),
        "vworld_cadastral_wms" => Some(("api.vworld.kr", "wms")),
        "ref_daedongyeojido" => Some(("map.ngii.go.kr", "wms")),
        "ref_terrain_map" => Some(("tile.opentopomap.org", "xyz")),
        "ref_history_1919" => Some(("hgis.history.go.kr", "wmts")),
        _ => None,
    }
}

/// Lists visible reference, cadastral, aligned raster, and active basemap layers for
/// `README_submit.txt` (`SubmitReadme.cpp:66-90`).
pub(super) fn submit_reference_lines(app: &StrataAppState) -> Vec<String> {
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

        if let Some((host, provider)) = online_source(&entry.layer_key) {
            // Verbatim from `SubmitReadme.cpp:55-56`.
            lines.push(format!(
                "- 「{}」 · 온라인 지도 {host} ({provider}) · 도면에 그린 날 {today} · {}",
                entry.label_ko,
                terms_for_host(host)
            ));
            continue;
        }

        let picture = app
            .pictures
            .layers
            .iter()
            .find(|layer| layer.key == entry.layer_key);
        if let Some(pic) = picture {
            if pic.align_pending {
                continue;
            }
            let file_name = pic
                .file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| entry.label_ko.clone());
            let date = file_modified_date(&pic.file);
            // Verbatim from `SubmitReadme.cpp:59-60`.
            lines.push(format!(
                "- 「{}」 · 파일 {file_name} · 파일 날짜 {date}",
                entry.label_ko
            ));
            continue;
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
