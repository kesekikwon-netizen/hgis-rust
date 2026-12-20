//! Right-click single-layer EPSG:5179 SHP export worker and UI hook (`layer.export5179`, S3-EXP5179).
//! C++ reference: `MainWindow::convertSelectedTo5179` (`MainWindowExport.cpp:100-129`).
//! Save dialog runs on the UI thread; PROJ/GDAL reprojection and atomic 5-sidecar write run on a
//! named background thread (`"export-5179"`), never mutating source files, `card_drafts`, or `is_dirty`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use eframe::egui;
use strata_engine::{
    export_layer_to_epsg5179_shp, export_memory_layer_to_epsg5179_shp, normalized_path_key,
    SubmitEncoding,
};

use crate::app_state::user_error::FieldError;
use crate::app_state::StrataAppState;
use crate::submit_package_run::folder_name_part;

use super::export5179_source::{
    prevalidate_export5179, resolve_export5179_source, Export5179JobSource,
};
use super::ui_state::{with_ui_state, Export5179JobState, Export5179Outcome};

const ALREADY_RUNNING: &str =
    "이미 EPSG:5179 SHP 내보내기를 실행하고 있습니다. 끝난 뒤 다시 시도하세요.";
const TARGET_LOCKED: &str =
    "같은 파일 경로로 이미 내보내기가 진행 중입니다. 끝난 뒤 다시 시도하세요.";
const SHP_EXTS: [&str; 5] = ["shp", "shx", "dbf", "prj", "cpg"];

static ACTIVE_TARGETS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn active_targets() -> &'static Mutex<HashSet<String>> {
    ACTIVE_TARGETS.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Process-wide RAII target-path guard so concurrent exports never interleave `replace_sidecars`.
pub(crate) struct TargetLockGuard(String);

impl TargetLockGuard {
    pub(crate) fn acquire(target_shp: &Path) -> Option<Self> {
        let key = normalized_path_key(target_shp);
        let inserted = {
            let mut guard = active_targets().lock().unwrap_or_else(PoisonError::into_inner);
            guard.insert(key.clone())
        };
        if inserted { Some(Self(key)) } else { None }
    }
}

impl Drop for TargetLockGuard {
    fn drop(&mut self) {
        let mut guard = active_targets().lock().unwrap_or_else(PoisonError::into_inner);
        guard.remove(&self.0);
    }
}

/// Ensures the egui UI wakes up when the worker exits (including on panic).
struct RepaintOnDrop(Option<egui::Context>);

impl Drop for RepaintOnDrop {
    fn drop(&mut self) {
        if let Some(ctx) = &self.0 {
            ctx.request_repaint();
        }
    }
}

fn native_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    if cfg!(windows) { s.replace('/', "\\") } else { s.into_owned() }
}

fn canonical_shp_target(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp")) {
        path.with_extension("shp")
    } else {
        let mut os = path.as_os_str().to_os_string();
        os.push(".shp");
        PathBuf::from(os)
    }
}

/// Sanitizes a layer display name into `<sanitized>_5179.shp` (`SubmitReadme.cpp:106-110`).
pub(crate) fn default_export5179_filename(layer_name: &str) -> String {
    let part = folder_name_part(layer_name);
    if part.is_empty() { "layer_5179.shp".to_owned() } else { format!("{part}_5179.shp") }
}

fn pick_export5179_target(app: &StrataAppState, layer_name: &str) -> Option<PathBuf> {
    if let Some(path) = &app.convert_5179_target_override {
        return Some(path.clone());
    }
    if cfg!(test) {
        return None;
    }
    rfd::FileDialog::new()
        .set_title("EPSG:5179 SHP 저장 경로")
        .set_directory(app.preferred_survey_dir())
        .set_file_name(default_export5179_filename(layer_name))
        .add_filter("SHP", &["shp"])
        .save_file()
}

fn target_conflicts_with_loaded(app: &StrataAppState, raw_target: &Path, target_shp: &Path) -> Option<&'static str> {
    let mut keys = Vec::with_capacity(6);
    keys.push(normalized_path_key(raw_target));
    for ext in SHP_EXTS {
        keys.push(normalized_path_key(&target_shp.with_extension(ext)));
    }
    if let Some(survey) = &app.survey_path {
        let k = normalized_path_key(survey);
        if keys.iter().any(|t| t == &k) {
            return Some("열려 있는 조사 파일과 같은 경로에는 덮어쓸 수 없습니다. 다른 파일 이름을 선택하세요.");
        }
    }
    for loaded in app.ref_vectors.file_paths() {
        let k = normalized_path_key(&loaded);
        if keys.iter().any(|t| t == &k) {
            return Some("불러온 원본 레이어 파일과 같은 경로에는 덮어쓸 수 없습니다. 다른 파일 이름을 선택하세요.");
        }
    }
    None
}

fn report_export_failure(app: &mut StrataAppState, layer_name: &str, err: &str) {
    let msg = format!("저장하지 못했습니다. {err}");
    app.show_status_message(msg);
    app.warn_field(FieldError::warn(
        "EPSG:5179 내보내기",
        &format!("「{layer_name}」을(를) 내보내지 못했습니다."),
        err,
        "선택한 레이어의 도형·좌표계와 저장 위치를 확인한 뒤 다시 시도하세요.",
    ));
}

