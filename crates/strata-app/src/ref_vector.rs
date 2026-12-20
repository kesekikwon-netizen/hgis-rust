//! Reference vector layers of the legend: downloaded maps kept as tables in the survey folder (sheet lines,
//! geology, soil, rivers, parcels).
//!
//! C++ adds such a file to the project as a read-only layer in the reference part of the legend
//! (`target/cpp-ref/src/app/KaTopographicImportDialog.cpp:871-995`, `src/core/GeologyMapService.cpp:924`).
//! Here a layer is its legend row plus a file: it is read and drawn only while the row is in the legend and
//! checked (owner 2026-11-15, docs/RUST_PLAN.md 2.9), off the UI thread, as one picture around the view.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Rect};

use crate::ref_vector::cache::{evict_hidden_over_budget, paint_slot, RefCachePolicy, RefSlot, SlotCache};
use crate::ref_vector::data::{LoadSpec, Look};
use crate::ref_vector::elevation::{load, Drawn};
use crate::ref_vector::labels::Runner;

#[path = "ref_vector_cache.rs"]
pub(crate) mod cache;

#[path = "ref_vector_clip.rs"]
pub(crate) mod clip;
#[path = "ref_vector_data.rs"]
pub(crate) mod data;
#[path = "ref_vector_snap.rs"]
pub(crate) mod snap;
#[path = "ref_vector_elevation.rs"]
pub(crate) mod elevation;
#[path = "ref_vector_labels.rs"]
pub(crate) mod labels;
/// The pictures of a sheet's PDF.
#[path = "ref_vector_print.rs"]
pub(crate) mod print;
/// The ribbon buttons that fetch such layers.
#[path = "ref_map.rs"]
pub(crate) mod map;
/// The 지적 button: its run and its row.
#[path = "cadastral_run.rs"]
pub(crate) mod cadastral;
#[path = "ref_vector_raster.rs"]
pub(crate) mod raster;
/// The app's side: legend rows, and the painting of every frame.
#[path = "ref_vector_show.rs"]
mod show;
#[path = "ref_vector_text.rs"]
pub(crate) mod text;
#[path = "ref_vector_stroke.rs"]
pub(crate) mod stroke;
#[path = "ref_vector_view.rs"]
mod view;
#[cfg(test)]
#[path = "ref_vector_tests.rs"]
mod tests;

/// What the status line says when the file of a layer cannot be read (`MainWindowOverlay.cpp`, 「지질도 표시
/// 실패」 default text; docs/senior/research/post/geology.md rule 41).
pub(crate) const OPEN_FAILED: &str = "받은 지도를 열지 못했습니다. 기존 지도는 유지됩니다. 다시 내려받으세요.";

enum Shapes {
    Wanted,
    Loading(Receiver<(Result<Drawn, String>, f32)>),
    Ready(Drawn),
    Failed,
}

struct Layer {
    key: String,
    spec: LoadSpec,
    shapes: Shapes,
    slots: [SlotCache; 2],
    /// Name-column text and the provider encoding it was read with (`setProviderEncoding`, LayerOps.cpp:480).
    label_names: Option<(String, Vec<String>)>,
}

impl Layer {
    fn new(key: String, spec: LoadSpec) -> Self {
        Self {
            key,
            spec,
            shapes: Shapes::Wanted,
            slots: [SlotCache::default(), SlotCache::default()],
            label_names: None,
        }
    }
}

/// The reference vector layers of the open survey.
pub(crate) struct RefVectorLayers {
    layers: Vec<Layer>,
    /// Keys imported without a real georeferenced CRS (e.g. `NoCoordinates` DXF or `.shp` without valid `.prj`),
    /// paired with their `spec.file` so replacing a key with another file never inherits a stale flag.
    raw_local_keys: BTreeMap<String, PathBuf>,
    runner: Runner,
    pictures_made: u32,
    labels: labels::Labels,
    /// The world box of the map as it was painted last (`[min x, min y, max x, max y]`, work CRS).
    pub(crate) map_box: Option<[f64; 4]>,
    policy: RefCachePolicy,
}

impl Default for RefVectorLayers {
    fn default() -> Self {
        let runner: Runner = Arc::new(|work| drop(std::thread::spawn(work)));
        Self { layers: Vec::new(), raw_local_keys: BTreeMap::new(), runner, pictures_made: 0, labels: labels::Labels::default(), map_box: None, policy: RefCachePolicy::default() }
    }
}

impl std::fmt::Debug for RefVectorLayers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.layers.iter().map(|l| &l.key)).finish()
    }
}

