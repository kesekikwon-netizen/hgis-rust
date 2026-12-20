//! `real_survey` 는 실제 조사 자료(GeoPackage) 읽기·레이어 상태·도형 조작의 재수출 창구다.
//!
//! 원래 668줄 한 파일이던 것을 300줄 규칙(마스터플랜 Chapter 07)에 맞춰 나눴다.
//! 기존 `crate::real_survey::<이름>` 경로는 그대로 동작한다.
//!
//! `RealSurveyData` 의 `impl` 블록은 주제별 파일로 나뉘어 있다(Rust 는 같은 타입에 여러 파일의
//! `impl` 을 허용한다). 항목을 실제로 내보내는 것은 `real_survey_types` 하나이고, 나머지
//! 파일들은 `impl` 만 담는다. 그래서 `pub use` 는 그 하나만 하면 된다.

#[path = "real_survey_layers.rs"]
mod real_survey_layers;
#[path = "real_survey_load.rs"]
mod real_survey_load;
#[path = "real_survey_types.rs"]
mod real_survey_types;

pub use real_survey_types::*;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use strata_engine::SubmitEncoding;
use strata_storage::edit_buffer::FeatureSnapshot;
use strata_storage::survey_gpkg_read::SurveyFileTable;

use crate::gui_tab_drawing::sheet_scene::SheetScene;

/// Owned `Send + 'static` inputs for background submit-package generation (`ExportService.cpp:73-241`).
pub(crate) struct SubmitWorkerPlan {
    pub(crate) survey: PathBuf,
    pub(crate) out: PathBuf,
    pub(crate) encoding: SubmitEncoding,
    pub(crate) summary: String,
    pub(crate) errors_remain: bool,
    pub(crate) unsaved: bool,
    pub(crate) survey_name: String,
    pub(crate) app_line: String,
    pub(crate) reference_lines: Vec<String>,
    pub(crate) layer_titles: Vec<(&'static str, String)>,
    pub(crate) unsaved_snapshot: Option<(Vec<SurveyFileTable>, BTreeMap<u32, DistanceRing>)>,
    pub(crate) working_sheet: bool,
}

/// Progress and completion messages emitted by the submit-package background worker.
pub(crate) enum SubmitWorkerMsg {
    Progress {
        done: usize,
        total: usize,
        label: String,
    },
    Done(Result<PathBuf, String>),
}

/// Two-stage async submit export state: optional offscreen backdrop settle, then background I/O.
pub(crate) enum SubmitExportStage {
    PaintingBackdrop {
        scene: Box<SheetScene>,
        wait_for_tiles: bool,
        deadline: Instant,
        plan: Box<SubmitWorkerPlan>,
    },
    Exporting {
        rx: Receiver<SubmitWorkerMsg>,
    },
}

/// Active non-blocking submit package job bound to a single `StrataAppState`.
pub(crate) struct SubmitExportJob {
    pub(crate) stage: SubmitExportStage,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) label: String,
    pub(crate) started_with_modal: bool,
}

/// Active non-blocking nearby-heritage count job started by `run_site_buffer`.
pub(crate) struct BufferHeritageJob {
    pub(crate) meters: u32,
    pub(crate) pending_status: String,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) rx: Receiver<Result<usize, String>>,
}

/// Per-`StrataAppState` background worker slots and revision caches (`SheetPdfSlot.1`).
///
/// Dropping cancels live background workers immediately without blocking the UI thread.
#[derive(Default)]
pub(crate) struct AppAsyncSlots {
    pub(crate) ui_ctx: Option<egui::Context>,
    pub(crate) submit_export: Option<Box<SubmitExportJob>>,
    pub(crate) buffer_heritage: Option<Box<BufferHeritageJob>>,
    pub(crate) trench_sig_cache: RefCell<Option<(FeatureSnapshot, String)>>,
}

impl Drop for AppAsyncSlots {
    fn drop(&mut self) {
        if let Some(job) = &self.submit_export {
            job.cancel.store(true, Ordering::Release);
        }
        if let Some(job) = &self.buffer_heritage {
            job.cancel.store(true, Ordering::Release);
        }
    }
}

impl std::fmt::Debug for AppAsyncSlots {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppAsyncSlots")
            .field("submit_active", &self.submit_export.is_some())
            .field("buffer_active", &self.buffer_heritage.is_some())
            .finish()
    }
}

/// Owned `(dataset_name, layer_label, file, table)` descriptor for async buffer heritage counting.
pub(crate) type HeritageLayerRef = (&'static str, String, PathBuf, String);

/// Resolves the heritage dataset display name for a legend row (`NearbyHeritageFields.cpp:17-66`).
pub(crate) fn detect_heritage_dataset_name(layer_key: &str, label: &str) -> Option<&'static str> {
    if let Some(ds) = crate::heritage_run::dataset_of_key(layer_key) {
        return Some(ds.name);
    }
    let name = label.trim();
    for ds in &strata_refmap::heritage::DATASETS {
        if name == ds.name || name.starts_with(ds.name) {
            return Some(ds.name);
        }
    }
    if name.contains("지정유산") || name.contains("등록문화유산") || name.contains("보호구역") {
        return Some(strata_refmap::heritage::DATASETS[0].name);
    }
    None
}

