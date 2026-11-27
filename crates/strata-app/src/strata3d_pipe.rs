//! Windows Named Pipe NDJSON protocol commands for `strata-3d`
//! (`target/cpp-ref/src/core/Strata3dLink.cpp:16-158`).
#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

#[path = "strata3d_proc.rs"]
pub(super) mod proc_io;

#[cfg(test)]
pub use proc_io::{build_launch_command, connect_pipe_with_retry};
pub use proc_io::{
    find_executable, pipe_name, survey_gpkg_from_path, LaunchedProcess, TransportError,
    WindowsPipeTransport,
};

use super::{BridgeTransport, Outcome};

/// Stage timeouts matching `target/cpp-ref/src/core/Strata3dLink.cpp:87,114,130,134,148`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BridgeTimeouts {
    pub startup: Duration,
    pub startup_poll: Duration,
    pub hello: Duration,
    pub open_survey: Duration,
    pub evaluate: Duration,
    pub render_sheet: Duration,
}

impl Default for BridgeTimeouts {
    fn default() -> Self {
        Self {
            startup: Duration::from_secs(30),
            startup_poll: Duration::from_millis(200),
            hello: Duration::from_millis(1500),
            open_survey: Duration::from_secs(300),
            evaluate: Duration::from_secs(120),
            render_sheet: Duration::from_secs(180),
        }
    }
}

fn hello_ok(
    transport: &dyn BridgeTransport,
    pipe: &str,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<bool, TransportError> {
    let hello = json!({"cmd": "hello"});
    transport
        .request_with_cancel(pipe, &hello, timeout, cancel)
        .map(|v| v.get("ok").and_then(Value::as_bool).unwrap_or(false))
}

fn ensure_running_with(
    transport: &dyn BridgeTransport,
    pipe: &str,
    exe: Option<&Path>,
    timeouts: BridgeTimeouts,
    cancel: &AtomicBool,
) -> Result<Option<Box<dyn LaunchedProcess>>, TransportError> {
    match hello_ok(transport, pipe, timeouts.hello, cancel) {
        Ok(true) => return Ok(None),
        Err(err @ TransportError::PipeBusy(_)) => return Err(err),
        Err(err) if cancel.load(Ordering::Acquire) => return Err(err),
        _ => {}
    }
    let Some(exe_path) = exe else {
        return Err(TransportError::LaunchFailed(
            "strata-3d 를 찾지 못했습니다. STRATA_3D_EXE 환경변수를 설정하거나 strata-3d 를 먼저 실행하세요.".to_owned(),
        ));
    };
    // Strata3dLink.cpp:106-108 — pass --no-initial-scene and separate --bridge-pipe <pipe>.
    let args = vec![
        "--no-initial-scene".to_owned(),
        "--bridge-pipe".to_owned(),
        pipe.to_owned(),
    ];
    let mut child = transport.launch(exe_path, &args)?;
    let deadline = Instant::now() + timeouts.startup;
    loop {
        if cancel.load(Ordering::Acquire) {
            child.kill_and_wait();
            return Err(TransportError::Disconnected("strata-3d 연동을 취소했습니다.".to_owned()));
        }
        if let Ok(Some(code)) = child.try_wait_exited() {
            return Err(TransportError::ProcessExited(format!(
                "strata-3d 가 기동 직후 종료되었습니다 (종료 코드 {code})."
            )));
        }
        if matches!(hello_ok(transport, pipe, timeouts.hello, cancel), Ok(true)) {
            return Ok(Some(child));
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        std::thread::sleep((deadline - now).min(timeouts.startup_poll));
    }
    child.kill_and_wait();
    Err(TransportError::Timeout(
        "strata-3d 를 실행했지만 30초 안에 연결되지 않았습니다.".to_owned(),
    ))
}

fn cleanup_child_if_stalled(
    child: &mut Option<Box<dyn LaunchedProcess>>,
    err: &TransportError,
    cancel: &AtomicBool,
) {
    if matches!(err, TransportError::Timeout(_)) || cancel.load(Ordering::Acquire) {
        if let Some(proc_handle) = child.as_mut() {
            proc_handle.kill_and_wait();
        }
    }
}

/// Runs `hello` → `openSurvey` → `evaluate` with C++ default timeouts (`Strata3dLink.cpp:122-142`).
#[cfg(test)]
pub fn open_and_evaluate_with(
    transport: &dyn BridgeTransport,
    pipe: &str,
    exe: Option<&Path>,
    gpkg: &Path,
) -> Outcome {
    open_and_evaluate_with_timeouts(
        transport,
        pipe,
        exe,
        gpkg,
        BridgeTimeouts::default(),
        &AtomicBool::new(false),
    )
}

/// Runs `hello` → `openSurvey` → `evaluate` with explicit timeouts and cancellation support.
pub fn open_and_evaluate_with_timeouts(
    transport: &dyn BridgeTransport,
    pipe: &str,
    exe: Option<&Path>,
    gpkg: &Path,
    timeouts: BridgeTimeouts,
    cancel: &AtomicBool,
) -> Outcome {
    let mut out = Outcome::default();
    if gpkg.as_os_str().is_empty() || !gpkg.is_file() {
        out.error = "열려 있는 조사 파일(.gpkg)을 찾지 못했습니다. 조사를 저장하거나 연 뒤에 눌러 주세요.".to_owned();
        return out;
    }
    let mut launched = match ensure_running_with(transport, pipe, exe, timeouts, cancel) {
        Ok(c) => c,
        Err(err) => {
            out.error = err.to_string();
            return out;
        }
    };
    let open_req = json!({"cmd": "openSurvey", "gpkg": gpkg.to_string_lossy()});
    let open_resp = match transport.request_with_cancel(pipe, &open_req, timeouts.open_survey, cancel) {
        Ok(v) => v,
        Err(e) => {
            cleanup_child_if_stalled(&mut launched, &e, cancel);
            out.error = format!("조사 열기 실패: {e}");
            return out;
        }
    };
    if !open_resp.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let msg = open_resp.get("error").and_then(Value::as_str).unwrap_or("알 수 없는 오류");
        out.error = format!("조사 열기 실패: {msg}");
        return out;
    }
    let layer_count = open_resp
        .pointer("/survey/layers")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    out.survey_message = format!("조사 열기 완료 (레이어 {layer_count}개)");

    let eval_req = json!({"cmd": "evaluate", "target": "survey"});
    let eval_resp = match transport.request_with_cancel(pipe, &eval_req, timeouts.evaluate, cancel) {
        Ok(v) => v,
        Err(e) => {
            cleanup_child_if_stalled(&mut launched, &e, cancel);
            out.error = format!("평가 실패: {e}");
            return out;
        }
    };
    if !eval_resp.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let msg = eval_resp.get("error").and_then(Value::as_str).unwrap_or("알 수 없는 오류");
        out.error = format!("평가 실패: {msg}");
        return out;
    }
    out.evaluation_summary = eval_resp
        .pointer("/evaluation/summary")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    out.crs = eval_resp
        .pointer("/evaluation/crs")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    out.ok = true;
    out
}