/// A copy of the app state knows which layers there are; shapes and pictures stay with the original.
impl Clone for RefVectorLayers {
    fn clone(&self) -> Self {
        let layers = self.layers.iter().map(|l| Layer::new(l.key.clone(), l.spec.clone())).collect();
        Self { layers, raw_local_keys: self.raw_local_keys.clone(), runner: Arc::clone(&self.runner), pictures_made: 0, labels: labels::Labels::default(), map_box: None, policy: self.policy.clone() }
    }
}

/// What painting a layer found out, for the legend row and the status line.
#[derive(Default)]
struct Painted {
    rows: Option<u64>,
    failed_now: bool,
    /// Seconds the reading took, and the size and seconds of a picture that arrived in this frame.
    read_secs: Option<f32>,
    drawn: Option<(u32, u32, f32)>,
    /// What the map engine needs to label the layer, once its picture is on the map.
    labelled: Option<strata_mapengine::LabelSource>,
}

impl RefVectorLayers {
    pub(crate) fn has(&self, key: &str) -> bool {
        self.layers.iter().any(|l| l.key == key)
    }

    /// Whether a layer is still being read or drawn (the scripted screenshots wait for it).
    pub(crate) fn is_busy(&self) -> bool {
        self.labels.is_busy()
            || self.layers.iter().any(|l| matches!(l.shapes, Shapes::Loading(_)) || l.slots.iter().any(|s| s.drawing.is_some()))
    }

    /// Whether the swapped-in offscreen picture set or any shown layer's shape load is busy.
    pub(crate) fn is_shown_busy(&self, shown: &[&str]) -> bool {
        self.labels.is_busy()
            || self.layers.iter().any(|l| {
                l.slots.iter().any(|s| s.drawing.is_some())
                    || (shown.contains(&l.key.as_str()) && matches!(l.shapes, Shapes::Loading(_)))
            })
    }

    #[cfg(test)]
    pub(crate) fn set_test_runner(&mut self, runner: Runner) { self.runner = runner; }

    /// The box of what a layer draws in the work CRS, once it is read (「선택한 레이어로 이동」).
    pub(crate) fn extent_of(&self, key: &str) -> Option<[f64; 4]> {
        self.layers.iter().find(|l| l.key == key).and_then(|l| if let Shapes::Ready(data) = &l.shapes { data.extent() } else { None })
    }

    /// The file the layer of this row is drawn from.
    pub(crate) fn file_of(&self, key: &str) -> Option<&Path> { self.layers.iter().find(|l| l.key == key).map(|l| l.spec.file.as_path()) }
    /// All file paths currently backed by loaded reference/user vector layers.
    pub(crate) fn file_paths(&self) -> Vec<PathBuf> { self.layers.iter().map(|l| l.spec.file.clone()).collect() }
    /// Marks or clears `key` as raw-local (no real georeferenced CRS) bound to its current `spec.file`.
    pub(crate) fn set_raw_local(&mut self, key: &str, raw: bool) {
        self.raw_local_keys.retain(|k, _| self.layers.iter().any(|l| l.key == *k));
        if raw { if let Some(p) = self.file_of(key).map(Path::to_path_buf) { self.raw_local_keys.insert(key.to_owned(), p); } }
        else { self.raw_local_keys.remove(key); }
    }
    /// Whether `key` was imported without a real georeferenced CRS (and still points to that same file).
    pub(crate) fn is_raw_local(&self, key: &str) -> bool { self.raw_local_keys.get(key).is_some_and(|p| self.file_of(key) == Some(p.as_path())) }
    /// Loaded row count when the layer's vector shapes have finished reading (`None` if unloaded or elevation).
    pub(crate) fn loaded_row_count(&self, key: &str) -> Option<usize> {
        self.layers.iter().find(|l| l.key == key).and_then(|l| match &l.shapes { Shapes::Ready(d) => d.rows().map(|n| usize::try_from(n).unwrap_or(usize::MAX)), _ => None })
    }
    /// All that the layer of this row is drawn by.
    pub(crate) fn spec_of(&self, key: &str) -> Option<&data::LoadSpec> { self.layers.iter().find(|l| l.key == key).map(|l| &l.spec) }
    /// How the layer of this row is drawn (the legend menu offers what fits it).
    pub(crate) fn look_of(&self, key: &str) -> Option<&Look> { self.layers.iter().find(|l| l.key == key).map(|l| &l.spec.look) }

    /// Another look for a layer. It keeps what it read and shows its picture until the next one is made; a
    /// relief is read again (its light is made when it is read).
    pub(crate) fn set_look(&mut self, key: &str, look: Look) {
        if let Some(layer) = self.layers.iter_mut().find(|l| l.key == key && l.spec.look != look) {
            if !matches!(look, Look::Heights { .. }) {
                layer.shapes = Shapes::Wanted;
            }
            for slot in &mut layer.slots {
                slot.failed = None;
            }
            layer.spec.look = look;
        }
    }

