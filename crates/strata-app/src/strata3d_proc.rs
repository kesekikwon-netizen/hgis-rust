//! Process lifecycle, structured transport errors, and Windows Named Pipe I/O for `strata-3d`
//! (`target/cpp-ref/src/core/Strata3dLink.cpp:44-120`).
#![forbid(unsafe_code)]

use std::fmt;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::super::{BridgeTransport, DEFAULT_PIPE_NAME};

const ERROR_PIPE_BUSY: i32 = 231;
const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;
const CANCEL_POLL_STEP: Duration = Duration::from_millis(50);

/// Structured transport failure category (avoids brittle Korean substring matching).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    PipeBusy(String),
    Timeout(String),
    Disconnected(String),
    LaunchFailed(String),
    ProcessExited(String),
    Protocol(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PipeBusy(m)
            | Self::Timeout(m)
            | Self::Disconnected(m)
            | Self::LaunchFailed(m)
            | Self::ProcessExited(m)
            | Self::Protocol(m) => f.write_str(m),
        }
    }
}

/// Handle to a launched `strata-3d` child process so crashes are detected early and hangs are reaped.
pub trait LaunchedProcess: Send {
    fn try_wait_exited(&mut self) -> Result<Option<i32>, String>;
    fn kill_and_wait(&mut self);
}

/// Real OS child process handle (`Child::try_wait`, `Child::kill` + `Child::wait`).
pub struct ChildProcess(Child);

impl LaunchedProcess for ChildProcess {
    fn try_wait_exited(&mut self) -> Result<Option<i32>, String> {
        self.0
            .try_wait()
            .map(|opt| opt.map(|st| st.code().unwrap_or(-1)))
            .map_err(|e| e.to_string())
    }

    fn kill_and_wait(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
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

/// Locates `strata-3d.exe` via `STRATA_3D_EXE` or sibling directories (`Strata3dLink.cpp:33-42`).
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

/// Resolves the survey `.gpkg` path from a project path (`Strata3dLink.cpp:23-31`).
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

/// Builds the `strata-3d` spawn command with `current_dir(exe_dir)` and `CREATE_NO_WINDOW`
/// (`Strata3dLink.cpp:106-108`).
#[must_use]
pub fn build_launch_command(exe: &Path, args: &[String]) -> Command {
    let mut cmd = Command::new(exe);
    cmd.args(args);
    if let Some(dir) = exe.parent().filter(|p| !p.as_os_str().is_empty()) {
        cmd.current_dir(dir);
    }
    strata_types::process::no_window(&mut cmd);
    cmd
}

/// Connects to a Named Pipe retrying on `ERROR_PIPE_BUSY (231)` until `timeout`.
pub fn connect_pipe_with_retry<T>(
    timeout: Duration,
    backoff: Duration,
    mut open_fn: impl FnMut() -> std::io::Result<T>,
) -> Result<T, TransportError> {
    let deadline = Instant::now() + timeout;
    loop {
        match open_fn() {
            Ok(stream) => return Ok(stream),
            Err(err) if err.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                if Instant::now() >= deadline {
                    return Err(TransportError::PipeBusy(
                        "strata-3d 에 연결하지 못했습니다 (파이프 사용 중 시간 초과).".to_owned(),
                    ));
                }
                std::thread::sleep(backoff);
            }
            Err(err) => {
                return Err(TransportError::Disconnected(format!(
                    "strata-3d 에 연결하지 못했습니다 ({err})."
                )));
            }
        }
    }
}

/// Real Windows Named Pipe NDJSON transport (`Strata3dLink.cpp:44-96`).
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsPipeTransport;

impl BridgeTransport for WindowsPipeTransport {
    fn request(&self, pipe: &str, req: &Value, timeout: Duration) -> Result<Value, TransportError> {
        self.request_with_cancel(pipe, req, timeout, &AtomicBool::new(false))
    }

    fn request_with_cancel(
        &self,
        pipe: &str,
        req: &Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, TransportError> {
        let pipe_path = if pipe.starts_with(r"\\.\pipe\") {
            pipe.to_owned()
        } else {
            format!(r"\\.\pipe\{pipe}")
        };
        let payload = format!("{req}\n");
        let connect_budget = (timeout / 2)
            .max(Duration::from_millis(250))
            .min(Duration::from_secs(30));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = (|| -> Result<Value, TransportError> {
                let mut stream =
                    connect_pipe_with_retry(connect_budget, Duration::from_millis(40), || {
                        OpenOptions::new().read(true).write(true).open(&pipe_path)
                    })?;
                stream
                    .write_all(payload.as_bytes())
                    .and_then(|()| stream.flush())
                    .map_err(|e| {
                        TransportError::Disconnected(format!("strata-3d 요청 전송 실패: {e}"))
                    })?;
                let mut reader = BufReader::new(stream).take(MAX_RESPONSE_BYTES);
                let mut line = String::new();
                let n = reader.read_line(&mut line).map_err(|e| {
                    TransportError::Disconnected(format!("strata-3d 응답을 읽지 못했습니다: {e}"))
                })?;
                if n == 0 {
                    return Err(TransportError::Disconnected(
                        "strata-3d 가 응답 없이 연결을 닫았습니다.".to_owned(),
                    ));
                }
                serde_json::from_str::<Value>(line.trim())
                    .map_err(|e| TransportError::Protocol(format!("strata-3d 응답 JSON 오류: {e}")))
            })();
            let _ = tx.send(res);
        });
        let deadline = Instant::now() + timeout + connect_budget;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(TransportError::Disconnected(
                    "strata-3d 연동을 취소했습니다.".to_owned(),
                ));
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(TransportError::Timeout(
                    "strata-3d 응답 시간이 초과되었습니다.".to_owned(),
                ));
            }
            let step = (deadline - now).min(CANCEL_POLL_STEP);
            match rx.recv_timeout(step) {
                Ok(res) => return res,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(TransportError::Disconnected(
                        "strata-3d 응답 수신 스레드가 종료되었습니다.".to_owned(),
                    ));
                }
            }
        }
    }

    fn launch(
        &self,
        exe: &Path,
        args: &[String],
    ) -> Result<Box<dyn LaunchedProcess>, TransportError> {
        let mut cmd = build_launch_command(exe, args);
        cmd.spawn()
            .map(|child| Box::new(ChildProcess(child)) as Box<dyn LaunchedProcess>)
            .map_err(|e| {
                TransportError::LaunchFailed(format!(
                    "strata-3d 를 실행하지 못했습니다: {} ({e})",
                    exe.display()
                ))
            })
    }
}
