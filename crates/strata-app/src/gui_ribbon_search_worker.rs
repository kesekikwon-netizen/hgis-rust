//! Background worker channel, cancellation, and concurrency cap for location search (PERF-02 / P2-2).

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use strata_net::address_search::LocationHit;

use crate::app_state::StrataAppState;

pub(super) type SearchOutcome = Result<Vec<LocationHit>, String>;

/// Upper bound on concurrent live location-search OS threads (P2-2).
const MAX_INFLIGHT_SEARCH_THREADS: usize = 4;

struct PendingLocationSearch {
    cancel: Arc<AtomicBool>,
    receiver: Receiver<(u64, SearchOutcome)>,
}

struct LocationSearchWorker {
    generation: u64,
    pending: Option<PendingLocationSearch>,
    active_threads: Arc<AtomicUsize>,
}

impl Default for LocationSearchWorker {
    fn default() -> Self {
        Self {
            generation: 0,
            pending: None,
            active_threads: Arc::new(AtomicUsize::new(0)),
        }
    }
}

struct WorkerSlotGuard(Arc<AtomicUsize>);

impl Drop for WorkerSlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

thread_local! {
    // Kept here so `app_state.rs` stays unmodified; isolated per thread.
    static LOCATION_SEARCH: RefCell<LocationSearchWorker> =
        RefCell::new(LocationSearchWorker::default());
}

impl StrataAppState {
    pub(crate) fn start_async_location_search_with<F>(&mut self, query: &str, job: F)
    where
        F: FnOnce(Arc<AtomicBool>) -> SearchOutcome + Send + 'static,
    {
        self.ribbon.app_bar.search_results_modal.clear();
        self.ribbon.app_bar.search_error_modal = None;
        self.home_map.draw_guide_message = Some(format!("위치 검색 중: {query}"));

        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let slot_setup = LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            if let Some(prev) = worker.pending.take() {
                prev.cancel.store(true, Ordering::Relaxed);
            }
            worker.generation = worker.generation.wrapping_add(1);
            let active = Arc::clone(&worker.active_threads);
            let mut cur = active.load(Ordering::Acquire);
            loop {
                if cur >= MAX_INFLIGHT_SEARCH_THREADS {
                    return None;
                }
                match active.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => break,
                    Err(observed) => cur = observed,
                }
            }
            let next_gen = worker.generation;
            worker.pending = Some(PendingLocationSearch { cancel: Arc::clone(&cancel), receiver: rx });
            Some((next_gen, active))
        });

        let Some((gen_id, active_threads)) = slot_setup else {
            let msg = "이전 위치 검색이 종료되는 중입니다. 잠시 후 다시 시도하세요.".to_owned();
            self.home_map.draw_guide_message = Some(msg.clone());
            self.ribbon.app_bar.search_error_modal = Some(msg);
            return;
        };

        let guard = WorkerSlotGuard(active_threads);
        if std::thread::Builder::new()
            .name("location-search".to_owned())
            .spawn(move || {
                let _guard = guard;
                let outcome = job(cancel);
                let _ = tx.send((gen_id, outcome));
            })
            .is_err()
        {
            LOCATION_SEARCH.with(|slot| {
                let mut worker = slot.borrow_mut();
                if worker.generation == gen_id {
                    worker.pending = None;
                }
            });
            let msg = "위치 검색 스레드를 시작하지 못했습니다.".to_owned();
            self.home_map.draw_guide_message = Some(msg.clone());
            self.ribbon.app_bar.search_error_modal = Some(msg);
        }
    }

    /// Cancels and invalidates any in-flight location search (e.g. on survey switch, P2-2).
    pub(crate) fn cancel_location_search(&mut self) {
        LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            if let Some(prev) = worker.pending.take() {
                prev.cancel.store(true, Ordering::Relaxed);
            }
            worker.generation = worker.generation.wrapping_add(1);
        });
        self.ribbon.app_bar.search_results_modal.clear();
        self.ribbon.app_bar.search_error_modal = None;
    }

    /// Polls the background location-search channel each frame, discarding stale generations.
    pub(crate) fn poll_location_search(&mut self, ctx: &egui::Context) {
        enum PollState { Idle, Waiting, Ready(SearchOutcome), Disconnected }
        let state = LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            let Some(pending) = worker.pending.as_ref() else { return PollState::Idle; };
            match pending.receiver.try_recv() {
                Ok((reply_gen, outcome)) => {
                    let expected = worker.generation;
                    worker.pending = None;
                    if reply_gen == expected { PollState::Ready(outcome) } else { PollState::Idle }
                }
                Err(TryRecvError::Empty) => PollState::Waiting,
                Err(TryRecvError::Disconnected) => {
                    worker.pending = None;
                    PollState::Disconnected
                }
            }
        });
        match state {
            PollState::Idle => {}
            PollState::Waiting => ctx.request_repaint_after(Duration::from_millis(50)),
            PollState::Ready(outcome) => self.apply_location_search_outcome(outcome),
            PollState::Disconnected => {
                let msg = "위치 검색 작업이 예기치 않게 종료되었습니다.".to_owned();
                self.home_map.draw_guide_message = Some(msg.clone());
                self.ribbon.app_bar.search_error_modal = Some(msg);
            }
        }
    }

    fn apply_location_search_outcome(&mut self, outcome: SearchOutcome) {
        match outcome {
            Ok(hits) if hits.len() == 1 => self.zoom_to_location_hit(&hits[0]),
            Ok(hits) if hits.len() > 1 => {
                self.ribbon.app_bar.selected_hit_idx = 0;
                self.ribbon.app_bar.search_results_modal = hits;
            }
            Ok(_) => {
                self.home_map.draw_guide_message = Some("검색 결과 없음".to_owned());
                self.ribbon.app_bar.search_error_modal = Some("검색 결과 없음".to_owned());
            }
            Err(msg) if msg == "cancelled" => {}
            Err(msg) => {
                self.home_map.draw_guide_message = Some(msg.clone());
                self.ribbon.app_bar.search_error_modal = Some(msg);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn inject_disconnected_location_search_for_test(&mut self) {
        let (tx, rx) = mpsc::channel::<(u64, SearchOutcome)>();
        drop(tx);
        LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            worker.generation = worker.generation.wrapping_add(1);
            worker.pending = Some(PendingLocationSearch { cancel: Arc::new(AtomicBool::new(false)), receiver: rx });
        });
    }

    #[cfg(test)]
    pub(crate) fn is_location_search_pending(&self) -> bool {
        LOCATION_SEARCH.with(|slot| slot.borrow().pending.is_some())
    }
}
