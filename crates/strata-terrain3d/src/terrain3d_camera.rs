//! Orbit camera, FOV/OOM/max-edge constants, and perspective camera basis
//! (`target/cpp-ref/src/core/Terrain3dService.cpp:36-46`, `:245-278`, `:413-429`,
//! `target/cpp-ref/src/app/KaTerrain3dStudio.cpp:114-116`, `:154`, `:322`,
//! `target/cpp-ref/src/app/KaTerrain3dView.cpp:62-88`).

use crate::terrain3d_dem::{
    build_terrain_mesh, cross3_f64, dot3_f64, normalize3_f64, sub3_f64, TerrainMesh3D,
    TerrainSurfaceInput,
};

/// Minimum height exaggeration (`KaTerrain3dStudio.cpp:114`).
pub const HGIS_Z_EXAG_MIN: f32 = 0.2;
/// Maximum height exaggeration (`KaTerrain3dStudio.cpp:114`).
pub const HGIS_Z_EXAG_MAX: f32 = 12.0;
/// Default height exaggeration (`KaTerrain3dStudio.cpp:116`).
pub const HGIS_Z_EXAG_DEFAULT: f32 = 2.0;

pub const HGIS_CAMERA_PITCH_MIN_DEG: f32 = 0.0;
pub const HGIS_CAMERA_PITCH_MAX_DEG: f32 = 85.0;
pub const HGIS_CAMERA_DEFAULT_DIST: f32 = 1000.0;

/// Interactive 3D view pitch clamp in degrees (`KaTerrain3dView.cpp:65`, `Terrain3dService.cpp:254`).
pub const TERRAIN3D_VIEW_PITCH_MIN_DEG: f32 = 8.0;
pub const TERRAIN3D_VIEW_PITCH_MAX_DEG: f32 = 80.0;
/// Interactive 3D view zoom multiplier bounds matched to `CameraBasis` distance clamping.
pub const TERRAIN3D_VIEW_ZOOM_MIN: f32 = 0.15;
pub const TERRAIN3D_VIEW_ZOOM_MAX: f32 = 4.0;

/// Perspective vertical field of view in degrees (`Terrain3dService.cpp:269`, `:414`).
pub const TERRAIN3D_FOV_DEG: f32 = 50.0;
/// Default mesh subdivision cap along the longer DEM edge (`KaTerrain3dStudio.cpp:154`).
pub const TERRAIN3D_MAX_EDGE: usize = 160;
/// Hard upper bound on mesh subdivisions per edge (`KaTerrain3dStudio.cpp:322`).
pub const TERRAIN3D_MAX_EDGE_CAP: usize = 1024;
/// Hard upper bound on rendered viewport width or height in pixels to prevent OOM.
pub const TERRAIN3D_MAX_OUTPUT_SIDE: u32 = 8192;
/// Hard upper bound on rendered viewport pixel count (`w * h`) to prevent OOM.
pub const TERRAIN3D_MAX_OUTPUT_PIXELS: usize = 32_000_000;
/// Paper-white background RGBA (`Terrain3dService.cpp:239`).
pub const TERRAIN3D_PAPER_BG_RGBA: [u8; 4] = [255, 255, 255, 255];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCamera3D {
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub zoom: f32,
    pub z_exaggeration: f32,
}

impl Default for OrbitCamera3D {
    fn default() -> Self {
        Self {
            yaw_deg: 35.0,
            pitch_deg: 42.0,
            zoom: 1.0,
            z_exaggeration: HGIS_Z_EXAG_DEFAULT,
        }
    }
}

