//! Background worker channel, cancellation, and concurrency cap for location search (PERF-02 / P2-2).
//! Routes top-bar searches to modal dialogs and `지역` popup searches to inline popup feedback.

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
    from_region_popup: bool,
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
    /// Launches an async top-bar location search (modal routing; preserves existing test signature).
    #[cfg(test)]
    pub(crate) fn start_async_location_search_with<F>(&mut self, query: &str, job: F)
    where
        F: FnOnce(Arc<AtomicBool>) -> SearchOutcome + Send + 'static,
    {
        self.start_async_location_search_routed(query, false, job);
    }

    /// Launches an async location search routed either to top-bar modals (`from_region_popup = false`)
    /// or inline inside the `지역` popup (`from_region_popup = true`).
    pub(crate) fn start_async_location_search_routed<F>(
        &mut self,
        query: &str,
        from_region_popup: bool,
        job: F,
    ) where
        F: FnOnce(Arc<AtomicBool>) -> SearchOutcome + Send + 'static,
    {
        if from_region_popup {
            self.ribbon.app_bar.region_inline_hits.clear();
            self.ribbon.app_bar.region_search_status = Some(Ok(format!("검색 중: {query}")));
        } else {
            self.ribbon.app_bar.search_results_modal.clear();
            self.ribbon.app_bar.search_error_modal = None;
        }
        self.home_map.draw_guide_message = Some(format!("위치 검색 중: {query}"));

        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let mut superseded_popup = false;
        let slot_setup = LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            if let Some(prev) = worker.pending.take() {
                superseded_popup = prev.from_region_popup;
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
            worker.pending = Some(PendingLocationSearch {
                cancel: Arc::clone(&cancel),
                receiver: rx,
                from_region_popup,
            });
            Some((next_gen, active))
        });

        if superseded_popup && !from_region_popup {
            self.ribbon.app_bar.region_search_status = None;
            self.ribbon.app_bar.region_inline_hits.clear();
        }
        let Some((gen_id, active_threads)) = slot_setup else {
            let msg = "이전 위치 검색이 종료되는 중입니다. 잠시 후 다시 시도하세요.".to_owned();
            self.record_location_search_error(from_region_popup, msg);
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
            self.record_location_search_error(from_region_popup, msg);
        }
    }

    fn record_location_search_error(&mut self, from_region_popup: bool, msg: String) {
        self.home_map.draw_guide_message = Some(msg.clone());
        if from_region_popup {
            self.ribbon.app_bar.region_search_status = Some(Err(msg));
        } else {
            self.ribbon.app_bar.search_error_modal = Some(msg);
        }
    }

    /// Cancels only an in-flight search started from the `지역` popup (called on Esc / 닫기).
    pub(crate) fn cancel_popup_location_search(&mut self) {
        LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            if worker.pending.as_ref().is_some_and(|p| p.from_region_popup) {
                if let Some(prev) = worker.pending.take() {
                    prev.cancel.store(true, Ordering::Relaxed);
                }
                worker.generation = worker.generation.wrapping_add(1);
            }
        });
        self.ribbon.app_bar.region_search_status = None;
        self.ribbon.app_bar.region_inline_hits.clear();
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
        self.ribbon.app_bar.region_search_status = None;
        self.ribbon.app_bar.region_inline_hits.clear();
    }

    /// Polls the background location-search channel each frame, discarding stale generations.
    pub(crate) fn poll_location_search(&mut self, ctx: &egui::Context) {
        enum PollState {
            Idle,
            Waiting,
            Ready(bool, SearchOutcome),
            Disconnected(bool),
        }
        let state = LOCATION_SEARCH.with(|slot| {
            let mut worker = slot.borrow_mut();
            let Some(pending) = worker.pending.as_ref() else { return PollState::Idle; };
            let from_popup = pending.from_region_popup;
            match pending.receiver.try_recv() {
                Ok((reply_gen, outcome)) => {
                    let expected = worker.generation;
                    worker.pending = None;
                    if reply_gen == expected {
                        PollState::Ready(from_popup, outcome)
                    } else {
                        PollState::Idle
                    }
                }
                Err(TryRecvError::Empty) => PollState::Waiting,
                Err(TryRecvError::Disconnected) => {
                    worker.pending = None;
                    PollState::Disconnected(from_popup)
                }
            }
        });
        match state {
            PollState::Idle => {}
            PollState::Waiting => ctx.request_repaint_after(Duration::from_millis(50)),
            PollState::Ready(from_popup, outcome) => {
                self.apply_location_search_outcome(from_popup, outcome);
            }
            PollState::Disconnected(from_popup) => {
                let msg = "위치 검색 작업이 예기치 않게 종료되었습니다.".to_owned();
                self.record_location_search_error(from_popup, msg);
            }
        }
    }

    fn apply_location_search_outcome(&mut self, from_region_popup: bool, outcome: SearchOutcome) {
        match outcome {
            Ok(hits) if hits.len() == 1 => {
                self.zoom_to_location_hit(&hits[0]);
                if from_region_popup {
                    self.ribbon.app_bar.region_search_status = None;
                    self.ribbon.app_bar.region_inline_hits.clear();
                    self.ribbon.app_bar.region_popup_open = false;
                    self.ribbon.app_bar.address_popup_open = false;
                }
            }
            Ok(hits) if hits.len() > 1 => {
                if from_region_popup {
                    self.ribbon.app_bar.region_search_status = None;
                    self.ribbon.app_bar.region_inline_hits = hits;
                } else {
                    self.ribbon.app_bar.selected_hit_idx = 0;
                    self.ribbon.app_bar.search_results_modal = hits;
                }
            }
            Ok(_) => {
                let msg = if from_region_popup {
                    "일치하는 지번을 찾지 못했습니다."
                } else {
                    "검색 결과 없음"
                };
                self.record_location_search_error(from_region_popup, msg.to_owned());
            }
            Err(msg) if msg == "cancelled" => {
                if from_region_popup {
                    self.ribbon.app_bar.region_search_status = None;
                }
            }
            Err(msg) => {
                self.record_location_search_error(from_region_popup, msg);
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
            worker.pending = Some(PendingLocationSearch {
                cancel: Arc::new(AtomicBool::new(false)),
                receiver: rx,
                from_region_popup: false,
            });
        });
    }

    #[cfg(test)]
    pub(crate) fn is_location_search_pending(&self) -> bool {
        LOCATION_SEARCH.with(|slot| slot.borrow().pending.is_some())
    }
}
