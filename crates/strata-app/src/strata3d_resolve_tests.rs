//! Regression tests for `P0-1`, `P1-3`, `P1-5`, `P2-6` on `strata3d_link` / `strata3d_pipe`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{
    build_launch_command, open_and_evaluate_with_timeouts, BridgeTimeouts, BridgeTransport,
    LaunchedProcess, Strata3dUiState, TransportError,
};
use crate::app_state::StrataAppState;
use crate::dialogs_modal::render_active_modal_dialogs;

struct TrackedProcess {
    exit_code: Option<i32>,
    killed: Arc<AtomicUsize>,
}

impl LaunchedProcess for TrackedProcess {
    fn try_wait_exited(&mut self) -> Result<Option<i32>, String> {
        Ok(self.exit_code)
    }

    fn kill_and_wait(&mut self) {
        self.killed.fetch_add(1, Ordering::AcqRel);
    }
}

struct ScenarioTransport {
    mode: ScenarioMode,
    killed: Arc<AtomicUsize>,
    launches: AtomicUsize,
}

enum ScenarioMode {
    CrashImmediately,
    PipeBusy,
    HangOnOpen,
    SlowSuccess(Duration),
}

impl BridgeTransport for ScenarioTransport {
    fn request(&self, _pipe: &str, req: &Value, _timeout: Duration) -> Result<Value, TransportError> {
        let cmd = req.get("cmd").and_then(Value::as_str).unwrap_or_default();
        match &self.mode {
            ScenarioMode::CrashImmediately => Err(TransportError::Disconnected("no pipe".to_owned())),
            ScenarioMode::PipeBusy => Err(TransportError::PipeBusy("busy".to_owned())),
            ScenarioMode::HangOnOpen => match cmd {
                "hello" if self.launches.load(Ordering::Acquire) > 0 => Ok(json!({"ok": true})),
                "hello" => Err(TransportError::Disconnected("not running".to_owned())),
                "openSurvey" => Err(TransportError::Timeout("timed out".to_owned())),
                _ => Ok(json!({"ok": false})),
            },
            ScenarioMode::SlowSuccess(d) => {
                std::thread::sleep(*d);
                match cmd {
                    "hello" => Ok(json!({"ok": true})),
                    "openSurvey" => Ok(json!({"ok": true, "survey": {"layers": ["survey_area"]}})),
                    "evaluate" => Ok(json!({"ok": true, "evaluation": {"summary": "완료", "crs": "EPSG:5187"}})),
                    _ => Ok(json!({"ok": true})),
                }
            }
        }
    }

    fn launch(&self, _exe: &Path, _args: &[String]) -> Result<Box<dyn LaunchedProcess>, TransportError> {
        self.launches.fetch_add(1, Ordering::AcqRel);
        let exit_code = matches!(self.mode, ScenarioMode::CrashImmediately).then_some(42);
        Ok(Box::new(TrackedProcess { exit_code, killed: Arc::clone(&self.killed) }))
    }
}

#[test]
fn launch_command_sets_current_dir_and_separate_args() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("bin").join("strata-3d.exe");
    let args = vec![
        "--no-initial-scene".to_owned(),
        "--bridge-pipe".to_owned(),
        "pipe-x".to_owned(),
    ];
    let cmd = build_launch_command(&exe, &args);
    assert_eq!(cmd.get_current_dir(), Some(dir.path().join("bin").as_path()));
    let got_args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(got_args, args);
}

#[test]
fn immediate_crash_fails_fast_without_waiting_full_startup_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let gpkg = dir.path().join("s.gpkg");
    let exe = dir.path().join("strata-3d.exe");
    std::fs::write(&gpkg, b"gpkg").unwrap();
    std::fs::write(&exe, b"").unwrap();
    let killed = Arc::new(AtomicUsize::new(0));
    let t = ScenarioTransport {
        mode: ScenarioMode::CrashImmediately,
        killed: Arc::clone(&killed),
        launches: AtomicUsize::new(0),
    };
    let timeouts = BridgeTimeouts {
        startup: Duration::from_secs(10),
        startup_poll: Duration::from_millis(20),
        ..BridgeTimeouts::default()
    };
    let start = Instant::now();
    let out = open_and_evaluate_with_timeouts(&t, "p", Some(&exe), &gpkg, timeouts, &AtomicBool::new(false));
    assert!(!out.ok);
    assert!(out.error.contains("42"), "must report crash exit code: {}", out.error);
    assert!(start.elapsed() < Duration::from_secs(2), "must fail fast on child exit");
}