    /// Other letters for a layer, or none: it is read again, with the text the letters need.
    pub(crate) fn set_label(&mut self, key: &str, label: Option<data::LabelLook>) {
        if let Some(layer) = self.layers.iter_mut().find(|l| l.key == key && l.spec.label != label) {
            (layer.shapes, layer.spec.label) = (Shapes::Wanted, label);
        }
    }

    /// The lines and rings of a layer that reach into a box of the work CRS, once the layer is read.
    pub(crate) fn runs_within(&self, key: &str, within: [f64; 4]) -> Vec<Vec<[f64; 2]>> {
        self.layers.iter().find(|l| l.key == key).map_or_else(Vec::new, |l| if let Shapes::Ready(data) = &l.shapes { data.runs_within(within) } else { Vec::new() })
    }

    /// The lowest and highest height an elevation layer holds inside a box of the work CRS.
    pub(crate) fn height_range(&self, key: &str, within: [f64; 4]) -> Option<(f32, f32)> {
        self.layers.iter().find(|l| l.key == key).and_then(|l| if let Shapes::Ready(data) = &l.shapes { data.height_range(within) } else { None })
    }

    /// Layers are kept in the work CRS: when the user changes it they are read again into the new one.
    fn follow_work_crs(&mut self, work_epsg: u32) {
        for layer in self.layers.iter_mut().filter(|l| l.spec.work_epsg != work_epsg) {
            *layer = Layer::new(layer.key.clone(), LoadSpec { work_epsg, ..layer.spec.clone() });
        }
    }

    /// Drops memory for removed rows (`!rows`), cancels in-flight jobs for unchecked rows, and keeps
    /// hidden textures within the LRU byte budget (PERF-10).
    fn release(&mut self, rows: &[&str], shown: &[&str]) {
        self.raw_local_keys.retain(|k, _| rows.contains(&k.as_str()));
        for layer in &mut self.layers {
            if !rows.contains(&layer.key.as_str()) {
                layer.shapes = Shapes::Wanted;
                for slot in &mut layer.slots { slot.clear_all(); }
            } else if !shown.contains(&layer.key.as_str()) {
                if matches!(layer.shapes, Shapes::Loading(_)) { layer.shapes = Shapes::Wanted; }
                for slot in &mut layer.slots { slot.drawing = None; }
            }
        }
        let mut refs: Vec<(&str, &mut [SlotCache; 2])> = self.layers.iter_mut().map(|l| (l.key.as_str(), &mut l.slots)).collect();
        evict_hidden_over_budget(&mut refs, shown, self.policy.hidden_budget_bytes);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&mut self, key: &str, slot_kind: RefSlot, ctx: &egui::Context, p: &egui::Painter, rect: Rect, vp: &strata_canvas2d::viewport::ViewportTransform, opacity: f32, paper_zoom: f32) -> Painted {
        let mut painted = Painted::default();
        let slot_idx = slot_kind.index();
        let rest_decision = self.policy.observe_rest(slot_kind, ctx, rect, vp);
        let Some(layer) = self.layers.iter_mut().find(|l| l.key == key) else {
            return painted;
        };
        if matches!(layer.shapes, Shapes::Wanted) {
            let (send, receive) = channel();
            let (spec, wake) = (layer.spec.clone(), ctx.clone());
            (self.runner)(Box::new(move || {
                let started = Instant::now();
                let read = load(&spec);
                let _ = send.send((read, started.elapsed().as_secs_f32()));
                wake.request_repaint();
            }));
            layer.shapes = Shapes::Loading(receive);
        }
        if let Shapes::Loading(receive) = &layer.shapes {
            match receive.try_recv() {
                Ok((Ok(data), secs)) => {
                    (painted.rows, painted.read_secs) = (data.rows(), Some(secs));
                    layer.shapes = Shapes::Ready(data);
                }
                Ok((Err(_), _)) | Err(TryRecvError::Disconnected) => {
                    painted.failed_now = true;
                    layer.shapes = Shapes::Failed;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let Shapes::Ready(data) = &layer.shapes else {
            return painted;
        };
        let touch = self.policy.next_tick();
        let (drawn, made, painted_any) = paint_slot(
            &mut layer.slots[slot_idx], key, slot_kind, data, &layer.spec.look,
            &self.runner, rest_decision, touch, ctx, p, rect, vp, opacity, paper_zoom,
        );
        painted.drawn = drawn;
        if made {
            self.pictures_made += 1;
        }
        if painted_any {
            painted.labelled = layer.spec.label.as_ref().map(|look| labels::source(key, &layer.spec, look));
        }
        painted
    }
}
