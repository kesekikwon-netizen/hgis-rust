//! Windows Named Pipe NDJSON transport & protocol commands for `strata-3d`
//! (`target/cpp-ref/src/core/Strata3dLink.cpp:16-158`).
#![forbid(unsafe_code)]

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{BridgeTransport, Outcome, DEFAULT_PIPE_NAME};

const ERROR_PIPE_BUSY: i32 = 231;
const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;

/// Real Windows Named Pipe NDJSON transport (`Strata3dLink.cpp:44-96`).
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsPipeTransport;

impl BridgeTransport for WindowsPipeTransport {
    fn request(&self, pipe: &str, req: &Value, timeout: Duration) -> Result<Value, String> {
        let pipe_path = if pipe.starts_with(r"\\.\pipe\") {
            pipe.to_owned()
        } else {
            format!(r"\\.\pipe\{pipe}")
        };
        let payload = format!("{req}\n");
        let connect_budget = (timeout / 2).max(Duration::from_millis(250)).min(Duration::from_secs(5));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = (|| -> Result<Value, String> {
                let mut stream = connect_pipe_with_retry(connect_budget, Duration::from_millis(40), || {
                    OpenOptions::new().read(true).write(true).open(&pipe_path)
                })?;
                stream
                    .write_all(payload.as_bytes())
                    .and_then(|()| stream.flush())
                    .map_err(|e| format!("strata-3d 요청 전송 실패: {e}"))?;
                let mut reader = BufReader::new(stream).take(MAX_RESPONSE_BYTES);
                let mut line = String::new();
                let n = reader
                    .read_line(&mut line)
                    .map_err(|e| format!("strata-3d 응답을 읽지 못했습니다: {e}"))?;
                if n == 0 {
                    return Err("strata-3d 가 응답 없이 연결을 닫았습니다.".to_owned());
                }
                serde_json::from_str::<Value>(line.trim())
                    .map_err(|e| format!("strata-3d 응답 JSON 오류: {e}"))
            })();
            let _ = tx.send(res);
        });
        rx.recv_timeout(timeout + connect_budget)
            .map_err(|_| "strata-3d 응답 시간이 초과되었습니다.".to_owned())?
    }

    fn launch(&self, exe: &Path, args: &[String]) -> Result<(), String> {
        let mut cmd = Command::new(exe);
        cmd.args(args);
        strata_types::process::no_window(&mut cmd);
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("strata-3d 를 실행하지 못했습니다: {} ({e})", exe.display()))
    }
}

/// Pipe name from `STRATA_3D_PIPE`, falling back to `DEFAULT_PIPE_NAME` (`Strata3dLink.cpp:19-21`).
#[must_use]
pub fn pipe_name() -> String {
    std::env::var("STRATA_3D_PIPE")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_PIPE_NAME.to_owned())
}

/// Locates `strata-3d.exe` via `STRATA_3D_EXE` or sibling directories (`Strata3dLink.cpp:23-42`).
#[must_use]
pub fn find_executable() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("STRATA_3D_EXE") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    for rel in [
        "strata-3d.exe",
        "strata-3d/strata-3d.exe",
        "../strata-3d/strata-3d.exe",
        "../strata-3d/target/release/strata-3d.exe",
    ] {
        let cand = exe_dir.join(rel);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Resolves the survey `.gpkg` path from a project path (`Strata3dLink.cpp:102-119`).
#[must_use]
pub fn survey_gpkg_from_path(path: Option<&Path>) -> Option<PathBuf> {
    let raw = path?.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned = if let Some(rest) = trimmed.strip_prefix("geopackage:") {
        rest.split('?').next().unwrap_or(rest)
    } else {
        trimmed
    };
    let p = PathBuf::from(cleaned);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or_default();
    if ext.eq_ignore_ascii_case("gpkg") {
        return Some(p);
    }
    if ext.eq_ignore_ascii_case("qgz") {
        let sibling = p.with_extension("gpkg");
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    None
}

/// Connects to a Named Pipe retrying on `ERROR_PIPE_BUSY (231)` until `timeout`.
pub fn connect_pipe_with_retry<T>(
    timeout: Duration,
    backoff: Duration,
    mut open_fn: impl FnMut() -> std::io::Result<T>,
) -> Result<T, String> {
    let deadline = Instant::now() + timeout;
    loop {
        match open_fn() {
            Ok(stream) => return Ok(stream),
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                if Instant::now() >= deadline {
                    return Err("strata-3d 에 연결하지 못했습니다 (파이프 사용 중 시간 초과).".to_owned());
                }
                std::thread::sleep(backoff);
            }
            Err(err) => {
                return Err(format!("strata-3d 에 연결하지 못했습니다 ({err})."));
            }
        }
    }
}

fn hello_ok(transport: &dyn BridgeTransport, pipe: &str) -> Result<bool, String> {
    let hello = json!({"cmd": "hello"});
    transport
        .request(pipe, &hello, Duration::from_secs(2))
        .map(|v| v.get("ok").and_then(Value::as_bool).unwrap_or(false))
}

fn ensure_running_with(
    transport: &dyn BridgeTransport,
    pipe: &str,
    exe: Option<&Path>,
) -> Result<(), String> {
    match hello_ok(transport, pipe) {
        Ok(true) => return Ok(()),
        Err(err) if err.contains("사용 중") => return Err(err),
        _ => {}
    }
    let Some(exe_path) = exe else {
        return Err("strata-3d 를 찾지 못했습니다. STRATA_3D_EXE 환경변수를 설정하거나 strata-3d 를 먼저 실행하세요.".to_owned());
    };
    let args = vec![format!("--bridge-pipe={pipe}")];
    transport.launch(exe_path, &args)?;
    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(120));
        if matches!(hello_ok(transport, pipe), Ok(true)) {
            return Ok(());
        }
    }
    Err("strata-3d 를 실행했지만 브리지 파이프 응답이 없습니다.".to_owned())
}

/// Runs `hello` → `openSurvey` → `evaluate` (`Strata3dLink.cpp:121-143`).
pub fn open_and_evaluate_with(
    transport: &dyn BridgeTransport,
    pipe: &str,
    exe: Option<&Path>,
    gpkg: &Path,
) -> Outcome {
    let mut out = Outcome::default();
    if let Err(err) = ensure_running_with(transport, pipe, exe) {
        out.error = err;
        return out;
    }
    let open_req = json!({"cmd": "openSurvey", "path": gpkg.to_string_lossy()});
    let open_resp = match transport.request(pipe, &open_req, Duration::from_secs(20)) {
        Ok(v) => v,
        Err(e) => {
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

    let eval_req = json!({"cmd": "evaluate"});
    let eval_resp = match transport.request(pipe, &eval_req, Duration::from_secs(30)) {
        Ok(v) => v,
        Err(e) => {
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

/// Runs `renderSheet` and verifies PNG output (`Strata3dLink.cpp:145-158`).
pub fn fetch_sheet_with(
    transport: &dyn BridgeTransport,
    pipe: &str,
    png: &Path,
    pdf: Option<&Path>,
) -> Outcome {
    let mut out = Outcome::default();
    let pdf_str = pdf.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let req = json!({
        "cmd": "renderSheet",
        "png": png.to_string_lossy(),
        "pdf": pdf_str,
    });
    let resp = match transport.request(pipe, &req, Duration::from_secs(45)) {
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
