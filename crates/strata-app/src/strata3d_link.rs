//! External `strata-3d` UI bridge state and public entry points
//! (`target/cpp-ref/src/app/KaStrata3dLink.cpp:15-82`, `src/core/Strata3dLink.cpp:16-158`).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

#[path = "strata3d_pipe.rs"]
mod pipe;

#[cfg(test)]
pub use pipe::{
    build_launch_command, connect_pipe_with_retry, fetch_sheet_with, open_and_evaluate_with,
};
pub use pipe::{
    fetch_sheet_with_timeouts, find_executable, open_and_evaluate_with_timeouts, pipe_name,
    survey_gpkg_from_path, BridgeTimeouts, LaunchedProcess, TransportError, WindowsPipeTransport,
};

/// Default Windows Named Pipe name (`Strata3dLink.cpp:20`).
pub const DEFAULT_PIPE_NAME: &str = "strata-3d-bridge-v1";
/// Message when no open survey `.gpkg` exists (`KaStrata3dLink.cpp:50`).
pub const NO_SURVEY_MSG: &str =
    "열려 있는 조사 파일(.gpkg)이 없습니다. 조사를 저장하거나 연 뒤에 눌러 주세요.";
/// Button labels & tooltips (`KaStrata3dLink.cpp:17-22`).
pub const OPEN_BTN_LABEL: &str = "strata-3d로 열기";
pub const OPEN_BTN_TIP: &str = "열려 있는 조사를 정밀 3D 앱(strata-3d)으로 넘겨 실측 지형·건물·유적 위에서 500 m·1000 m 평가를 받습니다.";
pub const SHEET_BTN_LABEL: &str = "strata-3d 도면 받기";
pub const SHEET_BTN_TIP: &str = "strata-3d 에 떠 있는 장면의 입체지형 도면(PNG·PDF)을 받아 저장합니다.";

/// Result of a `strata-3d` bridge operation (`Strata3dLink.h`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    pub error: String,
    pub survey_message: String,
    pub evaluation_summary: String,
    pub crs: String,
    pub png: String,
    pub pdf: String,
}

/// Which async action is currently running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAction {
    Open,
    Sheet,
}

/// Injectable transport for deterministic unit tests without spawning external processes.
pub trait BridgeTransport: Send + Sync {
    fn request(&self, pipe: &str, req: &Value, timeout: Duration) -> Result<Value, TransportError>;
    fn request_with_cancel(
        &self,
        pipe: &str,
        req: &Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, TransportError> {
        if cancel.load(Ordering::Acquire) {
            return Err(TransportError::Disconnected("strata-3d 연동을 취소했습니다.".to_owned()));
        }
        self.request(pipe, req, timeout)
    }
    fn launch(&self, exe: &Path, args: &[String]) -> Result<Box<dyn LaunchedProcess>, TransportError>;
}

/// UI bridge state stored in `ModalDialogController` (avoids editing `app_state.rs`).
pub struct Strata3dUiState {
    pub busy: bool,
    pub status: String,
    cancel: Arc<AtomicBool>,
    started_survey: Option<PathBuf>,
    rx: Option<(BridgeAction, Receiver<Outcome>)>,
}

impl Default for Strata3dUiState {
    fn default() -> Self {
        Self {
            busy: false,
            status: String::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            started_survey: None,
            rx: None,
        }
    }
}

impl std::fmt::Debug for Strata3dUiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Strata3dUiState")
            .field("busy", &self.busy)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl Clone for Strata3dUiState {
    fn clone(&self) -> Self {
        Self {
            busy: false,
            status: self.status.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            started_survey: None,
            rx: None,
        }
    }
}

impl Strata3dUiState {
    /// Polls without survey-change isolation (kept for standalone unit tests).
    pub fn poll(&mut self) -> bool {
        let Some((action, rx)) = self.rx.as_ref() else {
            return false;
        };
        let action = *action;
        match rx.try_recv() {
            Ok(outcome) => {
                self.rx = None;
                self.busy = false;
                self.started_survey = None;
                self.status = format_outcome(action, &outcome);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.busy = false;
                self.started_survey = None;
                self.status = "strata-3d 연동 실패: 작업 스레드가 종료되었습니다.".to_owned();
                false
            }
        }
    }

