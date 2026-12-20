//! CSV/TXT, DXF, and Excel `.xlsx` preview/reader for the survey-contour dialog.
//!
//! The sentence is `target/cpp-ref/src/app/KaSurveyContourDialog.cpp:211-232`.
//! CSV/TXT go through `survey_contour_parse`, DXF points through `strata_engine::read_dxf_survey_points`,
//! and `.xlsx` first worksheet through `survey_contour_xlsx`. Legacy binary `.xls` is refused with
//! guidance to re-save as `.xlsx` or `.csv`.

use std::path::Path;

#[path = "survey_contour_preview_job.rs"]
mod job;
#[path = "survey_contour_parse.rs"]
mod parse;
#[path = "survey_contour_xlsx.rs"]
mod xlsx;

use parse::{read_table, Elev};

/// `SurveyPointReader.cpp:114`.
const OPEN_FAIL: &str = "파일을 열지 못했습니다. 다른 프로그램이 파일을 열고 있는지 확인하세요.";
/// Legacy binary `.xls` cannot be read without a BIFF parser; guide the user clearly.
const LEGACY_XLS: &str = "구형 엑셀(.xls) 파일은 직접 읽지 못합니다. 엑셀에서 .xlsx 또는 .csv로 다시 저장해 불러오세요.";

#[derive(Debug, Clone)]
struct Sheet {
    fatal: Option<String>,
    points: Vec<Elev>,
}

/// Point count and elevation range for `path`, or a fatal line from the C++ reader.
///
/// This reads the file on the calling thread. The dialog uses [`job::poll`], which
/// does the read on a worker so a frame does not wait on disk (`AGENTS.md`).
#[cfg(test)]
pub(crate) fn contour_preview(path: &str, interval_m: f64, exclude_suspicious: bool) -> String {
    preview_of(&read_sheet(Path::new(path)), interval_m, exclude_suspicious)
}

fn preview_of(sheet: &Sheet, interval_m: f64, exclude_suspicious: bool) -> String {
    let Some(fatal) = sheet.fatal.clone() else {
        return format_points(&sheet.points, interval_m, exclude_suspicious);
    };
    fatal
}

fn format_points(points: &[Elev], interval_m: f64, exclude_suspicious: bool) -> String {
    let mut count = 0usize;
    let mut min_cm = 0i32;
    let mut max_cm = 0i32;
    for point in points {
        if exclude_suspicious && point.suspicious {
            continue;
        }
        let cm = meters_to_cm(point.z);
        if count == 0 {
            min_cm = cm;
            max_cm = cm;
        } else {
            min_cm = min_cm.min(cm);
            max_cm = max_cm.max(cm);
        }
        count += 1;
    }
    // `SurveyContourMath.h:9-10` and `KaSurveyContourDialog.cpp:224-232`.
    let interval_cm = meters_to_cm(interval_m);
    let lines = if interval_cm > 0 {
        (max_cm - min_cm) / interval_cm
    } else {
        0
    };
    let mut text = format!(
        "점 {count}개, 표고 {}\u{2013}{} m. 등고선 약 {lines}줄.",
        format_cm(min_cm),
        format_cm(max_cm)
    );
    if lines > 500 {
        text.push('\n');
        text.push_str("줄이 많습니다. 간격을 넓히세요.");
    }
    text
}

fn read_sheet(path: &Path) -> Sheet {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => {
            return Sheet {
                fatal: Some(OPEN_FAIL.to_owned()),
                points: Vec::new(),
            }
        }
    };
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("dxf") {
        return dxf_sheet(path);
    }
    if ext.eq_ignore_ascii_case("xls") {
        return Sheet {
            fatal: Some(LEGACY_XLS.to_owned()),
            points: Vec::new(),
        };
    }
    if ext.eq_ignore_ascii_case("xlsx") {
        return xlsx::read_xlsx_sheet(&bytes);
    }
    match read_table(&bytes) {
        Ok(points) => Sheet {
            fatal: None,
            points,
        },
        Err(text) => Sheet {
            fatal: Some(text.to_owned()),
            points: Vec::new(),
        },
    }
}

fn dxf_sheet(path: &Path) -> Sheet {
    match strata_engine::read_dxf_survey_points(path) {
        Ok(points) => Sheet {
            fatal: None,
            points: points
                .into_iter()
                .map(|p| Elev {
                    x: p[0],
                    y: p[1],
                    z: p[2],
                    suspicious: p[2] == 0.0 || p[2].abs() >= 999.0,
                })
                .collect(),
        },
        Err(_) => Sheet {
            fatal: Some(OPEN_FAIL.to_owned()),
            points: Vec::new(),
        },
    }
}

/// Points the preview counted, for the package writer. `Err` is the preview's fatal line.
pub(crate) fn contour_xyz(path: &str, exclude_suspicious: bool) -> Result<Vec<[f64; 3]>, String> {
    let sheet = read_sheet(Path::new(path));
    if let Some(fatal) = sheet.fatal {
        return Err(fatal);
    }
    Ok(sheet
        .points
        .into_iter()
        .filter(|point| !(exclude_suspicious && point.suspicious))
        .map(|point| [point.x, point.y, point.z])
        .collect())
}

/// `qRound(meters * 100)` (`SurveyContourMath.h:10`).
fn meters_to_cm(meters: f64) -> i32 {
    let rounded = (meters * 100.0).round();
    if rounded >= f64::from(i32::MAX) {
        i32::MAX
    } else if rounded <= f64::from(i32::MIN) {
        i32::MIN
    } else {
        rounded as i32
    }
}

/// One decimal, half away from zero, the same direction as `qRound`.
/// Rust's default format prints 15.25 as 15.2.
pub(super) fn format_cm(cm: i32) -> String {
    let sign = if cm < 0 { "-" } else { "" };
    let abs = cm.unsigned_abs();
    let tenths = (abs + 5) / 10;
    let whole = tenths / 10;
    let frac = tenths % 10;
    format!("{sign}{whole}.{frac}")
}

pub(crate) use job::{invalidate as invalidate_contour_preview, poll as poll_contour_preview, PreviewPoll, READING};

#[cfg(test)]
#[path = "survey_contour_sheet_tests.rs"]
mod tests;
