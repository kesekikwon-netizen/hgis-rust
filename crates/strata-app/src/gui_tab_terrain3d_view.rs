//! Interactive Terrain 3D right viewport, session state, and async worker orchestration
//! (`target/cpp-ref/src/app/KaTerrain3dView.cpp:11-90`, `KaTerrain3dStudio.cpp:151-175`,
//! `target/cpp-ref/src/core/Terrain3dService.cpp:237-242`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, ColorImage, CursorIcon, Event, MouseWheelUnit, PointerButton, Pos2, Rect, TextureOptions, Vec2};
use strata_terrain3d::terrain3d_camera::OrbitCamera3D;
use strata_terrain3d::terrain3d_render::render_real_terrain3d;
use strata_types::crs::WorkCrs;

use super::gui_tab_terrain3d_export::export_rendered_to_path;
use super::gui_tab_terrain3d_render::{build_scene_sync, LoadedDemScene, SceneBuildRequest};
use crate::app_state::user_error::FieldError;
use crate::app_state::StrataAppState;

const MAX_INTERACTIVE_SIDE: u32 = 1280;

/// Cache key `(scene_gen, [yaw, pitch, zoom, z_exag] bits, [w, h])` for rendered 3D viewport textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RenderKey(pub(crate) u64, pub(crate) [u32; 4], pub(crate) [u32; 2]);

#[derive(Clone, Copy)]
enum JobKind { Build, Render(RenderKey), Export }

enum JobResult {
    Built { scene: Arc<LoadedDemScene>, rgba: Vec<u8>, size: [u32; 2], key: RenderKey },
    BuildErr(String),
    Rendered { rgba: Vec<u8>, size: [u32; 2], key: RenderKey },
    Exported { is_sheet: bool, res: Result<PathBuf, String> },
}

struct ActiveJob { kind: JobKind, cancel: Arc<AtomicBool>, started_survey: Option<PathBuf>, started_crs: WorkCrs, rx: Receiver<JobResult> }
struct RenderReq { cam: OrbitCamera3D, size: [u32; 2], key: RenderKey }

/// Runtime Terrain 3D session state stored in `HomeMapTabState`.
pub(crate) struct Terrain3dSessionState {
    pub(crate) scene: Option<Arc<LoadedDemScene>>,
    pub(crate) scene_gen: u64,
    pub(crate) camera: OrbitCamera3D,
    pub(crate) status: String,
    pub(crate) last_auto_key: Option<String>,
    pub(crate) rendered_key: Option<RenderKey>,
    pub(crate) texture: Option<egui::TextureHandle>,
    pub(crate) dragging: bool,
    pub(crate) z_dragging: bool,
    pub(crate) last_view_size: [u32; 2],
    pub(crate) allow_tile_cache: bool,
    scene_survey: Option<PathBuf>,
    scene_crs: WorkCrs,
    active_job: Option<ActiveJob>,
    pending_build: Option<SceneBuildRequest>,
    pending_render: Option<RenderReq>,
    #[cfg(test)] pub(crate) save_overrides: [Option<PathBuf>; 2],
}

impl Default for Terrain3dSessionState {
    fn default() -> Self {
        Self {
            scene: None, scene_gen: 0, camera: OrbitCamera3D::default(), status: String::new(),
            last_auto_key: None, rendered_key: None, texture: None, dragging: false, z_dragging: false,
            last_view_size: [800, 600], allow_tile_cache: true, scene_survey: None, scene_crs: WorkCrs::Epsg5187,
            active_job: None, pending_build: None, pending_render: None,
            #[cfg(test)] save_overrides: [None, None],
        }
    }
}

impl std::fmt::Debug for Terrain3dSessionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terrain3dSessionState").field("has_scene", &self.scene.is_some()).field("camera", &self.camera).field("status", &self.status).finish_non_exhaustive()
    }
}

impl Clone for Terrain3dSessionState {
    fn clone(&self) -> Self {
        Self {
            scene: self.scene.clone(), scene_gen: self.scene_gen, camera: self.camera, status: self.status.clone(),
            last_auto_key: self.last_auto_key.clone(), last_view_size: self.last_view_size,
            allow_tile_cache: self.allow_tile_cache, scene_survey: self.scene_survey.clone(), scene_crs: self.scene_crs,
            #[cfg(test)] save_overrides: self.save_overrides.clone(),
            ..Self::default()
        }
    }
}

