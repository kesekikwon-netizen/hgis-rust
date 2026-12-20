//! Orbit camera, FOV/max-edge constants, and perspective projection basis
//! (`target/cpp-ref/src/core/Terrain3dService.cpp:36-46`, `:245-278`, `:413-429`).

use crate::terrain3d_dem::{cross3_f64, dot3_f64, normalize3_f64, sub3_f64};

pub const HGIS_Z_EXAG_MIN: f32 = 1.0;

pub const HGIS_Z_EXAG_MAX: f32 = 5.0;

pub const HGIS_Z_EXAG_DEFAULT: f32 = 1.5;

pub const HGIS_PALEO3D_Z_EXAG_MIN: f32 = 0.5;

pub const HGIS_PALEO3D_Z_EXAG_MAX: f32 = 10.0;

pub const HGIS_CAMERA_PITCH_MIN_DEG: f32 = 0.0;

pub const HGIS_CAMERA_PITCH_MAX_DEG: f32 = 85.0;

pub const HGIS_CAMERA_DEFAULT_DIST: f32 = 1000.0;

/// Perspective vertical field of view in degrees (`Terrain3dService.cpp:269`, `:414`).
pub const TERRAIN3D_FOV_DEG: f32 = 50.0;

/// Maximum mesh subdivisions along the longer DEM edge (`KaTerrain3dStudio.cpp:154`).
pub const TERRAIN3D_MAX_EDGE: usize = 160;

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
            z_exaggeration: 2.0,
        }
    }
}

impl OrbitCamera3D {
    /// C++ `TerrainOrbitController::updateMouseDrag` — yaw rotation, gimbal-lock pitch clamping `[-89°, +89°]`, and Z exaggeration `[1.0, 5.0]`.
    pub fn apply_orbit_drag(&mut self, delta_yaw_deg: f32, delta_pitch_deg: f32) {
        self.yaw_deg = (self.yaw_deg + delta_yaw_deg).rem_euclid(360.0);
        self.pitch_deg = (self.pitch_deg + delta_pitch_deg).clamp(-89.0, 89.0);
        self.z_exaggeration = self.z_exaggeration.clamp(HGIS_Z_EXAG_MIN, HGIS_Z_EXAG_MAX);
    }

    /// C++ `Terrain3dRenderer::setVerticalExaggeration` — clamps Z exaggeration to `[1.0, 5.0]`.
    pub fn set_vertical_exaggeration(&mut self, scale: f32) {
        self.z_exaggeration = scale.clamp(HGIS_Z_EXAG_MIN, HGIS_Z_EXAG_MAX);
    }

    /// C++ `KaPaleoViewer3D::setVerticalExaggeration` — clamps paleo Z exaggeration to `[0.5, 10.0]` with NaN fallback.
    pub fn set_paleo_vertical_exaggeration(&mut self, factor: f32) {
        if !factor.is_finite() {
            self.z_exaggeration = HGIS_Z_EXAG_DEFAULT;
        } else {
            self.z_exaggeration = factor.clamp(HGIS_PALEO3D_Z_EXAG_MIN, HGIS_PALEO3D_Z_EXAG_MAX);
        }
    }

    /// C++ `KaTerrainCamera3D::resetToNorth` — resets yaw to north (`0.0°`) and recovers non-positive/NaN distance.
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
    let z = if distance_m.is_finite() {
        distance_m.max(8.0)
    } else {
        8.0
    };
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
    pub(crate) fn from_orbit(
        cam: &OrbitCamera3D,
        extent_w_m: f64,
        extent_h_m: f64,
        mesh_z_max_m: f64,
        max_r: f64,
        w: usize,
        h: usize,
    ) -> Self {
        let yaw = if cam.yaw_deg.is_finite() {
            f64::from(cam.yaw_deg).to_radians()
        } else {
            35.0_f64.to_radians()
        };
        // C++ Terrain3dService.cpp:254 clamps orbit pitch to [8°, 80°].
        let pitch = if cam.pitch_deg.is_finite() {
            f64::from(cam.pitch_deg).clamp(8.0, 80.0).to_radians()
        } else {
            42.0_f64.to_radians()
        };
        let zoom = if cam.zoom.is_finite() && cam.zoom > 0.0 {
            f64::from(cam.zoom).clamp(0.1, 10.0)
        } else {
            1.0
        };
        let target = [0.0, 0.0, mesh_z_max_m * 0.25];
        let raw_dir = [
            yaw.sin() * pitch.cos(),
            -yaw.cos() * pitch.cos(),
            pitch.sin(),
        ];
        let dir = if dot3_f64(raw_dir, raw_dir) < 1e-12 {
            normalize3_f64([0.4, -0.7, 0.6])
        } else {
            normalize3_f64(raw_dir)
        };
        let span = extent_w_m.max(extent_h_m).max(1e-3);
        let r_bound = max_r.max(1e-3);
        let base_dist = span.hypot(mesh_z_max_m).max(1e-3) * 1.25;
        let dist = (base_dist / zoom).clamp(r_bound * 0.55, r_bound * 14.0);
        let eye = [
            target[0] + dir[0] * dist,
            target[1] + dir[1] * dist,
            target[2] + dir[2] * dist,
        ];
        let fwd_raw = sub3_f64(target, eye);
        let fwd = if dot3_f64(fwd_raw, fwd_raw) < 1e-12 {
            [0.0, 1.0, 0.0]
        } else {
            normalize3_f64(fwd_raw)
        };
        let right_raw = cross3_f64(fwd, [0.0, 0.0, 1.0]);
        let right = if dot3_f64(right_raw, right_raw) < 1e-12 {
            [1.0, 0.0, 0.0]
        } else {
            normalize3_f64(right_raw)
        };
        let up = normalize3_f64(cross3_f64(right, fwd));
        let fov = f64::from(TERRAIN3D_FOV_DEG).to_radians();
        let focal = (h as f64) / (2.0 * (fov * 0.5).tan());
        let near_z = 0.4_f64.min(r_bound * 0.05).max(1e-4);
        Self {
            eye,
            right,
            up,
            fwd,
            focal,
            half_w: (w as f64) * 0.5,
            half_h: (h as f64) * 0.5,
            near_z,
        }
    }

    /// Project a local-metre world point `[mx, my, mz]` to `[sx, sy, cz]` (`Terrain3dService.cpp:36-46`).
    pub(crate) fn project(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        let rel = sub3_f64(p, self.eye);
        let cx = dot3_f64(rel, self.right);
        let cy = dot3_f64(rel, self.up);
        let cz = dot3_f64(rel, self.fwd);
        if !cz.is_finite() || cz < self.near_z {
            return None;
        }
        let s = self.focal / cz;
        Some([self.half_w + cx * s, self.half_h - cy * s, cz])
    }
}