impl OrbitCamera3D {
    /// Yaw rotation, gimbal-lock pitch clamping `[-89°, +89°]`, and Z exaggeration `[0.2, 12.0]`.
    pub fn apply_orbit_drag(&mut self, delta_yaw_deg: f32, delta_pitch_deg: f32) {
        let base_yaw = if self.yaw_deg.is_finite() { self.yaw_deg } else { 0.0 };
        let dyaw = if delta_yaw_deg.is_finite() { delta_yaw_deg } else { 0.0 };
        self.yaw_deg = (base_yaw + dyaw).rem_euclid(360.0);

        let base_pitch = if self.pitch_deg.is_finite() { self.pitch_deg } else { 42.0 };
        let dpitch = if delta_pitch_deg.is_finite() { delta_pitch_deg } else { 0.0 };
        self.pitch_deg = (base_pitch + dpitch).clamp(-89.0, 89.0);

        self.z_exaggeration = if self.z_exaggeration.is_finite() {
            self.z_exaggeration.clamp(HGIS_Z_EXAG_MIN, HGIS_Z_EXAG_MAX)
        } else {
            HGIS_Z_EXAG_DEFAULT
        };
    }

    /// Clamps finite Z exaggeration to `[0.2, 12.0]` (`KaTerrain3dStudio.cpp:114-116`).
    pub fn set_vertical_exaggeration(&mut self, scale: f32) {
        self.z_exaggeration = if scale.is_finite() {
            scale.clamp(HGIS_Z_EXAG_MIN, HGIS_Z_EXAG_MAX)
        } else {
            HGIS_Z_EXAG_DEFAULT
        };
    }

    /// Terrain 3D view mouse drag (`KaTerrain3dView.cpp:64-66`, `test_terrain_3d.cpp:399-405`).
    /// Pitch follows mouse downward (`+dy * 0.3`) and clamps to `[8°, 80°]` without mutating `z_exaggeration`.
    pub fn apply_view_drag(&mut self, dx_px: f32, dy_px: f32) {
        let base_yaw = if self.yaw_deg.is_finite() { self.yaw_deg } else { 35.0 };
        let dx = if dx_px.is_finite() { dx_px } else { 0.0 };
        self.yaw_deg = (base_yaw + dx * 0.4).rem_euclid(360.0);

        let base_pitch = if self.pitch_deg.is_finite() { self.pitch_deg } else { 42.0 };
        let dy = if dy_px.is_finite() { dy_px } else { 0.0 };
        self.pitch_deg =
            (base_pitch + dy * 0.3).clamp(TERRAIN3D_VIEW_PITCH_MIN_DEG, TERRAIN3D_VIEW_PITCH_MAX_DEG);
    }

    /// Terrain 3D view wheel zoom (`KaTerrain3dView.cpp:80-87`): scroll up zooms in (`dist *= 0.9`).
    pub fn apply_view_wheel(&mut self, scroll_notches: f32) {
        if !scroll_notches.is_finite() || scroll_notches == 0.0 {
            return;
        }
        let base = if self.zoom.is_finite() && self.zoom > 0.0 { self.zoom } else { 1.0 };
        let step = if scroll_notches > 0.0 { 1.0_f32 / 0.9_f32 } else { 1.0_f32 / 1.1_f32 };
        let scale = step.powf(scroll_notches.abs().clamp(0.25, 4.0));
        self.zoom = (base * scale).clamp(TERRAIN3D_VIEW_ZOOM_MIN, TERRAIN3D_VIEW_ZOOM_MAX);
    }

    /// Resets yaw to north (`0.0°`) and recovers non-positive/NaN distance.
    pub fn reset_to_north(&mut self, distance: f32) -> f32 {
        self.yaw_deg = 0.0;
        if !distance.is_finite() || distance <= 1e-4 {
            HGIS_CAMERA_DEFAULT_DIST
        } else {
            distance
        }
    }
}

/// Ground width visible across the target plane in projected metres (`Terrain3dService.cpp:413-419`).
#[must_use]
pub fn visible_width_at_target(distance_m: f64, pixel_w: u32, pixel_h: u32) -> f64 {
    let fov = f64::from(TERRAIN3D_FOV_DEG).to_radians();
    let z = if distance_m.is_finite() { distance_m.max(8.0) } else { 8.0 };
    let w = f64::from(pixel_w.max(64));
    let h = f64::from(pixel_h.max(64));
    2.0 * (w / h) * (fov * 0.5).tan() * z
}