impl Terrain3dSessionState {
    #[must_use] pub(crate) fn has_scene(&self) -> bool { self.scene.is_some() }
    #[must_use] pub(crate) fn is_building(&self) -> bool { matches!(self.active_job.as_ref().map(|j| j.kind), Some(JobKind::Build)) || self.pending_build.is_some() }
    #[must_use] pub(crate) fn is_exporting(&self) -> bool { matches!(self.active_job.as_ref().map(|j| j.kind), Some(JobKind::Export)) }
    #[cfg(test)] #[must_use] pub(crate) fn is_busy(&self) -> bool { self.active_job.is_some() || self.pending_build.is_some() || self.pending_render.is_some() }

    /// Cancels any active worker thread and clears scene, texture, and status on survey reset.
    pub(crate) fn reset(&mut self) {
        if let Some(job) = self.active_job.take() { job.cancel.store(true, Ordering::Release); }
        let allow_tile_cache = self.allow_tile_cache;
        *self = Self { allow_tile_cache, ..Self::default() };
    }

    fn key_for(scene_gen: u64, cam: OrbitCamera3D, w: u32, h: u32) -> RenderKey {
        RenderKey(scene_gen, [cam.yaw_deg.to_bits(), cam.pitch_deg.to_bits(), cam.zoom.to_bits(), cam.z_exaggeration.to_bits()], [w, h])
    }

    fn spawn_job(&mut self, ctx: &egui::Context, kind: JobKind, survey: Option<PathBuf>, crs: WorkCrs, work: impl FnOnce(&AtomicBool) -> JobResult + Send + 'static) {
        let cancel = Arc::new(AtomicBool::new(false));
        let (cancel_bg, wake) = (Arc::clone(&cancel), ctx.clone());
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("terrain3d-worker".to_owned()).spawn(move || {
            let _ = tx.send(work(&cancel_bg));
            wake.request_repaint();
        });
        self.active_job = Some(ActiveJob { kind, cancel, started_survey: survey, started_crs: crs, rx });
    }

    pub(crate) fn enqueue_build(&mut self, ctx: &egui::Context, survey: Option<PathBuf>, crs: WorkCrs, req: SceneBuildRequest, z_exag: f32) {
        self.status = "지금 지도 화면을 고해상 입체로 만드는 중…".to_owned();
        self.pending_render = None;
        if let Some(job) = &self.active_job {
            job.cancel.store(true, Ordering::Release);
            self.pending_build = Some(req);
            return;
        }
        self.spawn_build(ctx, survey, crs, req, z_exag);
    }

    fn spawn_build(&mut self, ctx: &egui::Context, survey: Option<PathBuf>, crs: WorkCrs, req: SceneBuildRequest, z_exag: f32) {
        let mut cam = self.camera;
        cam.set_vertical_exaggeration(z_exag);
        let size = self.last_view_size;
        let key = Self::key_for(self.scene_gen.wrapping_add(1), cam, size[0], size[1]);
        self.spawn_job(ctx, JobKind::Build, survey, crs, move |cancel| match build_scene_sync(&req, cancel) {
            Ok(scene) => JobResult::Built { rgba: render_real_terrain3d(&scene.surface_input(), &cam, size[0], size[1]), scene: Arc::new(scene), size, key },
            Err(err) => JobResult::BuildErr(err),
        });
    }

    fn enqueue_render(&mut self, ctx: &egui::Context, survey: Option<PathBuf>, crs: WorkCrs, req: RenderReq) {
        if self.rendered_key == Some(req.key) || matches!(self.active_job.as_ref().map(|j| j.kind), Some(JobKind::Render(k)) if k == req.key) {
            return;
        }
        if self.active_job.is_some() { self.pending_render = Some(req); } else { self.spawn_render(ctx, survey, crs, req); }
    }

    fn spawn_render(&mut self, ctx: &egui::Context, survey: Option<PathBuf>, crs: WorkCrs, req: RenderReq) {
        let Some(scene) = self.scene.clone() else { return };
        let key = req.key;
        self.spawn_job(ctx, JobKind::Render(key), survey, crs, move |_| {
            JobResult::Rendered { rgba: render_real_terrain3d(&scene.surface_input(), &req.cam, req.size[0], req.size[1]), size: req.size, key }
        });
    }

