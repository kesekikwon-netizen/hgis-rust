//! Asynchronous background worker for `sheet_numbers.rs` so GDAL site reads, numbering,
//! and badge placement never block the UI thread and share `Arc<[Badge]>` without cloning (PERF-11).
//! Concurrency is strictly bounded to one in-flight worker plus a single `queued_latest` coalescing slot.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui;
use strata_refmap::heritage_numbers::{number_sites, numbered_area, read_sites, SheetLayer};

use super::{place_badges, survey_wkts_in_work_crs, Asked, Badge, PlacedCache, ReadSiteEntry, SharedBadges, SheetNumbers, SheetPaper, Sites};
use crate::app_state::StrataAppState;
use crate::heritage_run::dataset_of_key;

type BadgeWorkResult = (Asked, Vec<ReadSiteEntry>, SharedBadges);
#[cfg(test)]
pub(super) type TestGate = Arc<dyn Fn() + Send + Sync>;

pub(super) struct PendingBadges {
    pub(super) asked: Asked,
    pub(super) rx: Receiver<BadgeWorkResult>,
}

pub(super) struct QueuedBadges {
    pub(super) asked: Asked,
    pub(super) wake: egui::Context,
}

pub(super) struct PendingPlaced {
    pub(super) numbered: SharedBadges,
    pub(super) paper: SheetPaper,
    pub(super) rx: Receiver<PlacedCache>,
}

pub(super) struct QueuedPlaced {
    pub(super) numbered: SharedBadges,
    pub(super) paper: SheetPaper,
    pub(super) wake: egui::Context,
}

pub(super) fn same_badges(a: &SharedBadges, b: &SharedBadges) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

pub(super) fn compute_badges(asked: &Asked, known_read: &[ReadSiteEntry]) -> (Vec<ReadSiteEntry>, SharedBadges) {
    let mut newly_read: Vec<ReadSiteEntry> = Vec::new();
    let mut held: Vec<(usize, u32, Sites)> = Vec::with_capacity(asked.rows.len());
    for (row, (_, file)) in asked.rows.iter().enumerate() {
        if let Some((_, epsg, sites)) = known_read.iter().chain(newly_read.iter()).find(|(known, ..)| known == file) {
            held.push((row, *epsg, Arc::clone(sites)));
        } else if let Ok((epsg, sites)) = read_sites(file) {
            let sites = Arc::new(sites);
            newly_read.push((file.clone(), epsg, Arc::clone(&sites)));
            held.push((row, epsg, sites));
        }
    }
    let mut layer_rows: Vec<usize> = Vec::with_capacity(held.len());
    let mut layers: Vec<SheetLayer<'_>> = Vec::with_capacity(held.len());
    for (row, epsg, sites) in &held {
        if let Some(dataset) = dataset_of_key(&asked.rows[*row].0) {
            layer_rows.push(*row);
            layers.push(SheetLayer { kind: dataset.name, epsg: *epsg, sites });
        }
    }
    let numbered = survey_wkts_in_work_crs(&asked.survey, asked.work_epsg)
        .ok()
        .and_then(|survey_wkts| numbered_area(&survey_wkts, asked.sheet_box).ok().flatten())
        .and_then(|area| number_sites(&layers, &area, asked.work_epsg).ok())
        .unwrap_or_default();
    let badges: Vec<Badge> = numbered
        .into_iter()
        .filter_map(|site| {
            let row = *layer_rows.get(site.layer)?;
            let (key, _) = &asked.rows[row];
            let kind = dataset_of_key(key)?;
            Some(Badge {
                layer_key: key.clone(),
                kind: kind.name,
                name: site.name,
                number: site.number,
                colour: kind.colour,
                at: site.at,
                placed: site.at,
                ground: site.pieces,
            })
        })
        .collect();
    (newly_read, Arc::from(badges))
}

impl SheetNumbers {
    pub(crate) fn is_busy(&self) -> bool {
        self.pending_badges.is_some()
            || self.queued_badges.is_some()
            || self.pending_placed.is_some()
            || self.queued_placed.is_some()
    }