#[test]
fn pipe_busy_structured_error_aborts_without_launching() {
    let dir = tempfile::tempdir().unwrap();
    let gpkg = dir.path().join("s.gpkg");
    let exe = dir.path().join("strata-3d.exe");
    std::fs::write(&gpkg, b"gpkg").unwrap();
    std::fs::write(&exe, b"").unwrap();
    let t = ScenarioTransport {
        mode: ScenarioMode::PipeBusy,
        killed: Arc::new(AtomicUsize::new(0)),
        launches: AtomicUsize::new(0),
    };
    let out = open_and_evaluate_with_timeouts(&t, "p", Some(&exe), &gpkg, BridgeTimeouts::default(), &AtomicBool::new(false));
    assert!(!out.ok);
    assert_eq!(t.launches.load(Ordering::Acquire), 0, "PipeBusy must not spawn a duplicate process");
}

#[test]
fn timeout_on_open_kills_spawned_child_process() {
    let dir = tempfile::tempdir().unwrap();
    let gpkg = dir.path().join("s.gpkg");
    let exe = dir.path().join("strata-3d.exe");
    std::fs::write(&gpkg, b"gpkg").unwrap();
    std::fs::write(&exe, b"").unwrap();
    let killed = Arc::new(AtomicUsize::new(0));
    let t = ScenarioTransport {
        mode: ScenarioMode::HangOnOpen,
        killed: Arc::clone(&killed),
        launches: AtomicUsize::new(0),
    };
    let timeouts = BridgeTimeouts {
        startup: Duration::from_millis(500),
        startup_poll: Duration::from_millis(10),
        ..BridgeTimeouts::default()
    };
    let out = open_and_evaluate_with_timeouts(&t, "p", Some(&exe), &gpkg, timeouts, &AtomicBool::new(false));
    assert!(!out.ok);
    assert_eq!(killed.load(Ordering::Acquire), 1, "spawned child must be killed & reaped on timeout");
}

#[test]
fn survey_switch_discards_stale_strata3d_result_and_global_poll_clears_busy_off_3d_tab() {
    let dir = tempfile::tempdir().unwrap();
    let survey_a = dir.path().join("a.gpkg");
    let survey_b = dir.path().join("b.gpkg");
    std::fs::write(&survey_a, b"a").unwrap();
    std::fs::write(&survey_b, b"b").unwrap();

    // Survey switch discards stale completion.
    let slow = Arc::new(ScenarioTransport {
        mode: ScenarioMode::SlowSuccess(Duration::from_millis(25)),
        killed: Arc::new(AtomicUsize::new(0)),
        launches: AtomicUsize::new(0),
    });
    let mut ui = Strata3dUiState::default();
    assert!(ui.start_open_with(Some(&survey_a), "p".to_owned(), None, slow.clone()));
    assert!(!ui.poll_for_survey(Some(&survey_b)));
    assert!(!ui.busy, "survey switch must clear busy immediately");
    assert!(!ui.status.contains("완료"), "stale outcome must not overwrite status: {}", ui.status);

    // Tab-independent polling through render_active_modal_dialogs clears busy even when not on 3D tab.
    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(survey_a.clone());
    assert!(app.modals.strata3d.start_open_with(Some(&survey_a), "p".to_owned(), None, slow));
    assert!(app.modals.strata3d.busy);
    let ctx = eframe::egui::Context::default();
    for _ in 0..80 {
        ctx.run_pass(eframe::egui::RawInput::default(), |ctx| {
            render_active_modal_dialogs(&mut app, ctx);
        }).textures_delta.clear();
        if !app.modals.strata3d.busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!app.modals.strata3d.busy, "global modal poll must clear busy off the 3D tab");
    assert!(app.modals.strata3d.status.contains("완료"), "{}", app.modals.strata3d.status);
}
