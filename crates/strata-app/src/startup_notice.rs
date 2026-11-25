//! The startup notice — C++ `KaStartupSplash` with the 새 모양 picture (`KaSplashStrata`): a paper card with the
//! name, the status and two notice lines from its first frame, and a section that draws itself in once the
//! app is ready. It is read for five seconds (owner 2026-10-04 「첫 로딩화면을 5초로 하라」); a click never
//! closes it early, and the home screen opens when it is over.

use eframe::egui;

use crate::app_state::StrataAppState;

#[path = "startup_notice_paint.rs"]
pub(crate) mod paint;
#[path = "startup_notice_section.rs"]
mod section;
#[path = "startup_notice_rust.rs"]
mod rust_word;

/// `ReadingDurationMs` (KaStartupSplash.h:22) and `kMinMotionMs` (KaStartupSplash.cpp:37), in seconds.
const READING_SECONDS: f64 = 5.0;
const MIN_MOTION_SECONDS: f64 = 3.0;
/// The level string reaches the staff a little before the notice closes (KaStartupSplash.cpp:201-203).
const PULLED_BY: f64 = 0.92;
/// `kTimelineSeconds` (KaSplashStrata.h:21): the hairlines have faded, the 기준점 stays.
pub(crate) const TIMELINE_SECONDS: f64 = 4.8;
/// The card and the transparent margin around it, wider below for the shadow (KaStartupSplash.cpp:30-31).
const CARD: [f32; 2] = [700.0, 400.0];
const MARGIN: [f32; 3] = [16.0, 10.0, 24.0];

/// OutCubic.
pub(crate) fn ease(x: f64) -> f64 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}
/// The timeline, in seconds since the app became ready; each runs 0..1 (KaSplashStrata.cpp:215-223).
/// Boundaries are inked left to right, the lowest (index 0) first.
pub(crate) fn boundary_reveal(index: u8, seconds: f64) -> f64 {
    ease((seconds - 0.4 - 0.35 * f64::from(index)) / 0.35)
}
/// The levelling staff grows from the bedrock up.
pub(crate) fn staff_reveal(seconds: f64) -> f64 {
    ease((seconds - 0.4) / 1.4)
}
/// The pit, the ground line, the peg and Ⅰ–Ⅴ.
pub(crate) fn pit_reveal(seconds: f64) -> f64 {
    ease((seconds - 1.9) / 0.5)
}
/// Stratum Ⅲ fills with clay, left to right.
pub(crate) fn clay_reveal(seconds: f64) -> f64 {
    ease((seconds - 2.6) / 0.6)
}
/// The 기준점 lands.
pub(crate) fn marker_reveal(seconds: f64) -> f64 {
    ease((seconds - 3.2) / 0.4)
}
/// The two hairlines slide in, then fade.
pub(crate) fn cross_visibility(seconds: f64) -> f64 {
    if seconds < 3.2 { 0.0 } else { 1.0 - ease((seconds - 3.6) / 1.2) }
}

/// One frame of the card (`KaSplashStrata::Frame`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CardFrame {
    /// Seconds of the timeline; 0 while the app is still starting.
    pub(crate) seconds: f64,
    /// 0..1: how far the level string is pulled.
    pub(crate) progress: f64,
    pub(crate) status: &'static str,
    pub(crate) version: &'static str,
    /// Seconds since the card appeared, for the swing of 「rust」; `None` without motion.
    pub(crate) clock: Option<f64>,
}

/// The notice while it shows. Times are seconds since it appeared.
#[derive(Debug, Clone)]
pub(crate) struct StartupNotice {
    reduced_motion: bool,
    /// The time of the first frame, on the clock of the window.
    appeared: Option<f64>,
    ready_at: Option<f64>,
}

impl StartupNotice {
    pub(crate) fn new(reduced_motion: bool) -> Self {
        Self { reduced_motion, appeared: None, ready_at: None }
    }

    /// `markReady`: the app is ready, `now` seconds after the notice appeared.
    pub(crate) fn mark_ready(&mut self, now: f64) {
        self.ready_at.get_or_insert(now);
    }

    /// When the notice closes (`m_doneAtMs`): after the reading time, or later so that the section gets its
    /// three seconds to draw (owner 2026-10-04 「모션그래픽이 안나와」).
    fn done_at(&self) -> Option<f64> {
        let ready = self.ready_at?;
        Some(if self.reduced_motion { READING_SECONDS } else { READING_SECONDS.max(ready + MIN_MOTION_SECONDS) })
    }

