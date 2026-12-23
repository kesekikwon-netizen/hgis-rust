//! Interactive drag-debounce for heritage badge placement (`sheet_numbers_async.rs`).
//! Offscreen `SheetScene`, PDF export, and direct unit tests use `BadgePlaceMode::Immediate`
//! so placement settles in 1 pass; interactive Legend drag/resize and active 「지도 조정」 drags
//! defer re-placement until release + `VIEW_REST_TIME` (120 ms) so badges never jump mid-drag.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui;

use super::async_worker::same_badges;
use super::{Badge, SharedBadges, SheetNumbers, SheetPaper};
use crate::app_state::StrataAppState;
use crate::basemap_tile_key::VIEW_REST_TIME;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BadgePlaceMode {
    /// Offscreen `SheetScene`, PDF export, and direct unit tests: bypass debounce immediately.
    Immediate,
    /// Interactive Drawing Studio: pause re-placement while dragging; settle 120 ms after release.
    Interactive { dragging: bool },
}

pub(super) struct PlacedDebounce {
    paper: SheetPaper,
    settled_since: Option<Instant>,
}

impl Default for SheetNumbers {
    fn default() -> Self {
        Self {
            read: Vec::new(),
            last: None,
            placed: None,
            pending_badges: None,
            queued_badges: None,
            pending_placed: None,
            queued_placed: None,
            placed_debounce: None,
            clock: Arc::new(Instant::now),
            #[cfg(test)]
            badges_spawns: 0,
            #[cfg(test)]
            placed_spawns: 0,
            #[cfg(test)]
            worker_gate: None,
        }
    }
}

impl std::fmt::Debug for SheetNumbers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SheetNumbers")
            .field("cached_files", &self.read.len())
            .field("has_last", &self.last.is_some())
            .field("busy", &self.is_busy())
            .finish()
    }
}

impl Clone for SheetNumbers {
    fn clone(&self) -> Self {
        Self {
            read: self.read.clone(),
            last: self.last.clone(),
            placed: self.placed.clone(),
            pending_badges: None,
            queued_badges: None,
            pending_placed: None,
            queued_placed: None,
            placed_debounce: None,
            clock: Arc::clone(&self.clock),
            #[cfg(test)]
            badges_spawns: 0,
            #[cfg(test)]
            placed_spawns: 0,
            #[cfg(test)]
            worker_gate: None,
        }
    }
}

impl SheetNumbers {
    pub(super) fn clear_placed_debounce(&mut self) {
        self.placed_debounce = None;
    }

    pub(super) fn should_defer_placed(
        &mut self,
        ctx: &egui::Context,
        numbered: &SharedBadges,
        paper: &SheetPaper,
        mode: BadgePlaceMode,
    ) -> bool {
        let BadgePlaceMode::Interactive { dragging } = mode else {
            self.placed_debounce = None;
            return false;
        };
        // Only debounce when we already have a cached placement for the exact same numbered badges
        // AND the name/number mode (scale crossing 1:5,000) has not switched.
        let has_matching_cached = self.placed.as_ref().is_some_and(|(known, on, _)| {
            same_badges(known, numbered) && on.names.is_some() == paper.names.is_some()
        });
        if !has_matching_cached {
            self.placed_debounce = None;
            return false;
        }
        if dragging {
            self.placed_debounce = Some(PlacedDebounce {
                paper: paper.clone(),
                settled_since: None,
            });
            return true;
        }
        let now = (self.clock)();
        match &mut self.placed_debounce {
            None => false,
            Some(state) => {
                if state.paper != *paper || state.settled_since.is_none() {
                    state.paper = paper.clone();
                    state.settled_since = Some(now);
                }
                let elapsed = now.saturating_duration_since(state.settled_since.unwrap_or(now));
                if elapsed >= VIEW_REST_TIME {
                    self.placed_debounce = None;
                    false
                } else {
                    ctx.request_repaint_after(VIEW_REST_TIME - elapsed);
                    true
                }
            }
        }
    }
}

impl StrataAppState {
    /// Placement entry point reusing already-resolved `numbered` badges with explicit `mode`.
    pub(crate) fn sheet_heritage_badges_placed_with_numbered(
        &mut self,
        ctx: &egui::Context,
        numbered: Arc<[Badge]>,
        paper: SheetPaper,
        mode: BadgePlaceMode,
    ) -> Arc<[Badge]> {
        self.sheet_numbers.poll_pending();
        if numbered.is_empty() {
            self.sheet_numbers.clear_placed_debounce();
            return numbered;
        }
        let cached_hit = self.sheet_numbers.placed.as_ref().and_then(|(known, on, placed)| {
            (same_badges(known, &numbered) && *on == paper).then(|| Arc::clone(placed))
        });
        if let Some(placed) = cached_hit {
            self.sheet_numbers.clear_placed_debounce();
            if self.sheet_numbers.pending_placed.as_ref().is_some_and(|p| {
                !(same_badges(&p.numbered, &numbered) && p.paper == paper)
            }) {
                self.sheet_numbers.queue_placed(Arc::clone(&numbered), paper, ctx.clone());
            } else {
                self.sheet_numbers.clear_queued_placed();
            }
            return placed;
        }
        if self.sheet_numbers.should_defer_placed(ctx, &numbered, &paper, mode) {
            return self
                .sheet_numbers
                .placed
                .as_ref()
                .filter(|(known, ..)| same_badges(known, &numbered))
                .map_or(numbered, |(_, _, placed)| Arc::clone(placed));
        }
        self.sheet_numbers.request_placed(ctx, numbered, paper)
    }
}