    #[cfg(test)]
    pub(crate) fn set_test_gate(&mut self, gate: Option<TestGate>) {
        self.worker_gate = gate;
    }

    #[cfg(test)]
    pub(crate) fn spawn_counts(&self) -> (usize, usize) {
        (self.badges_spawns, self.placed_spawns)
    }

    fn clear_all(&mut self) {
        self.last = None;
        self.pending_badges = None;
        self.queued_badges = None;
        self.placed = None;
        self.pending_placed = None;
        self.queued_placed = None;
        self.placed_debounce = None;
    }

    pub(super) fn queue_placed(&mut self, numbered: SharedBadges, paper: SheetPaper, wake: egui::Context) {
        self.queued_placed = Some(QueuedPlaced { numbered, paper, wake });
    }

    pub(super) fn clear_queued_placed(&mut self) {
        self.queued_placed = None;
    }

    pub(super) fn request_placed(&mut self, ctx: &egui::Context, numbered: SharedBadges, paper: SheetPaper) -> SharedBadges {
        if let Some(pending) = &self.pending_placed {
            if same_badges(&pending.numbered, &numbered) && pending.paper == paper {
                self.queued_placed = None;
            } else {
                self.queued_placed = Some(QueuedPlaced { numbered: Arc::clone(&numbered), paper, wake: ctx.clone() });
            }
        } else {
            self.queued_placed = None;
            self.spawn_placed(Arc::clone(&numbered), paper, ctx.clone());
        }
        self.placed
            .as_ref()
            .filter(|(known, ..)| same_badges(known, &numbered))
            .map_or(numbered, |(_, _, placed)| Arc::clone(placed))
    }

    fn spawn_badges(&mut self, asked: Asked, wake: egui::Context) {
        self.read.retain(|(file, ..)| asked.rows.iter().any(|(_, used)| used == file));
        let known_read = self.read.clone();
        let req = asked.clone();
        let (tx, rx) = channel();
        #[cfg(test)]
        {
            self.badges_spawns += 1;
        }
        #[cfg(test)]
        let gate = self.worker_gate.clone();
        std::thread::spawn(move || {
            #[cfg(test)]
            if let Some(wait) = gate {
                wait();
            }
            let (newly_read, badges) = compute_badges(&req, &known_read);
            let _ = tx.send((req, newly_read, badges));
            wake.request_repaint();
        });
        self.pending_badges = Some(PendingBadges { asked, rx });
    }

    fn spawn_placed(&mut self, numbered: SharedBadges, paper: SheetPaper, wake: egui::Context) {
        let (tx, rx) = channel();
        let req_numbered = Arc::clone(&numbered);
        let req_paper = paper.clone();
        #[cfg(test)]
        {
            self.placed_spawns += 1;
        }
        #[cfg(test)]
        let gate = self.worker_gate.clone();
        std::thread::spawn(move || {
            #[cfg(test)]
            if let Some(wait) = gate {
                wait();
            }
            let mut placed_vec = req_numbered.to_vec();
            place_badges(&mut placed_vec, &req_paper);
            let _ = tx.send((req_numbered, req_paper, Arc::from(placed_vec)));
            wake.request_repaint();
        });
        self.pending_placed = Some(PendingPlaced { numbered, paper, rx });
    }

