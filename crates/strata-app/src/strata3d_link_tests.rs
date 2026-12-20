//! Unit tests for `strata3d_link` (`target/cpp-ref/tests/test_strata3d_link.cpp`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use super::{
    connect_pipe_with_retry, fetch_sheet_with, open_and_evaluate_with, survey_gpkg_from_path,
    BridgeTransport, LaunchedProcess, Strata3dUiState, TransportError, NO_SURVEY_MSG,
};

struct DummyProcess;
impl LaunchedProcess for DummyProcess {
    fn try_wait_exited(&mut self) -> Result<Option<i32>, String> {
        Ok(None)
    }
    fn kill_and_wait(&mut self) {}
}

struct MockTransport {
    cmds: Mutex<Vec<String>>,
    reqs: Mutex<Vec<Value>>,
    timeouts: Mutex<Vec<(String, Duration)>>,
    launch_args: Mutex<Vec<Vec<String>>>,
    launches: AtomicUsize,
    hello_ok: bool,
    hello_after_launch: bool,
    open_ok: bool,
    eval_ok: bool,
    write_png: bool,
    delay: Duration,
}

impl Default for MockTransport {
    fn default() -> Self {
        Self {
            cmds: Mutex::new(Vec::new()),
            reqs: Mutex::new(Vec::new()),
            timeouts: Mutex::new(Vec::new()),
            launch_args: Mutex::new(Vec::new()),
            launches: AtomicUsize::new(0),
            hello_ok: true,
            hello_after_launch: false,
            open_ok: true,
            eval_ok: true,
            write_png: true,
            delay: Duration::ZERO,
        }
    }
}

impl BridgeTransport for MockTransport {
    fn request(&self, _pipe: &str, req: &Value, timeout: Duration) -> Result<Value, TransportError> {
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        let cmd = req.get("cmd").and_then(Value::as_str).unwrap_or_default().to_owned();
        self.cmds.lock().unwrap().push(cmd.clone());
        self.reqs.lock().unwrap().push(req.clone());
        self.timeouts.lock().unwrap().push((cmd.clone(), timeout));
        match cmd.as_str() {
            "hello" => {
                if self.hello_ok || (self.hello_after_launch && self.launches.load(Ordering::Acquire) > 0) {
                    Ok(json!({"ok": true, "protocol": 1}))
                } else {
                    Err(TransportError::Disconnected("strata-3d 에 연결하지 못했습니다".to_owned()))
                }
            }
            "openSurvey" => {
                if self.open_ok {
                    Ok(json!({"ok": true, "survey": {"layers": ["survey_area", "trial_trench"]}}))
                } else {
                    Ok(json!({"ok": false, "error": "bad gpkg"}))
                }
            }
            "evaluate" => {
                if self.eval_ok {
                    Ok(json!({"ok": true, "evaluation": {"summary": "반경 500 m 안 유산 3건", "crs": "EPSG:5186"}}))
                } else {
                    Ok(json!({"ok": false, "error": "eval failed"}))
                }
            }
            "renderSheet" => {
                let png = req.get("png").and_then(Value::as_str).unwrap_or_default();
                let pdf = req.get("pdf").and_then(Value::as_str).unwrap_or_default();
                if self.write_png {
                    std::fs::write(png, b"png-bytes").unwrap();
                    if !pdf.is_empty() {
                        std::fs::write(pdf, b"%PDF-1.4").unwrap();
                    }
                }
                Ok(json!({"ok": true, "sheet": {"png": png, "pdf": pdf}}))
            }
            _ => Ok(json!({"ok": false, "error": "unknown"})),
        }
    }

    fn launch(&self, _exe: &Path, args: &[String]) -> Result<Box<dyn LaunchedProcess>, TransportError> {
        self.launches.fetch_add(1, Ordering::AcqRel);
        self.launch_args.lock().unwrap().push(args.to_vec());
        Ok(Box::new(DummyProcess))
    }
}

