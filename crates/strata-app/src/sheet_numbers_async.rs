//! Asynchronous background worker for `sheet_numbers.rs` so GDAL site reads, numbering,
//! and badge placement never block the UI thread and share `Arc<[Badge]>` without cloning (PERF-11).

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui;
use strata_refmap::heritage_numbers::{number_sites, numbered_area, read_sites, SheetLayer};

use super::{place_badges, Asked, Badge, PlacedCache, ReadSiteEntry, SharedBadges, SheetNumbers, SheetPaper, Sites};
use crate::app_state::StrataAppState;
use crate::heritage_run::dataset_of_key;

type BadgeWorkResult = (Asked, Vec<ReadSiteEntry>, SharedBadges);

pub(super) struct PendingBadges {
    pub(super) asked: Asked,
    pub(super) rx: Receiver<BadgeWorkResult>,
}

pub(super) struct PendingPlaced {
    pub(super) numbered: SharedBadges,
    pub(super) paper: SheetPaper,
    pub(super) rx: Receiver<PlacedCache>,
}

pub(super) fn compute_badges(
    asked: &Asked,
    known_read: &[ReadSiteEntry],
) -> (Vec<ReadSiteEntry>, SharedBadges) {
    let mut newly_read: Vec<ReadSiteEntry> = Vec::new();
    let mut held: Vec<(usize, u32, Sites)> = Vec::with_capacity(asked.rows.len());
    for (row, (_, file)) in asked.rows.iter().enumerate() {
        if let Some((_, epsg, sites)) = known_read
            .iter()
            .chain(newly_read.iter())
            .find(|(known, ..)| known == file)
        {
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
    let numbered = numbered_area(&asked.survey, asked.sheet_box)
        .ok()
        .flatten()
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
        self.pending_badges.is_some() || self.pending_placed.is_some()
    }

    pub(super) fn poll_pending(&mut self) {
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
    }
}

impl StrataAppState {
    /// Non-blocking UI-thread badge lookup: returns shared `Arc<[Badge]>` immediately on cache hit,
    /// or dispatches a single background worker that calls `ctx.request_repaint()` once on completion.
    pub(crate) fn sheet_heritage_badges_async(&mut self, ctx: &egui::Context, sheet_box: [f64; 4]) -> Arc<[Badge]> {
        self.sheet_numbers.poll_pending();
        let Some(asked) = self.build_sheet_badges_asked(sheet_box) else {
            self.sheet_numbers.last = None;
            self.sheet_numbers.pending_badges = None;
            self.sheet_numbers.placed = None;
            self.sheet_numbers.pending_placed = None;
            return Arc::from([]);
        };
        if let Some((known, badges)) = &self.sheet_numbers.last {
            if *known == asked {
                return Arc::clone(badges);
            }
        }
        let already_running = self
            .sheet_numbers
            .pending_badges
            .as_ref()
            .is_some_and(|p| p.asked == asked);
        if !already_running {
            self.sheet_numbers
                .read
                .retain(|(file, ..)| asked.rows.iter().any(|(_, used)| used == file));
            let known_read = self.sheet_numbers.read.clone();
            let req = asked.clone();
            let wake = ctx.clone();
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let (newly_read, badges) = compute_badges(&req, &known_read);
                let _ = tx.send((req, newly_read, badges));
                wake.request_repaint();
            });
            self.sheet_numbers.pending_badges = Some(PendingBadges { asked: asked.clone(), rx });
        }
        self.sheet_numbers
            .last
            .as_ref()
            .filter(|(known, _)| known.rows == asked.rows && known.work_epsg == asked.work_epsg)
            .map_or_else(|| Arc::from([]), |(_, badges)| Arc::clone(badges))
    }

    /// Non-blocking UI-thread badge placement: shares `Arc<[Badge]>` and offloads `place_badges`.
    pub(crate) fn sheet_heritage_badges_placed_async(
        &mut self,
        ctx: &egui::Context,
        sheet_box: [f64; 4],
        paper: SheetPaper,
    ) -> Arc<[Badge]> {
        let numbered = self.sheet_heritage_badges_async(ctx, sheet_box);
        if numbered.is_empty() {
            return numbered;
        }
        if let Some((known, on, placed)) = &self.sheet_numbers.placed {
            if (Arc::ptr_eq(known, &numbered) || *known == numbered) && *on == paper {
                return Arc::clone(placed);
            }
        }
        let already_running = self.sheet_numbers.pending_placed.as_ref().is_some_and(|p| {
            (Arc::ptr_eq(&p.numbered, &numbered) || p.numbered == numbered) && p.paper == paper
        });
        if !already_running {
            let (tx, rx) = channel();
            let req_numbered = Arc::clone(&numbered);
            let req_paper = paper.clone();
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let mut placed_vec = req_numbered.to_vec();
                place_badges(&mut placed_vec, &req_paper);
                let _ = tx.send((req_numbered, req_paper, Arc::from(placed_vec)));
                wake.request_repaint();
            });
            self.sheet_numbers.pending_placed = Some(PendingPlaced {
                numbered: Arc::clone(&numbered),
                paper,
                rx,
            });
        }
        self.sheet_numbers
            .placed
            .as_ref()
            .filter(|(known, ..)| Arc::ptr_eq(known, &numbered) || *known == numbered)
            .map_or(numbered, |(_, _, placed)| Arc::clone(placed))
    }
}