/// Runs `renderSheet` and verifies PNG output (`Strata3dLink.cpp:144-156`).
#[cfg(test)]
pub fn fetch_sheet_with(
    transport: &dyn BridgeTransport,
    pipe: &str,
    png: &Path,
    pdf: Option<&Path>,
) -> Outcome {
    fetch_sheet_with_timeouts(
        transport,
        pipe,
        png,
        pdf,
        BridgeTimeouts::default(),
        &AtomicBool::new(false),
    )
}

/// Runs `renderSheet` with explicit timeout and cancellation flag.
pub fn fetch_sheet_with_timeouts(
    transport: &dyn BridgeTransport,
    pipe: &str,
    png: &Path,
    pdf: Option<&Path>,
    timeouts: BridgeTimeouts,
    cancel: &AtomicBool,
) -> Outcome {
    let mut out = Outcome::default();
    let pdf_str = pdf.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let req = json!({
        "cmd": "renderSheet",
        "png": png.to_string_lossy(),
        "pdf": pdf_str,
    });
    let resp = match transport.request_with_cancel(pipe, &req, timeouts.render_sheet, cancel) {
        Ok(v) => v,
        Err(e) => {
            out.error = format!("도면 받기 실패: {e}");
            return out;
        }
    };
    if !resp.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let msg = resp.get("error").and_then(Value::as_str).unwrap_or("알 수 없는 오류");
        out.error = format!("도면 받기 실패: {msg}");
        return out;
    }
    if !png.is_file() || std::fs::metadata(png).map_or(true, |m| m.len() == 0) {
        out.error = "strata-3d 가 도면 이미지(PNG)를 만들지 못했습니다.".to_owned();
        return out;
    }
    out.png = png.to_string_lossy().into_owned();
    out.pdf = pdf_str;
    out.ok = true;
    out
}