    pub(crate) fn start_export(&mut self, ctx: &egui::Context, survey: Option<PathBuf>, crs: WorkCrs, dest: PathBuf, is_sheet: bool, z_exag: f32) -> bool {
        let Some(scene) = self.scene.clone() else { return false };
        if self.is_building() || self.is_exporting() { return false; }
        if let Some(job) = self.active_job.take() { job.cancel.store(true, Ordering::Release); }
        let mut cam = self.camera;
        cam.set_vertical_exaggeration(z_exag);
        self.status = if is_sheet { "입체지형 도면을 저장하는 중…".to_owned() } else { "입체지형 이미지를 저장하는 중…".to_owned() };
        self.spawn_job(ctx, JobKind::Export, survey, crs, move |cancel| {
            JobResult::Exported { is_sheet, res: export_rendered_to_path(&scene, &cam, &dest, is_sheet, cancel) }
        });
        true
    }

    fn upload_texture(&mut self, ctx: &egui::Context, rgba: &[u8], w: u32, h: u32, key: RenderKey) {
        if rgba.len() != (w as usize).saturating_mul(h as usize).saturating_mul(4) || w == 0 || h == 0 { return; }
        let img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba);
        if let Some(tex) = &mut self.texture { tex.set(img, TextureOptions::LINEAR); }
        else { self.texture = Some(ctx.load_texture("ka_terrain3d_view", img, TextureOptions::LINEAR)); }
        self.rendered_key = Some(key);
    }
}

fn read_wheel_notches(ctx: &egui::Context) -> f32 {
    let line_speed = ctx.options(|o| o.input_options.line_scroll_speed).max(1.0);
    ctx.input(|i| {
        let page_h = i.content_rect().height().max(1.0);
        i.events.iter().filter_map(|ev| match ev {
            Event::MouseWheel { unit: MouseWheelUnit::Line, delta, .. } => Some(delta.y),
            Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. } => Some(delta.y / line_speed),
            Event::MouseWheel { unit: MouseWheelUnit::Page, delta, .. } => Some(delta.y * page_h / line_speed),
            _ => None,
        }).sum()
    })
}

fn capped_view_size(size: Vec2) -> [u32; 2] {
    let (w, h) = (f64::from(size.x).max(64.0), f64::from(size.y).max(64.0));
    let s = (f64::from(MAX_INTERACTIVE_SIDE) / w.max(h)).min(1.0);
    [(w * s).round().clamp(64.0, f64::from(MAX_INTERACTIVE_SIDE)) as u32, (h * s).round().clamp(64.0, f64::from(MAX_INTERACTIVE_SIDE)) as u32]
}

impl StrataAppState {
    /// Polls the background Terrain 3D worker and flushes any coalesced build/render request.
    pub(crate) fn poll_terrain3d(&mut self, ctx: &egui::Context) {
        let (survey, crs) = (self.survey_path.clone(), self.work_crs);
        if self.home_map.terrain3d.scene.is_some()
            && (self.home_map.terrain3d.scene_survey != survey || self.home_map.terrain3d.scene_crs != crs)
        {
            self.home_map.terrain3d.reset();
        }
        if self.home_map.terrain3d.active_job.as_ref().is_some_and(|j| j.started_survey != survey || j.started_crs != crs) {
            if let Some(job) = self.home_map.terrain3d.active_job.take() { job.cancel.store(true, Ordering::Release); }
            (self.home_map.terrain3d.pending_build, self.home_map.terrain3d.pending_render) = (None, None);
        }
        let outcome = if let Some(job) = &self.home_map.terrain3d.active_job {
            match job.rx.try_recv() {
                Ok(res) => Some((res, job.cancel.load(Ordering::Acquire))),
                Err(TryRecvError::Empty) => { ctx.request_repaint_after(Duration::from_millis(30)); None }
                Err(TryRecvError::Disconnected) => { self.home_map.terrain3d.active_job = None; None }
            }
        } else { None };
        if let Some((res, canceled)) = outcome {
            self.home_map.terrain3d.active_job = None;
            if !canceled { self.apply_terrain3d_result(ctx, res, survey.clone(), crs); }
        }
        if self.home_map.terrain3d.active_job.is_none() {
            let z = self.terrain3d_z_exaggeration;
            if let Some(req) = self.home_map.terrain3d.pending_build.take() {
                self.home_map.terrain3d.spawn_build(ctx, survey, crs, req, z);
            } else if let Some(req) = self.home_map.terrain3d.pending_render.take() {
                self.home_map.terrain3d.spawn_render(ctx, survey, crs, req);
            }
        }
    }