#[test]
fn finds_survey_gpkg_from_project_file_variants() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        survey_gpkg_from_path(Some(Path::new("geopackage:C:/a/b.gpkg?projectName=x"))),
        Some(PathBuf::from("C:/a/b.gpkg"))
    );
    assert_eq!(
        survey_gpkg_from_path(Some(Path::new("C:/a/b.GPKG"))),
        Some(PathBuf::from("C:/a/b.GPKG"))
    );
    assert_eq!(survey_gpkg_from_path(None), None);
    let qgz = dir.path().join("현장.qgz");
    std::fs::write(&qgz, b"").unwrap();
    assert_eq!(survey_gpkg_from_path(Some(&qgz)), None);
    let sibling = dir.path().join("현장.gpkg");
    std::fs::write(&sibling, b"").unwrap();
    assert_eq!(survey_gpkg_from_path(Some(&qgz)), Some(sibling));
}

#[test]
fn unopened_survey_is_rejected_without_transport_call() {
    let transport = Arc::new(MockTransport::default());
    let mut ui = Strata3dUiState::default();
    let started = ui.start_open_with(None, "pipe".to_owned(), None, transport.clone());
    assert!(!started);
    assert!(!ui.busy);
    assert_eq!(ui.status, NO_SURVEY_MSG);
    assert!(transport.cmds.lock().unwrap().is_empty());
}

#[test]
fn open_and_evaluate_round_trips_and_reports_errors() {
    let dir = tempfile::tempdir().unwrap();
    let gpkg = dir.path().join("survey.gpkg");
    std::fs::write(&gpkg, b"gpkg").unwrap();

    let ok_t = MockTransport::default();
    let r = open_and_evaluate_with(&ok_t, "p", None, &gpkg);
    assert!(r.ok, "{}", r.error);
    assert_eq!(*ok_t.cmds.lock().unwrap(), vec!["hello", "openSurvey", "evaluate"]);
    assert_eq!(ok_t.launches.load(Ordering::Acquire), 0);
    assert!(r.survey_message.contains("레이어 2개"));
    assert_eq!(r.evaluation_summary, "반경 500 m 안 유산 3건");
    assert_eq!(r.crs, "EPSG:5186");

    let fail_t = MockTransport { open_ok: false, ..Default::default() };
    let rf = open_and_evaluate_with(&fail_t, "p", None, &gpkg);
    assert!(!rf.ok);
    assert!(rf.error.contains("조사 열기 실패"));

    let no_bridge = MockTransport { hello_ok: false, ..Default::default() };
    let rm = open_and_evaluate_with(&no_bridge, "p", None, &gpkg);
    assert!(!rm.ok);
    assert!(rm.error.contains("STRATA_3D_EXE"));
}

#[test]
fn fetch_sheet_writes_png_pdf_and_detects_missing_output() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("도면.png");
    let pdf = dir.path().join("도면.pdf");

    let ok_t = MockTransport::default();
    let r = fetch_sheet_with(&ok_t, "p", &png, Some(&pdf));
    assert!(r.ok, "{}", r.error);
    assert!(png.exists() && pdf.exists());

    let missing_png = dir.path().join("empty.png");
    let fail_t = MockTransport { write_png: false, ..Default::default() };
    let rf = fetch_sheet_with(&fail_t, "p", &missing_png, None);
    assert!(!rf.ok);
    assert!(rf.error.contains("만들지 못했습니다"));
}

