//! 정합(맞추기) 세션 상태 — C++ `MainWindow::m_alignTool` + `m_alignApplied` 1:1.
use eframe::egui::{self, Pos2, Rect, Vec2};

/// C++ `GeorefService::Pair` — 왼쪽(도면/그림) 좌표와 오른쪽(지도) 좌표 한 쌍.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AlignPair {
    pub src: [f64; 2],
    pub map: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AlignUiRef<'a> {
    pub(crate) source_rect: Option<Rect>,
    pub(crate) map_rect: Option<Rect>,
    pub(crate) selected: Option<usize>,
    pub(crate) drag: Option<(bool, usize)>,
    pub(crate) snap: &'a super::align_snap::Resolver,
    pub(crate) target_cursor: Option<Pos2>,
    pub(crate) busy: bool,
}

pub(crate) enum SourceViewMut<'a> {
    Raster(&'a mut crate::app_state::picture_layers::pixels::PixelView),
    Vector(&'a mut super::align_source_pane::VectorView),
}

impl SourceViewMut<'_> {
    pub(crate) fn screen(&self, rect: Rect, pt: [f64; 2]) -> Pos2 {
        match self {
            Self::Raster(v) => v.screen(rect, pt),
            Self::Vector(v) => v.screen(rect, pt),
        }
    }
    pub(crate) fn to_source(&self, rect: Rect, at: Pos2) -> [f64; 2] {
        match self {
            Self::Raster(v) => v.pixel(rect, at),
            Self::Vector(v) => v.world(rect, at),
        }
    }
    pub(crate) fn zoom_at(&mut self, rect: Rect, at: Pos2, wheel: f32) {
        let before = self.to_source(rect, at);
        let factor = 1.15_f64.powf(f64::from(wheel) / 50.0);
        match self {
            Self::Raster(v) => v.zoom = (v.zoom * factor).clamp(0.05, 1000.0),
            Self::Vector(v) => v.zoom = (v.zoom * factor).clamp(0.05, 1000.0),
        }
        let after = self.to_source(rect, at);
        let centre = match self {
            Self::Raster(v) => &mut v.centre,
            Self::Vector(v) => &mut v.centre,
        };
        centre[0] += before[0] - after[0];
        centre[1] += before[1] - after[1];
    }
    pub(crate) fn pan_by(&mut self, rect: Rect, delta: Vec2) {
        match self {
            Self::Raster(v) => {
                let scale = v.scale(rect);
                v.centre[0] -= f64::from(delta.x) / scale;
                v.centre[1] -= f64::from(delta.y) / scale;
            }
            Self::Vector(v) => {
                // Cartesian Y-up: dragging screen downward (+delta.y) moves view centre upward (+Y).
                let scale = v.scale(rect);
                v.centre[0] -= f64::from(delta.x) / scale;
                v.centre[1] += f64::from(delta.y) / scale;
            }
        }
    }
    pub(crate) fn is_ready(&self) -> bool {
        match self {
            Self::Raster(_) => true,
            Self::Vector(v) => v.is_ready(),
        }
    }
    pub(crate) fn paint(&mut self, ctx: &egui::Context, p: &egui::Painter, rect: Rect) -> Option<String> {
        match self {
            Self::Raster(v) => {
                let prev = v.error.clone();
                v.paint(ctx, p, rect);
                (v.error != prev).then(|| v.error.clone()).flatten()
            }
            Self::Vector(v) => {
                v.paint(ctx, p, rect);
                v.take_unreported_error()
            }
        }
    }
}

pub(crate) struct AlignUiMut<'a> {
    pub(crate) source_rect: &'a mut Option<Rect>,
    pub(crate) map_rect: &'a mut Option<Rect>,
    pub(crate) selected: &'a mut Option<usize>,
    pub(crate) drag: &'a mut Option<(bool, usize)>,
    pub(crate) snap: &'a mut super::align_snap::Resolver,
    pub(crate) target_cursor: &'a mut Option<Pos2>,
    pub(crate) busy: bool,
    pub(crate) view: SourceViewMut<'a>,
}

/// Disjoint borrow helper so callers can mutate session UI while reading `align.pairs`.
pub(crate) fn active_ui_mut<'a>(
    raster: &'a mut Option<raster::RasterSession>,
    vector: &'a mut Option<vector::VectorSession>,
) -> Option<AlignUiMut<'a>> {
    if let Some(s) = raster.as_mut() {
        return Some(AlignUiMut {
            source_rect: &mut s.source_rect,
            map_rect: &mut s.map_rect,
            selected: &mut s.selected,
            drag: &mut s.drag,
            snap: &mut s.snap,
            target_cursor: &mut s.target_cursor,
            busy: s.task.0.is_some(),
            view: SourceViewMut::Raster(&mut s.view),
        });
    }
    vector.as_mut().map(|s| AlignUiMut {
        source_rect: &mut s.source_rect,
        map_rect: &mut s.map_rect,
        selected: &mut s.selected,
        drag: &mut s.drag,
        snap: &mut s.snap,
        target_cursor: &mut s.target_cursor,
        busy: s.task.0.is_some(),
        view: SourceViewMut::Vector(&mut s.view),
    })
}