    fn apply_terrain3d_result(&mut self, ctx: &egui::Context, res: JobResult, survey: Option<PathBuf>, crs: WorkCrs) {
        match res {
            JobResult::Built { scene, rgba, size, key } => {
                let msg = if scene.has_map_overlay {
                    format!("지금 화면을 고해상 입체로 만들었습니다. · DEM {}×{} · 높이 {:.1}–{:.1} m", scene.grid_w, scene.grid_h, scene.z_min, scene.z_max)
                } else {
                    format!("DEM {}×{} · 높이 {:.1}–{:.1} m · 끌어서 돌리기", scene.grid_w, scene.grid_h, scene.z_min, scene.z_max)
                };
                let t3d = &mut self.home_map.terrain3d;
                (t3d.scene_gen, t3d.scene, t3d.scene_survey, t3d.scene_crs, t3d.status) = (key.0, Some(scene), survey, crs, msg);
                t3d.upload_texture(ctx, &rgba, size[0], size[1], key);
            }
            JobResult::BuildErr(err) => { self.home_map.terrain3d.status = err; }
            JobResult::Rendered { rgba, size, key } if key.0 == self.home_map.terrain3d.scene_gen => {
                self.home_map.terrain3d.upload_texture(ctx, &rgba, size[0], size[1], key);
            }
            JobResult::Rendered { .. } => {}
            JobResult::Exported { is_sheet, res: Ok(path) } => {
                let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                let msg = if is_sheet { format!("도면 저장 완료 · {name}") } else { format!("저장함 · 축척자·방위 포함\n{name}") };
                self.home_map.terrain3d.status = msg.clone();
                self.show_status_message(msg);
            }
            JobResult::Exported { is_sheet, res: Err(err) } => {
                self.home_map.terrain3d.status = err.clone();
                let (title, what) = if is_sheet { ("입체지형 도면출력", "입체지형 도면을 저장하지 못했습니다") } else { ("입체지형", "입체지형 그림을 저장하지 못했습니다") };
                self.warn_field(FieldError::warn(title, what, &err, ""));
            }
        }
    }

    /// Right 3D viewport (`KaTerrain3dView.cpp:42-88`, `Terrain3dService.cpp:237-242`).
    pub(crate) fn render_terrain3d_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::WHITE)).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, Color32::WHITE);
            let [rw, rh] = capped_view_size(rect.size());
            self.home_map.terrain3d.last_view_size = [rw, rh];
            if !self.home_map.terrain3d.has_scene() { return; }
            if let Some(tex) = &self.home_map.terrain3d.texture {
                painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            let dragged = [PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle].into_iter().any(|b| resp.dragged_by(b));
            if dragged {
                ctx.set_cursor_icon(CursorIcon::Grabbing);
                let d = resp.drag_delta();
                if d != Vec2::ZERO { self.home_map.terrain3d.camera.apply_view_drag(d.x, d.y); }
                self.home_map.terrain3d.dragging = true;
            } else {
                if resp.hovered() { ctx.set_cursor_icon(CursorIcon::Grab); }
                if resp.drag_stopped() { self.home_map.terrain3d.dragging = false; }
            }
            if resp.hovered() {
                let n = read_wheel_notches(ctx);
                if n != 0.0 { self.home_map.terrain3d.camera.apply_view_wheel(n); }
            }
            self.home_map.terrain3d.camera.set_vertical_exaggeration(self.terrain3d_z_exaggeration);
            let size = if self.home_map.terrain3d.dragging || self.home_map.terrain3d.z_dragging { [(rw / 2).max(160), (rh / 2).max(120)] } else { [rw, rh] };
            let key = Terrain3dSessionState::key_for(self.home_map.terrain3d.scene_gen, self.home_map.terrain3d.camera, size[0], size[1]);
            let req = RenderReq { cam: self.home_map.terrain3d.camera, size, key };
            let (survey, crs) = (self.survey_path.clone(), self.work_crs);
            self.home_map.terrain3d.enqueue_render(ctx, survey, crs, req);
        });
    }
}
