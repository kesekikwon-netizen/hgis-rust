//! Worker concurrency permits and off-thread `ColorImage` payload for `ref_vector_cache.rs`.
//! Prevents multi-layer thread oversubscription on post-pan redraws while bypassing permits
//! completely in synchronous `SheetScene` / `run_at_once()` passes so offscreen PDF export
//! never blocks behind screen workers.

use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui;

use crate::ref_vector::raster::RasterView;

/// Ready-to-upload image built off the UI thread so `ctx.load_texture` performs zero RGBA copying.
pub(super) struct RenderedImage {
    pub(super) view: RasterView,
    pub(super) image: egui::ColorImage,
    pub(super) bytes: usize,
}

static ACTIVE_REF_WORKERS: AtomicUsize = AtomicUsize::new(0);

fn max_ref_workers() -> usize {
    std::thread::available_parallelism()
        .map_or(2, std::num::NonZero::get)
        .clamp(1, 4)
}

/// Scales per-layer stroke sub-threads inversely with active `ref_vector` renders so simultaneous
/// layers do not oversubscribe CPU cores and starve the UI thread.
pub(crate) fn stroke_thread_budget() -> usize {
    let cores = std::thread::available_parallelism()
        .map_or(4, std::num::NonZero::get)
        .min(16);
    let active = ACTIVE_REF_WORKERS.load(Ordering::Relaxed).max(1);
    (cores / active).max(1)
}

/// RAII slot in the interactive `ref_vector` worker pool; wakes UI on drop so waiting layers launch.
pub(super) struct RefWorkerPermit {
    wake: egui::Context,
}

impl RefWorkerPermit {
    pub(super) fn try_acquire(wake: egui::Context) -> Option<Self> {
        let cap = max_ref_workers();
        let mut cur = ACTIVE_REF_WORKERS.load(Ordering::Relaxed);
        loop {
            if cur >= cap {
                return None;
            }
            match ACTIVE_REF_WORKERS.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(Self { wake }),
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Drop for RefWorkerPermit {
    fn drop(&mut self) {
        ACTIVE_REF_WORKERS.fetch_sub(1, Ordering::AcqRel);
        self.wake.request_repaint();
    }
}
