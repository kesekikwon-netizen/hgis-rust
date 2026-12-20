//! Write the contour package and put the reference rows on the map.
//!
//! Folder `<survey>/측량등고선/<stem>/` and the done line are
//! `MainWindowSurveyContour.cpp:122-128` and `:187`. Lines are clipped against in-memory
//! `survey_area` rings reprojected into the work CRS via PROJ (`SurveyContourClip.cpp`).
//! Points and the raster are not clipped; `측량점` is registered as a real reference point layer
//! (unchecked by default, `SurveyContourStyle.cpp:153-163`) only when points exist.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use strata_engine::{write_contour_package, Transformer};

use super::survey_contour_sheet::contour_xyz;
use crate::app_state::StrataAppState;
use crate::ref_vector::data::{LoadSpec, Look};
use crate::survey_folder::survey_folder;

const NO_SURVEY: &str = "조사를 연 뒤에 등고선을 만들 수 있습니다.";
const CANCELLED_KO: &str = "등고선 만들기를 취소했습니다.";
const INSTALL_FAIL_KO: &str = "결과 파일을 조사 폴더에 두지 못했습니다. 이전 결과는 그대로 두었습니다.";

/// Inputs copied onto the worker. The UI thread does not build the surface.
#[derive(Clone)]
pub(crate) struct ContourRequest {
    pub path: String,
    pub exclude: bool,
    pub swap_axes: bool,
    pub file_crs: usize,
    pub work: u32,
    pub interval_m: f64,
    pub cell_m: f64,
    pub max_edge_m: f64,
    pub survey: Option<PathBuf>,
    pub clip_rings: Vec<Vec<[f64; 2]>>,
}

/// What the worker wrote.
pub(crate) struct ContourMade {
    pub stem: String,
    pub points: usize,
    pub lines: usize,
    pub gpkg: PathBuf,
}

/// File-CRS choices for the contour dialog (`KaSurveyContourDialog.cpp:64-73`), omitting duplicates
/// of `work` so index 0 always reflects the active work CRS (`EPSG:5186` or `EPSG:5187`).
pub(super) fn file_crs_choices(work: u32) -> [(String, u32); 5] {
    const ALL: [(u32, &str); 5] = [
        (5185, "EPSG:5185 서부원점"),
        (5186, "EPSG:5186 중부원점"),
        (5187, "EPSG:5187 동부원점"),
        (5179, "EPSG:5179 UTM-K"),
        (4326, "EPSG:4326 경위도 WGS84"),
    ];
    let mut others = ALL.iter().filter(|&&(epsg, _)| epsg != work).map(|&(epsg, lbl)| (lbl.to_owned(), epsg));
    let mut next = || others.next().unwrap_or_else(|| (format!("EPSG:{work}"), work));
    [(format!("작업 좌표계와 같음 (EPSG:{work})"), work), next(), next(), next(), next()]
}

pub(crate) fn request_from(app: &StrataAppState) -> Result<ContourRequest, String> {
    if survey_folder(app.survey_path.as_deref()).is_none() {
        return Err(NO_SURVEY.to_owned());
    }
    // In-memory `survey_area` rings projected to `app.work_crs` via PROJ (`MainWindowSurveyContour.cpp:35-56`).
    let clip_rings = crate::ref_vector::map::survey_area_rings(app)?
        .into_iter()
        .filter_map(|poly| poly.into_iter().next())
        .collect();
    Ok(ContourRequest {
        path: app.modals.contour_file_path.trim().to_owned(),
        exclude: app.modals.contour_exclude_suspicious,
        swap_axes: app.modals.contour_swap_axes,
        file_crs: app.modals.contour_file_crs_idx,
        work: app.work_crs.epsg_code(),
        interval_m: app.modals.contour_interval_m,
        cell_m: app.modals.contour_cell_size_m,
        max_edge_m: app.modals.contour_max_edge_m,
        survey: app.survey_path.clone(),
        clip_rings,
    })
}

fn is_cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Acquire) || crate::shutdown_hub::ShutdownHub::global().is_cancelled()
}

pub(crate) fn build_contour(req: ContourRequest, req_id: u64, cancel: &AtomicBool) -> Result<ContourMade, String> {
    let Some(root) = survey_folder(req.survey.as_deref()) else {
        return Err(NO_SURVEY.to_owned());
    };
    if is_cancelled(cancel) {
        return Err(CANCELLED_KO.to_owned());
    }
    let mut points = contour_xyz(&req.path, req.exclude)?;
    if req.swap_axes {
        for point in &mut points {
            point.swap(0, 1);
        }
    }
    let file_epsg = file_crs_choices(req.work).get(req.file_crs).map_or(req.work, |(_, epsg)| *epsg);
    if file_epsg != req.work {
        let transformer = Transformer::new(file_epsg, req.work)
            .map_err(|_| format!("좌표계 EPSG:{file_epsg} 을 읽지 못했습니다."))?;
        let mut kept = Vec::new();
        let mut dropped = 0usize;
        for point in &points {
            match transformer.transform([point[0], point[1]]) {
                Ok(xy) => kept.push([xy[0], xy[1], point[2]]),
                Err(_) => dropped += 1,
            }
        }
        if kept.is_empty() && dropped > 0 {
            return Err("좌표계를 바꾸지 못한 점만 남았습니다.".to_owned());
        }
        points = kept;
    }
    if is_cancelled(cancel) {
        return Err(CANCELLED_KO.to_owned());
    }
    let cell = if req.cell_m > 0.0 { req.cell_m } else { 0.5 };
    let stem = safe_stem(&req.path);
    let parent = root.join("측량등고선");
    let dest = parent.join(&stem);
    let staging = unique_sibling(&parent, &stem, req_id, "part");
    std::fs::create_dir_all(&staging).map_err(|_| "결과 폴더를 만들지 못했습니다.".to_owned())?;
    let output = match write_contour_package(&staging, req.work, &points, req.interval_m, cell, req.max_edge_m, &req.clip_rings) {
        Ok(output) => output,
        Err(error) => {
            discard(&staging);
            return Err(error.0);
        }
    };
    if is_cancelled(cancel) {
        discard(&staging);
        return Err(CANCELLED_KO.to_owned());
    }
    if install(&staging, &dest, &stem, req_id, cancel).is_err() {
        discard(&staging);
        return Err(INSTALL_FAIL_KO.to_owned());
    }
    Ok(ContourMade { stem, points: output.points, lines: output.lines, gpkg: dest.join("contours.gpkg") })
}