#[test]
fn ui_state_blocks_concurrent_requests_while_busy() {
    let dir = tempfile::tempdir().unwrap();
    let gpkg = dir.path().join("survey.gpkg");
    std::fs::write(&gpkg, b"gpkg").unwrap();

    let slow = Arc::new(MockTransport { delay: Duration::from_millis(60), ..Default::default() });
    let mut ui = Strata3dUiState::default();
    assert!(ui.start_open_with(Some(&gpkg), "p".to_owned(), None, slow.clone()));
    assert!(ui.busy);
    // Second click while busy must be rejected cleanly.
    assert!(!ui.start_sheet_with("p".to_owned(), dir.path().join("a.png"), dir.path().join("a.pdf"), slow));
    for _ in 0..50 {
        if !ui.poll() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(!ui.busy);
    assert!(ui.status.contains("반경 500 m 안 유산 3건"), "{}", ui.status);
    assert!(ui.status.contains("EPSG:5186"), "{}", ui.status);
}

#[test]
fn pipe_busy_231_retries_until_success_and_respects_timeout() {
    let mut attempts = 0usize;
    let res = connect_pipe_with_retry(Duration::from_millis(500), Duration::from_millis(5), || {
        attempts += 1;
        if attempts < 3 {
            Err(std::io::Error::from_raw_os_error(231))
        } else {
            Ok("connected")
        }
    });
    assert_eq!(res.unwrap(), "connected");
    assert_eq!(attempts, 3);

    let err = connect_pipe_with_retry::<()>(Duration::from_millis(25), Duration::from_millis(5), || {
        Err(std::io::Error::from_raw_os_error(231))
    })
    .unwrap_err();
    assert!(matches!(err, TransportError::PipeBusy(_)), "{err:?}");
    assert!(err.to_string().contains("연결하지 못했습니다"), "{err}");
}

#[test]
fn protocol_payloads_cli_args_precheck_and_cpp_timeouts_match_cpp_ref() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.gpkg");
    let fake_exe = dir.path().join("strata-3d.exe");
    std::fs::write(&fake_exe, b"").unwrap();

    // Missing gpkg must fail before launching or calling hello (Strata3dLink.cpp:124).
    let pre_t = MockTransport { hello_ok: false, hello_after_launch: true, ..Default::default() };
    let r_miss = open_and_evaluate_with(&pre_t, "custom-pipe", Some(&fake_exe), &missing);
    assert!(!r_miss.ok);
    assert_eq!(pre_t.launches.load(Ordering::Acquire), 0, "must not launch when gpkg missing");
    assert!(pre_t.cmds.lock().unwrap().is_empty(), "must not send hello when gpkg missing");

    let gpkg = dir.path().join("survey.gpkg");
    std::fs::write(&gpkg, b"gpkg").unwrap();
    let t = MockTransport { hello_ok: false, hello_after_launch: true, ..Default::default() };
    let r = open_and_evaluate_with(&t, "custom-pipe", Some(&fake_exe), &gpkg);
    assert!(r.ok, "{}", r.error);
    let launched = t.launch_args.lock().unwrap().clone();
    assert_eq!(
        launched,
        vec![vec!["--no-initial-scene".to_owned(), "--bridge-pipe".to_owned(), "custom-pipe".to_owned()]],
        "must pass --no-initial-scene and separate --bridge-pipe <pipe>"
    );
    let reqs = t.reqs.lock().unwrap().clone();
    let open_req = reqs.iter().find(|v| v.get("cmd") == Some(&json!("openSurvey"))).unwrap();
    assert_eq!(open_req.get("gpkg").and_then(Value::as_str), Some(gpkg.to_string_lossy().as_ref()));
    assert!(open_req.get("path").is_none(), "must use 'gpkg' key, not 'path'");
    let eval_req = reqs.iter().find(|v| v.get("cmd") == Some(&json!("evaluate"))).unwrap();
    assert_eq!(eval_req.get("target").and_then(Value::as_str), Some("survey"));

    let timeouts = t.timeouts.lock().unwrap().clone();
    assert!(timeouts.iter().any(|(c, d)| c == "openSurvey" && *d == Duration::from_secs(300)));
    assert!(timeouts.iter().any(|(c, d)| c == "evaluate" && *d == Duration::from_secs(120)));

    let png = dir.path().join("s.png");
    let rs = fetch_sheet_with(&t, "custom-pipe", &png, None);
    assert!(rs.ok, "{}", rs.error);
    assert!(t.timeouts.lock().unwrap().iter().any(|(c, d)| c == "renderSheet" && *d == Duration::from_secs(180)));
}

#[test]
fn survey_switch_clears_connecting_status() {
    let dir = tempfile::tempdir().unwrap();
    let survey_a = dir.path().join("a.gpkg");
    let survey_b = dir.path().join("b.gpkg");
    std::fs::write(&survey_a, b"a").unwrap();
    std::fs::write(&survey_b, b"b").unwrap();

    let slow = Arc::new(MockTransport { delay: Duration::from_millis(80), ..Default::default() });
    let mut ui = Strata3dUiState::default();
    assert!(ui.start_open_with(Some(&survey_a), "p".to_owned(), None, slow));
    assert!(ui.status.contains("연결 중"));

    assert!(!ui.poll_for_survey(Some(&survey_b)));
    assert!(!ui.busy);
    assert!(ui.status.is_empty(), "survey switch must clear connecting status, got: {:?}", ui.status);

    ui.status = "strata-3d 연동 완료".to_owned();
    ui.reset();
    assert!(!ui.busy && ui.status.is_empty(), "reset must clear completed status too");
}