    pub(crate) fn poll_pending(&mut self) {
        if let Some(pending) = &self.pending_badges {
            match pending.rx.try_recv() {
                Ok((asked, newly_read, badges)) => {
                    self.pending_badges = None;
                    for (file, epsg, sites) in newly_read {
                        if !self.read.iter().any(|(known, ..)| *known == file) {
                            self.read.push((file, epsg, sites));
                        }
                    }
                    self.last = Some((asked, badges));
                }
                Err(TryRecvError::Disconnected) => self.pending_badges = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.pending_badges.is_none() {
            if let Some(queued) = self.queued_badges.take() {
                let already_done = self.last.as_ref().is_some_and(|(known, _)| *known == queued.asked);
                if !already_done {
                    self.spawn_badges(queued.asked, queued.wake);
                }
            }
        }
        if let Some(pending) = &self.pending_placed {
            match pending.rx.try_recv() {
                Ok((numbered, paper, placed)) => {
                    self.pending_placed = None;
                    self.placed = Some((numbered, paper, placed));
                }
                Err(TryRecvError::Disconnected) => self.pending_placed = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.pending_placed.is_none() {
            if let Some(queued) = self.queued_placed.take() {
                let already_done = self
                    .placed
                    .as_ref()
                    .is_some_and(|(known, on, _)| same_badges(known, &queued.numbered) && *on == queued.paper);
                if !already_done {
                    self.spawn_placed(queued.numbered, queued.paper, queued.wake);
                }
            }
        }
    }
}

impl StrataAppState {
    /// Non-blocking cache lookup for `sheet_box` (returns `None` on miss; zero UI-thread I/O).
    pub(crate) fn cached_sheet_heritage_badges(&mut self, sheet_box: [f64; 4]) -> Option<Arc<[Badge]>> {
        self.sheet_numbers.poll_pending();
        let asked = self.build_sheet_badges_asked(sheet_box)?;
        self.sheet_numbers.last.as_ref().and_then(|(k, b)| (*k == asked).then(|| Arc::clone(b)))
    }
    pub(crate) fn sheet_badges_worker_inputs(&self, sheet_box: [f64; 4]) -> Option<(super::Asked, Vec<super::ReadSiteEntry>)> {
        Some((self.build_sheet_badges_asked(sheet_box)?, self.sheet_numbers.read.clone()))
    }
    pub(crate) fn compute_badges_for_worker(asked: &super::Asked, read: &[super::ReadSiteEntry]) -> Arc<[Badge]> {
        compute_badges(asked, read).1
    }

    /// Non-blocking UI-thread badge lookup: returns shared `Arc<[Badge]>` immediately on cache hit,
    /// or coalesces background work to a single in-flight worker plus one `queued_latest` slot.
    pub(crate) fn sheet_heritage_badges_async(&mut self, ctx: &egui::Context, sheet_box: [f64; 4]) -> Arc<[Badge]> {
        self.sheet_numbers.poll_pending();
        let Some(asked) = self.build_sheet_badges_asked(sheet_box) else {
            self.sheet_numbers.clear_all();
            return Arc::from([]);
        };
        if let Some((known, badges)) = &self.sheet_numbers.last {
            if *known == asked {
                if self.sheet_numbers.pending_badges.as_ref().is_some_and(|p| p.asked != asked) {
                    self.sheet_numbers.queued_badges = Some(QueuedBadges { asked, wake: ctx.clone() });
                } else {
                    self.sheet_numbers.queued_badges = None;
                }
                return Arc::clone(badges);
            }
        }
        if let Some(pending) = &self.sheet_numbers.pending_badges {
            if pending.asked == asked {
                self.sheet_numbers.queued_badges = None;
            } else {
                self.sheet_numbers.queued_badges = Some(QueuedBadges { asked: asked.clone(), wake: ctx.clone() });
            }
        } else {
            self.sheet_numbers.queued_badges = None;
            self.sheet_numbers.spawn_badges(asked.clone(), ctx.clone());
        }
        self.sheet_numbers
            .last
            .as_ref()
            .filter(|(known, _)| known.rows == asked.rows && known.work_epsg == asked.work_epsg && known.survey == asked.survey)
            .map_or_else(|| Arc::from([]), |(_, badges)| Arc::clone(badges))
    }

    /// Non-blocking UI-thread badge placement: shares `Arc<[Badge]>` and coalesces `place_badges`
    /// to a single in-flight worker plus one `queued_latest` slot (immediate mode).
    #[cfg(test)]
    pub(crate) fn sheet_heritage_badges_placed_async(
        &mut self,
        ctx: &egui::Context,
        sheet_box: [f64; 4],
        paper: SheetPaper,
    ) -> Arc<[Badge]> {
        let numbered = self.sheet_heritage_badges_async(ctx, sheet_box);
        self.sheet_heritage_badges_placed_with_numbered(ctx, numbered, paper, super::BadgePlaceMode::Immediate)
    }
}