    pub(crate) fn progress(&self, now: f64) -> f64 {
        self.done_at().map_or(0.0, |done| (now / (done * PULLED_BY)).min(1.0))
    }

    /// Seconds of the timeline: it is stretched or squeezed to end where the string arrives (`:249-250`).
    pub(crate) fn seconds(&self, now: f64) -> f64 {
        let (Some(ready), Some(done)) = (self.ready_at, self.done_at()) else { return 0.0 };
        (now - ready).max(0.0) * TIMELINE_SECONDS / ((done - ready) * PULLED_BY).max(1.0)
    }

    pub(crate) fn status(&self, now: f64) -> &'static str {
        match self.ready_at {
            None => "앱을 준비하고 있습니다",
            Some(_) if self.progress(now) >= 1.0 => "준비 완료",
            Some(_) => "잠시 후 홈 화면이 열립니다",
        }
    }

    pub(crate) fn done(&self, now: f64) -> bool {
        self.done_at().is_some_and(|done| now >= done)
    }

    /// What to paint now. Reduced motion: the finished picture at once.
    fn frame(&self, now: f64) -> CardFrame {
        let (seconds, progress) = if self.reduced_motion { (10.0, 1.0) } else { (self.seconds(now), self.progress(now)) };
        let clock = (!self.reduced_motion).then_some(now);
        CardFrame { seconds, progress, status: self.status(now), version: env!("CARGO_PKG_VERSION"), clock }
    }
}

/// Windows 「애니메이션 효과 표시」 is not read yet; `KA_HGIS_REDUCED_MOTION=1` asks for the still picture.
pub(crate) fn reduced_motion_requested() -> bool {
    std::env::var("KA_HGIS_REDUCED_MOTION").is_ok_and(|value| value == "1")
}

/// The first window of the app: always an opaque, decorated main window so Windows never
/// creates a transparent OpenGL swapchain or enables `DwmEnableBlurBehindWindow` for the
/// lifetime of the app (`eframe-0.31.1/src/native/glow_integration.rs:939`,
/// `winit-0.30.13/src/platform_impl/windows/window.rs:1232`).
/// When `notice` is true, the 5-second strata card paints centered on the opaque backdrop and
/// transitions straight to the home screen without mutating window styles.
pub(crate) fn first_window(_notice: bool, main_window: egui::ViewportBuilder) -> (egui::ViewportBuilder, bool) {
    (main_window.with_transparent(false), false)
}

/// Centers the 700 x 400 notice card inside `window`, scaling down evenly on small windows
/// (`target/cpp-ref/src/app/KaStartupSplash.cpp:120-127`).
pub(crate) fn centered_card_rect(window: egui::Rect) -> egui::Rect {
    let total_w = CARD[0] + 2.0 * MARGIN[0];
    let total_h = CARD[1] + MARGIN[1] + MARGIN[2];
    let scale = 1.0_f32
        .min((window.width() - 24.0).max(200.0) / total_w)
        .min((window.height() - 24.0).max(120.0) / total_h);
    let size = egui::vec2(CARD[0] * scale, CARD[1] * scale);
    egui::Rect::from_center_size(window.center(), size)
}

impl StrataAppState {
    /// Paints the notice in place of the app while it is read. `false` once it is over.
    pub(crate) fn show_startup_notice(&mut self, ctx: &egui::Context) -> bool {
        let Some(notice) = self.startup_notice.as_mut() else { return false };
        let clock = ctx.input(|i| i.time);
        let now = clock - *notice.appeared.get_or_insert(clock);
        // The Rust app has nothing to load before its first frame: it is ready when the notice appears.
        notice.mark_ready(now);
        if notice.done(now) {
            self.startup_notice = None;
            ctx.set_fonts(crate::gui_theme_fonts::font_definitions());
            return false;
        }
        let frame = notice.frame(now);
        let backdrop = ctx.style().visuals.panel_fill;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(backdrop)).show(ctx, |ui| {
            let card = centered_card_rect(ui.max_rect());
            paint::paint_card(ui.painter(), card, paint::icon(ctx).as_ref(), &frame);
        });
        // Match C++ `KaStartupSplash.cpp:110` 16 ms animation timer; reduced motion wakes at completion.
        let delay = if notice.reduced_motion {
            let left = notice.done_at().map_or(0.1, |done| (done - now).max(0.05));
            std::time::Duration::from_secs_f64(left)
        } else {
            std::time::Duration::from_millis(16)
        };
        ctx.request_repaint_after(delay);
        true
    }
}

#[cfg(test)]
#[path = "startup_notice_tests.rs"]
mod tests;