/// Camera distance in metres that yields `visible_width_m` across the viewport (`Terrain3dService.cpp:421-429`).
#[must_use]
pub fn distance_for_visible_width(visible_width_m: f64, pixel_w: u32, pixel_h: u32) -> f64 {
    let fov = f64::from(TERRAIN3D_FOV_DEG).to_radians();
    let w = f64::from(pixel_w.max(64));
    let h = f64::from(pixel_h.max(64));
    let den = 2.0 * (w / h) * (fov * 0.5).tan();
    if !den.is_finite() || den <= 1e-9 || !visible_width_m.is_finite() || visible_width_m <= 0.0 {
        return 8.0;
    }
    (visible_width_m / den).max(8.0)
}

/// Exact camera-to-target distance in metres matching `CameraBasis::from_mesh`, used for scale bars.
#[must_use]
pub fn effective_camera_distance_m(
    input: &TerrainSurfaceInput<'_>,
    cam: &OrbitCamera3D,
) -> Option<f64> {
    let mesh = build_terrain_mesh(input, TERRAIN3D_MAX_EDGE, cam.z_exaggeration)?;
    let (dist, _) = clamped_camera_distance(&mesh, cam.zoom);
    Some(dist)
}

/// Validate output dimensions against OOM/overflow caps before allocating framebuffers.
/// Returns `(w, h, pixels, rgba_bytes)`.
pub(crate) fn checked_output_dims(out_w: u32, out_h: u32) -> Option<(usize, usize, usize, usize)> {
    if out_w == 0
        || out_h == 0
        || out_w > TERRAIN3D_MAX_OUTPUT_SIDE
        || out_h > TERRAIN3D_MAX_OUTPUT_SIDE
    {
        return None;
    }
    let w = out_w as usize;
    let h = out_h as usize;
    let pixels = w.checked_mul(h)?;
    if pixels > TERRAIN3D_MAX_OUTPUT_PIXELS {
        return None;
    }
    let bytes = pixels.checked_mul(4)?;
    Some((w, h, pixels, bytes))
}

fn mesh_max_radius(mesh: &TerrainMesh3D) -> f64 {
    let mut max_r = 0.0_f64;
    for (idx, &p) in mesh.positions.iter().enumerate() {
        if mesh.valid[idx] {
            let r = p[0].hypot(p[1]).hypot(p[2]);
            if r.is_finite() {
                max_r = max_r.max(r);
            }
        }
    }
    max_r.max(1e-3)
}

fn clamped_camera_distance(mesh: &TerrainMesh3D, zoom_raw: f32) -> (f64, f64) {
    let r_bound = mesh_max_radius(mesh).max(1e-3);
    let zoom = if zoom_raw.is_finite() && zoom_raw > 0.0 {
        f64::from(zoom_raw).clamp(0.1, 10.0)
    } else {
        1.0
    };
    let span = mesh.extent_w_m.max(mesh.extent_h_m).max(1e-3);
    let base_dist = span.hypot(mesh.mesh_z_max_m).max(1e-3) * 1.25;
    let dist = (base_dist / zoom).clamp(r_bound * 0.55, r_bound * 14.0);
    (dist, r_bound)
}

/// Local-metre perspective camera basis (`Terrain3dService.cpp:36-46`, `:245-278`, `KaTerrain3dView.cpp:22-24`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CameraBasis {
    pub eye: [f64; 3],
    pub right: [f64; 3],
    pub up: [f64; 3],
    pub fwd: [f64; 3],
    pub focal: f64,
    pub half_w: f64,
    pub half_h: f64,
    pub near_z: f64,
}