fn find_heritage_code_col(columns: &[(String, strata_engine::ColumnKind)]) -> Option<&str> {
    let want = ["유산코드", strata_refmap::heritage::CODE_COLUMN];
    let text_cols = || {
        columns
            .iter()
            .filter(|(_, k)| *k == strata_engine::ColumnKind::Text)
            .map(|(n, _)| n.as_str())
    };
    want.iter()
        .find_map(|&t| text_cols().find(|&n| n == t))
        .or_else(|| {
            want.iter().find_map(|&t| {
                let low = t.to_lowercase();
                text_cols().find(|n| n.trim().to_lowercase() == low)
            })
        })
}

fn transform_nearby_shapes(
    shapes: strata_engine::Shapes,
    tr: Option<&strata_engine::Transformer>,
) -> Result<strata_check_export::nearby_collect::NearbyShape, String> {
    use strata_check_export::nearby_collect::NearbyShape;
    use strata_engine::Shapes;
    let Some(tr) = tr else {
        return Ok(match shapes {
            Shapes::Points(p) => NearbyShape::Points(p),
            Shapes::Lines(l) => NearbyShape::Lines(l),
            Shapes::Polygons(p) => NearbyShape::Polygons(p),
        });
    };
    Ok(match shapes {
        Shapes::Points(pts) => NearbyShape::Points(tr.transform_all(&pts).map_err(|e| e.0)?),
        Shapes::Lines(lines) => NearbyShape::Lines(
            lines.into_iter().map(|l| tr.transform_all(&l).map_err(|e| e.0)).collect::<Result<_, _>>()?,
        ),
        Shapes::Polygons(polys) => NearbyShape::Polygons(
            polys
                .into_iter()
                .map(|poly| poly.into_iter().map(|r| tr.transform_all(&r).map_err(|e| e.0)).collect::<Result<_, _>>())
                .collect::<Result<_, _>>()?,
        ),
    })
}

fn read_heritage_codes_cancellable(
    layer: &HeritageLayerRef,
    work_epsg: u32,
    cancel: &AtomicBool,
    out: &mut Vec<strata_check_export::nearby_collect::NearbyCandidate>,
) -> Result<(), String> {
    let (dataset_name, layer_name, file, table) = layer;
    let facts = strata_engine::table_facts(file, table).map_err(|e| e.0)?;
    let layer_epsg = facts.epsg.ok_or_else(|| format!("{}: 좌표계를 알 수 없습니다.", file.display()))?;
    let tr = if layer_epsg == work_epsg {
        None
    } else {
        Some(strata_engine::Transformer::new(layer_epsg, work_epsg).map_err(|e| e.0)?)
    };
    let query_cols: Vec<&str> = find_heritage_code_col(&facts.columns).into_iter().collect();
    let (mut fid, mut xf_err, mut canceled) = (0_usize, None, false);
    strata_engine::read_table(file, table, &query_cols, &mut |row| {
        if cancel.load(Ordering::Acquire) {
            canceled = true;
            return false;
        }
        fid += 1;
        let shapes = match transform_nearby_shapes(row.shapes, tr.as_ref()) {
            Ok(s) => s,
            Err(err) => {
                xf_err = Some(err);
                return false;
            }
        };
        let heritage_code = row
            .cells
            .first()
            .and_then(|c| match c {
                strata_engine::Cell::Text(s) => Some(s.trim().to_owned()),
                _ => None,
            })
            .unwrap_or_default();
        out.push(strata_check_export::nearby_collect::NearbyCandidate {
            feature_id: fid,
            dataset_name: (*dataset_name).to_owned(),
            layer_name: layer_name.clone(),
            site_name: String::new(),
            heritage_code,
            report_name: String::new(),
            project_name: String::new(),
            site_address: String::new(),
            institution: String::new(),
            era: String::new(),
            heritage_presence: String::new(),
            permit_number: String::new(),
            shapes,
        });
        true
    })
    .map_err(|e| e.0)?;
    if canceled {
        return Err("cancelled".to_owned());
    }
    if let Some(err) = xf_err {
        return Err(err);
    }
    Ok(())
}

/// Counts nearby heritage sites within `radius_m` off the UI thread (`MainWindowRibbon.cpp:816-839`).
pub(crate) fn spawn_buffer_heritage_worker(
    site_polygons: Vec<Vec<Vec<[f64; 2]>>>,
    layers: Vec<HeritageLayerRef>,
    work_epsg: u32,
    radius_m: f64,
    cancel: Arc<AtomicBool>,
    wake: Option<egui::Context>,
) -> Receiver<Result<usize, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut candidates = Vec::new();
        let mut err = None;
        for layer in &layers {
            if cancel.load(Ordering::Acquire) {
                return;
            }
            if let Err(e) = read_heritage_codes_cancellable(layer, work_epsg, &cancel, &mut candidates) {
                err = Some(e);
                break;
            }
        }
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let res = match err {
            Some(e) => Err(e),
            None => Ok(strata_check_export::nearby_collect::collect_nearby_items(
                &site_polygons,
                &candidates,
                radius_m,
            )
            .len()),
        };
        if !cancel.load(Ordering::Acquire) {
            let _ = tx.send(res);
            if let Some(ctx) = wake {
                ctx.request_repaint();
            }
        }
    });
    rx
}