/// Whether a background single-layer EPSG:5179 export is currently in flight.
pub(crate) fn is_export5179_running(app: &StrataAppState) -> bool {
    with_ui_state(app, |st| st.export5179_job.is_some())
}

/// Starts a background EPSG:5179 SHP export for the right-clicked layer `key`.
pub(crate) fn request_export5179(app: &mut StrataAppState, key: &str) -> bool {
    if is_export5179_running(app) {
        app.show_status_message(ALREADY_RUNNING);
        return false;
    }
    let layer_name_hint = app
        .left_layers
        .entries
        .iter()
        .find(|e| e.layer_key == key)
        .map_or_else(|| key.to_owned(), |e| e.label_ko.clone());

    // Cheap validation before opening save dialog (avoids cloning geometry before user confirms).
    let layer_name = match prevalidate_export5179(app, key) {
        Ok(name) => name,
        Err(err) => {
            report_export_failure(app, &layer_name_hint, &err);
            return false;
        }
    };

    let Some(target) = pick_export5179_target(app, &layer_name) else {
        return false;
    };
    let target_shp = canonical_shp_target(&target);

    if let Some(conflict) = target_conflicts_with_loaded(app, &target, &target_shp) {
        report_export_failure(app, &layer_name, conflict);
        return false;
    }

    // Build read-only snapshot ONCE (overlays card drafts read-only, never mutates state).
    let (_, source) = match resolve_export5179_source(app, key) {
        Ok(pair) => pair,
        Err(err) => {
            report_export_failure(app, &layer_name, &err);
            return false;
        }
    };

    let Some(target_lock) = TargetLockGuard::acquire(&target_shp) else {
        report_export_failure(app, &layer_name, TARGET_LOCKED);
        return false;
    };

    let wake_ctx = with_ui_state(app, |st| st.ctx_wake.clone());
    let worker_ctx = wake_ctx.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_worker = Arc::clone(&cancel);
    let (tx, rx) = mpsc::channel();
    let worker_name = layer_name.clone();
    let worker_target = target.clone();
    let spawned = std::thread::Builder::new().name("export-5179".to_owned()).spawn(move || {
        let _wake = RepaintOnDrop(worker_ctx);
        if cancel_worker.load(Ordering::Relaxed) {
            drop(target_lock);
            return;
        }
        let res = match source {
            Export5179JobSource::Memory(spec) => {
                export_memory_layer_to_epsg5179_shp(&spec, &worker_target, SubmitEncoding::Utf8)
            }
            Export5179JobSource::File { source, source_encoding } => export_layer_to_epsg5179_shp(
                &source,
                &worker_target,
                SubmitEncoding::Utf8,
                source_encoding.as_deref(),
            ),
        };
        drop(target_lock);
        let _ = tx.send(Export5179Outcome { layer_name: worker_name, result: res.map_err(|e| e.0) });
    });
    let handle = match spawned {
        Ok(h) => h,
        Err(err) => {
            report_export_failure(app, &layer_name, &format!("내보내기 작업 스레드를 시작하지 못했습니다: {err}"));
            return false;
        }
    };

    with_ui_state(app, |st| {
        st.export5179_job = Some(Export5179JobState {
            layer_name: layer_name.clone(),
            cancel,
            rx,
            handle: Some(handle),
        });
    });
    if let Some(ctx) = &wake_ctx {
        ctx.request_repaint();
    }
    app.show_status_message(format!("「{layer_name}」을(를) EPSG:5179 SHP로 내보내는 중…"));
    true
}

/// Polls an active background single-layer EPSG:5179 export every frame (50 ms throttle while waiting).
pub(crate) fn poll_export5179(app: &mut StrataAppState, ctx: &egui::Context) {
    let polled = with_ui_state(app, |st| {
        let job = st.export5179_job.as_ref()?;
        match job.rx.try_recv() {
            Ok(out) => {
                let handle = st.export5179_job.take().and_then(|mut j| j.handle.take());
                ctx.request_repaint();
                Some((handle, Ok(out)))
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                None
            }
            Err(TryRecvError::Disconnected) => {
                let done = st.export5179_job.take();
                let name = done.as_ref().map_or_else(|| "레이어".to_owned(), |j| j.layer_name.clone());
                let handle = done.and_then(|mut j| j.handle.take());
                ctx.request_repaint();
                Some((handle, Err((name, "EPSG:5179 SHP 내보내기 작업이 예기치 않게 중단되었습니다.".to_owned()))))
            }
        }
    });
    if let Some((handle, outcome)) = polled {
        if let Some(h) = handle {
            let _ = h.join();
        }
        match outcome {
            Ok(out) => match out.result {
                Ok((written, count)) => {
                    app.show_status_message(format!(
                        "EPSG:5179 SHP로 내보냈습니다 ({count}개): {}",
                        native_path(&written)
                    ));
                }
                Err(err) => report_export_failure(app, &out.layer_name, &err),
            },
            Err((name, msg)) => report_export_failure(app, &name, &msg),
        }
    }
}

/// Signals cancellation and performs a bounded wait (<= 2 s) when the application exits (`gui_shell::on_exit`).
pub(crate) fn shutdown_export5179(app: &mut StrataAppState) {
    let job = with_ui_state(app, |st| st.export5179_job.take());
    if let Some(mut job) = job {
        job.cancel.store(true, Ordering::Relaxed);
        match job.rx.recv_timeout(Duration::from_secs(2)) {
            Ok(_) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(h) = job.handle.take() {
                    let _ = h.join();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