pub(crate) fn apply_contour(app: &mut StrataAppState, made: &ContourMade) {
    let work_epsg = app.work_crs.epsg_code();
    let line_key = format!("contour:{}:lines", made.stem);
    let line_spec = LoadSpec {
        file: made.gpkg.clone(),
        table: "contour_lines".to_owned(),
        work_epsg,
        look: Look::Lines { stroke: [0x8a, 0x7a, 0x66, 255], width_mm: 0.35 },
        label: None,
    };
    app.show_reference_vector_layer(&line_key, "등고선", line_spec);
    if let Some(row) = app.left_layers.entries.iter_mut().find(|e| e.layer_key == line_key) {
        row.feature_count = made.lines;
    }
    let point_key = format!("contour:{}:points", made.stem);
    if made.points > 0 {
        let point_spec = LoadSpec {
            file: made.gpkg.clone(),
            table: "survey_points".to_owned(),
            work_epsg,
            look: Look::Points { fill: [0x5c, 0x6b, 0x73, 255], stroke: [0x5c, 0x6b, 0x73, 255], size_mm: 1.6 },
            label: None,
        };
        app.show_reference_vector_layer(&point_key, "측량점", point_spec);
        // C++ `SurveyContourStyle.cpp:163`: survey_points starts unchecked.
        if let Some(row) = app.left_layers.entries.iter_mut().find(|e| e.layer_key == point_key) {
            row.feature_count = made.points;
            row.visible = false;
            let title = row.label_ko.clone();
            app.home_map.real_survey.layer_visible.insert(title, false);
        }
    } else {
        app.remove_reference_vector_row(&point_key);
    }
    app.status_bar_hint = format!("등고선 {}줄, 색 구간 0개를 올렸습니다.", made.lines);
    app.is_dirty = true;
}

fn safe_stem(path: &str) -> String {
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let name = Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    let trimmed = cleaned.trim_end_matches([' ', '.']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return "측량".to_owned();
    }
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(trimmed)) {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

fn unique_sibling(parent: &Path, stem: &str, req_id: u64, ext: &str) -> PathBuf {
    parent.join(format!(".{stem}.{}.{req_id}.{ext}", std::process::id()))
}

fn discard(staging: &Path) {
    let _ = std::fs::remove_dir_all(staging);
    if let Some(parent) = staging.parent() {
        if parent.read_dir().ok().is_some_and(|mut entries| entries.next().is_none()) {
            let _ = std::fs::remove_dir(parent);
        }
    }
}

fn is_transient_lock(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

fn rename_with_retry(src: &Path, dst: &Path, cancel: &AtomicBool) -> std::io::Result<()> {
    for attempt in 0..7_u64 {
        if attempt > 0 {
            if is_cancelled(cancel) {
                return Err(std::io::Error::new(ErrorKind::Interrupted, "cancelled"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        match std::fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(e) if is_transient_lock(&e) => continue,
            Err(e) => return Err(e),
        }
    }
    if is_cancelled(cancel) {
        return Err(std::io::Error::new(ErrorKind::Interrupted, "cancelled"));
    }
    std::thread::sleep(Duration::from_millis(50));
    std::fs::rename(src, dst)
}

/// Atomic directory install with backup-and-rollback (`SurveyContourBuilder.cpp:118-163`).
fn install(staging: &Path, dest: &Path, stem: &str, req_id: u64, cancel: &AtomicBool) -> std::io::Result<()> {
    for name in ["contours.gpkg", "surface.tif"] {
        let _ = std::fs::OpenOptions::new().write(true).open(staging.join(name)).and_then(|f| f.sync_all());
    }
    let parent = dest.parent().ok_or_else(|| std::io::Error::new(ErrorKind::InvalidInput, "no dest parent"))?;
    std::fs::create_dir_all(parent)?;
    let backup = unique_sibling(parent, stem, req_id, "bak");
    let had_backup = match rename_with_retry(dest, &backup, cancel) {
        Ok(()) => true,
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    if let Err(err) = rename_with_retry(staging, dest, cancel) {
        if had_backup {
            let no_cancel = AtomicBool::new(false);
            let _ = rename_with_retry(&backup, dest, &no_cancel);
        }
        return Err(err);
    }
    if had_backup {
        let _ = std::fs::remove_dir_all(&backup);
    }
    Ok(())
}