impl CameraBasis {
    pub(crate) fn from_mesh(mesh: &TerrainMesh3D, cam: &OrbitCamera3D, w: usize, h: usize) -> Self {
        let yaw = if cam.yaw_deg.is_finite() {
            f64::from(cam.yaw_deg).to_radians()
        } else {
            35.0_f64.to_radians()
        };
        // C++ Terrain3dService.cpp:254 clamps orbit pitch to [8°, 80°].
        let pitch = if cam.pitch_deg.is_finite() {
            f64::from(cam.pitch_deg)
                .clamp(f64::from(TERRAIN3D_VIEW_PITCH_MIN_DEG), f64::from(TERRAIN3D_VIEW_PITCH_MAX_DEG))
                .to_radians()
        } else {
            42.0_f64.to_radians()
        };
        let target = [0.0, 0.0, mesh.mesh_z_max_m * 0.25];
        let raw_dir = [yaw.sin() * pitch.cos(), -yaw.cos() * pitch.cos(), pitch.sin()];
        let dir_len = raw_dir[0].hypot(raw_dir[1]).hypot(raw_dir[2]);
        let dir = if !dir_len.is_finite() || dir_len <= 1e-12 {
            normalize3_f64([0.4, -0.7, 0.6])
        } else {
            normalize3_f64(raw_dir)
        };
        let (dist, r_bound) = clamped_camera_distance(mesh, cam.zoom);
        let eye = [
            target[0] + dir[0] * dist,
            target[1] + dir[1] * dist,
            target[2] + dir[2] * dist,
        ];
        let fwd_raw = sub3_f64(target, eye);
        let fwd_len = fwd_raw[0].hypot(fwd_raw[1]).hypot(fwd_raw[2]);
        let fwd = if !fwd_len.is_finite() || fwd_len <= 1e-12 {
            [0.0, 1.0, 0.0]
        } else {
            normalize3_f64(fwd_raw)
        };
        let right_raw = cross3_f64(fwd, [0.0, 0.0, 1.0]);
        let right_len = right_raw[0].hypot(right_raw[1]).hypot(right_raw[2]);
        let right = if !right_len.is_finite() || right_len <= 1e-12 {
            [1.0, 0.0, 0.0]
        } else {
            normalize3_f64(right_raw)
        };
        let up = normalize3_f64(cross3_f64(right, fwd));
        let fov = f64::from(TERRAIN3D_FOV_DEG).to_radians();
        let focal = (h as f64) / (2.0 * (fov * 0.5).tan());
        let near_z = 0.4_f64.min(r_bound * 0.05).max(1e-4);
        Self { eye, right, up, fwd, focal, half_w: (w as f64) * 0.5, half_h: (h as f64) * 0.5, near_z }
    }

    /// Transform a local-metre world point `[mx, my, mz]` into camera space `[cx, cy, cz]`.
    pub(crate) fn world_to_cam(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        let rel = sub3_f64(p, self.eye);
        let cx = dot3_f64(rel, self.right);
        let cy = dot3_f64(rel, self.up);
        let cz = dot3_f64(rel, self.fwd);
        if cx.is_finite() && cy.is_finite() && cz.is_finite() { Some([cx, cy, cz]) } else { None }
    }

    /// Project a camera-space point `[cx, cy, cz]` (`cz >= near_z`) to `[sx, sy, cz]`.
    pub(crate) fn project_cam(&self, cam_xyz: [f64; 3]) -> Option<[f64; 3]> {
        let [cx, cy, cz] = cam_xyz;
        if !(cz.is_finite() && cz >= self.near_z) {
            return None;
        }
        let s = self.focal / cz;
        let sx = self.half_w + cx * s;
        let sy = self.half_h - cy * s;
        if sx.is_finite() && sy.is_finite() { Some([sx, sy, cz]) } else { None }
    }

    /// Project a local-metre world point `[mx, my, mz]` to `[sx, sy, cz]` (`Terrain3dService.cpp:36-46`).
    #[cfg(test)]
    pub(crate) fn project(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        self.project_cam(self.world_to_cam(p)?)
    }
}

#[cfg(test)]
#[path = "terrain3d_camera_tests.rs"]
mod tests;