/// C++ `MainWindow::m_alignTool` + `m_alignApplied` — 정합 세션 상태 1:1.
#[derive(Debug, Clone, Default)]
pub struct AlignSessionState {
    pub(crate) pending_view: Option<(u32, [f64; 4])>,
    pub(crate) picker: super::align_picker::PickerSlot,
    pub(crate) raster: Option<raster::RasterSession>,
    pub(crate) vector: Option<vector::VectorSession>,
    pub(crate) retired_previews: Vec<std::path::PathBuf>,
    /// 맞출 도면 이름. `None` 이면 C++ `statusText()` 첫 줄(`맞출 도면을 고르세요`).
    pub target_layer: Option<String>,
    pub pairs: Vec<AlignPair>,
    /// C++ `m_haveFrom` — 왼쪽 점만 찍고 오른쪽 점을 기다리는 중
    pub pending_source: Option<[f64; 2]>,
    /// C++ `m_alignApplied` — 「이동」을 이미 눌렀다
    pub applied: bool,
    pub transform: Option<strata_geo::align_fit::AlignAffine>,
    /// 「맞추기 저장」이 실제로 쓴 파일 (C++ `saveAligned` 의 `path`)
    pub saved_path: Option<String>,
}

impl AlignSessionState {
    /// Raster pixels grow downwards (`true`); cartesian CAD/vector coordinates grow upwards (`false`).
    /// target/cpp-ref/src/core/GeorefService.cpp:54-56, KaAlignMapTool.cpp:350.
    pub(crate) fn source_y_down(&self) -> bool {
        self.vector.is_none()
    }
    pub(crate) fn is_active(&self) -> bool {
        self.raster.is_some() || self.vector.is_some()
    }
    pub(crate) fn ui_ref(&self) -> Option<AlignUiRef<'_>> {
        if let Some(s) = &self.raster {
            return Some(AlignUiRef {
                source_rect: s.source_rect,
                map_rect: s.map_rect,
                selected: s.selected,
                drag: s.drag,
                snap: &s.snap,
                target_cursor: s.target_cursor,
                busy: s.task.0.is_some(),
            });
        }
        self.vector.as_ref().map(|s| AlignUiRef {
            source_rect: s.source_rect,
            map_rect: s.map_rect,
            selected: s.selected,
            drag: s.drag,
            snap: &s.snap,
            target_cursor: s.target_cursor,
            busy: s.task.0.is_some(),
        })
    }
    pub(crate) fn source_screen(&self, rect: Rect, pt: [f64; 2]) -> Option<Pos2> {
        if let Some(s) = &self.raster {
            return Some(s.view.screen(rect, pt));
        }
        self.vector.as_ref().map(|s| s.view.screen(rect, pt))
    }
    pub(crate) fn cancel_target_action(&mut self) {
        // Cancel transient input only; keep source data, completed pairs and original files.
        // target/cpp-ref/src/app/KaAlignMapTool.cpp:538-576.
        if let Some(session) = &mut self.raster {
            session.snap.cancel();
            session.drag = None;
            session.target_cursor = None;
        }
        if let Some(session) = &mut self.vector {
            session.snap.cancel();
            session.drag = None;
            session.target_cursor = None;
        }
    }
    pub(crate) fn set_source(&mut self, xy: [f64; 2]) {
        self.cancel_target_action();
        self.pending_source = Some(xy);
    }
    pub(crate) fn accept_map(&mut self, xy: [f64; 2]) -> bool {
        let Some(src) = self.pending_source.take() else { return false };
        self.pairs.push(AlignPair { src, map: xy });
        self.invalidate();
        true
    }
    pub(crate) fn move_pair(&mut self, index: usize, source: bool, xy: [f64; 2]) {
        if let Some(pair) = self.pairs.get_mut(index) {
            if source {
                pair.src = xy;
            } else {
                pair.map = xy;
            }
            self.invalidate();
        }
    }
    pub(crate) fn remove_pair_at(&mut self, index: usize) -> bool {
        if index >= self.pairs.len() {
            return false;
        }
        self.pairs.remove(index);
        self.pending_source = None;
        self.invalidate();
        true
    }
    fn invalidate(&mut self) {
        self.cancel_target_action();
        self.applied = false;
        self.transform = None;
    }
    /// C++ `KaAlignMapTool::statusText()` — `KaAlignMapTool.cpp:453-462`
    #[must_use]
    pub fn status_text(&self) -> String {
        if self.target_layer.is_none() {
            return "맞출 도면을 고르세요".to_owned();
        }
        if self.pending_source.is_some() {
            return "오른쪽 지도에서 같은 모서리를 찍으세요".to_owned();
        }
        if self.pairs.is_empty() {
            return "왼쪽 도면 모서리 → 오른쪽 지적 모서리".to_owned();
        }
        format!("왼쪽 → 오른쪽 · {}점{}", self.pairs.len(), self.quality_summary())
    }

    pub(crate) fn report(&self) -> strata_geo::align_fit::AlignReport {
        let pairs: Vec<_> = self.pairs.iter().map(|p| strata_geo::align_fit::AlignPair { src: p.src, map: p.map }).collect();
        strata_geo::align_fit::assess(&pairs, self.source_y_down())
    }

    fn quality_summary(&self) -> String {
        strata_geo::align_fit::summary(&self.report())
    }

    /// C++ `KaAlignMapTool::removeLastPair()` — `KaAlignMapTool.cpp:319-329`.
    pub fn remove_last_pair(&mut self) -> bool {
        self.cancel_target_action();
        if self.pending_source.take().is_some() {
            return true;
        }
        let removed = self.pairs.pop().is_some();
        if removed {
            self.invalidate();
        }
        removed
    }

    /// C++ `KaAlignMapTool::endSession()` — `KaAlignMapTool.cpp:177-198`
    pub fn end_session(&mut self) {
        self.pairs.clear();
        self.pending_source = None;
        self.applied = false;
        self.transform = None;
        self.target_layer = None;
        self.saved_path = None;
        self.raster = None;
        self.vector = None;
        self.picker.0 = None;
        self.pending_view = None;
    }
}

#[cfg(test)]
#[path = "align_session_tests.rs"]
mod tests;

#[path = "align_raster_task.rs"]
pub(crate) mod raster;

#[path = "align_vector_task.rs"]
pub(crate) mod vector;