    /// Polls with survey-change isolation: discards stale results and clears status if `current_survey` changed.
    pub fn poll_for_survey(&mut self, current_survey: Option<&Path>) -> bool {
        if self.busy && self.started_survey.as_deref() != current_survey {
            self.reset();
            return false;
        }
        self.poll()
    }

    /// Cancels any active bridge job and clears status on survey workspace reset.
    pub fn reset(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.rx = None;
        self.busy = false;
        self.started_survey = None;
        self.status.clear();
    }

    /// Starts `openAndEvaluate` off the UI thread (`KaStrata3dLink.cpp:45-64`).
    pub fn start_open_with(
        &mut self,
        survey_path: Option<&Path>,
        pipe: String,
        exe: Option<PathBuf>,
        transport: Arc<dyn BridgeTransport>,
    ) -> bool {
        if self.busy {
            return false;
        }
        let Some(gpkg) = survey_gpkg_from_path(survey_path) else {
            self.status = NO_SURVEY_MSG.to_owned();
            return false;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        self.busy = true;
        self.cancel = cancel;
        self.started_survey = survey_path.map(Path::to_path_buf);
        self.status = "strata-3d 연결 중…".to_owned();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let outcome = open_and_evaluate_with_timeouts(
                transport.as_ref(),
                &pipe,
                exe.as_deref(),
                &gpkg,
                BridgeTimeouts::default(),
                &cancel_bg,
            );
            let _ = tx.send(outcome);
        });
        self.rx = Some((BridgeAction::Open, rx));
        true
    }

    /// Starts `fetchSheet` off the UI thread (`KaStrata3dLink.cpp:66-82`).
    #[cfg(test)]
    pub fn start_sheet_with(
        &mut self,
        pipe: String,
        png: PathBuf,
        pdf: PathBuf,
        transport: Arc<dyn BridgeTransport>,
    ) -> bool {
        self.start_sheet_for_survey(None, pipe, png, pdf, transport)
    }

    /// Starts `fetchSheet` off the UI thread tagged with the current `survey_path`.
    pub fn start_sheet_for_survey(
        &mut self,
        survey_path: Option<&Path>,
        pipe: String,
        png: PathBuf,
        pdf: PathBuf,
        transport: Arc<dyn BridgeTransport>,
    ) -> bool {
        if self.busy {
            return false;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        self.busy = true;
        self.cancel = cancel;
        self.started_survey = survey_path.map(Path::to_path_buf);
        self.status = "strata-3d 도면 생성 중…".to_owned();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let outcome = fetch_sheet_with_timeouts(
                transport.as_ref(),
                &pipe,
                &png,
                Some(&pdf),
                BridgeTimeouts::default(),
                &cancel_bg,
            );
            let _ = tx.send(outcome);
        });
        self.rx = Some((BridgeAction::Sheet, rx));
        true
    }
}

/// Formats a completed bridge outcome into Korean status text (`KaStrata3dLink.cpp:54-81`).
#[must_use]
pub fn format_outcome(action: BridgeAction, r: &Outcome) -> String {
    if !r.ok {
        return format!("strata-3d 실패: {}", r.error);
    }
    match action {
        BridgeAction::Open => {
            let mut parts = Vec::new();
            if !r.survey_message.is_empty() {
                parts.push(r.survey_message.clone());
            }
            if !r.evaluation_summary.is_empty() {
                parts.push(r.evaluation_summary.clone());
            }
            if !r.crs.is_empty() {
                parts.push(format!("({})", r.crs));
            }
            if parts.is_empty() {
                "strata-3d 연동 완료".to_owned()
            } else {
                parts.join(" · ")
            }
        }
        BridgeAction::Sheet => format!("도면 저장 완료: {}", r.png),
    }
}

#[cfg(test)]
#[path = "strata3d_link_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "strata3d_resolve_tests.rs"]
mod resolve_tests;
