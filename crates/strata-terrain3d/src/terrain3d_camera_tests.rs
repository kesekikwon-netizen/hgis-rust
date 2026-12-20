//! Unit tests for `OrbitCamera3D` range, view drag/wheel, and exact export camera distance
//! (`target/cpp-ref/src/app/KaTerrain3dStudio.cpp:114-116`, `KaTerrain3dView.cpp:62-88`,
//! `target/cpp-ref/tests/test_terrain_3d.cpp:133-141`, `:399-405`).

use crate::terrain3d_camera::{
    effective_camera_distance_m, visible_width_at_target, CameraBasis, OrbitCamera3D,
    HGIS_Z_EXAG_DEFAULT, HGIS_Z_EXAG_MAX, HGIS_Z_EXAG_MIN, TERRAIN3D_MAX_EDGE,
};
use crate::terrain3d_dem::{build_terrain_mesh, TerrainSurfaceInput, HGIS_DEM_NODATA_VAL};

#[test]
fn z_exag_range_matches_cpp_studio_0_2_to_12_0_default_2_0() {
    assert!((HGIS_Z_EXAG_MIN - 0.2).abs() < 1e-6);
    assert!((HGIS_Z_EXAG_MAX - 12.0).abs() < 1e-6);
    assert!((HGIS_Z_EXAG_DEFAULT - 2.0).abs() < 1e-6);

    let mut cam = OrbitCamera3D::default();
    assert!((cam.z_exaggeration - 2.0).abs() < 1e-6);
    cam.set_vertical_exaggeration(0.2);
    assert!((cam.z_exaggeration - 0.2).abs() < 1e-6);
    cam.set_vertical_exaggeration(0.05);
    assert!((cam.z_exaggeration - 0.2).abs() < 1e-6);
    cam.set_vertical_exaggeration(12.0);
    assert!((cam.z_exaggeration - 12.0).abs() < 1e-6);
    cam.set_vertical_exaggeration(20.0);
    assert!((cam.z_exaggeration - 12.0).abs() < 1e-6);
    cam.set_vertical_exaggeration(f32::NAN);
    assert!((cam.z_exaggeration - 2.0).abs() < 1e-6);

    // apply_orbit_drag must preserve exaggeration across [0.2, 12.0].
    cam.set_vertical_exaggeration(9.5);
    cam.apply_orbit_drag(10.0, 5.0);
    assert!((cam.z_exaggeration - 9.5).abs() < 1e-6);
}

#[test]
fn view_drag_follows_mouse_down_clamps_pitch_8_to_80_and_preserves_z_exag() {
    let mut cam = OrbitCamera3D {
        yaw_deg: 35.0,
        pitch_deg: 42.0,
        zoom: 1.0,
        z_exaggeration: 8.5,
    };
    // C++ KaTerrain3dView.cpp:64-66 & test_terrain_3d.cpp:399-405: +dy increases pitch (not inverted).
    cam.apply_view_drag(25.0, 20.0);
    assert!((cam.yaw_deg - 45.0).abs() < 1e-5);
    assert!((cam.pitch_deg - 48.0).abs() < 1e-5);
    assert!((cam.z_exaggeration - 8.5).abs() < 1e-6);

    cam.apply_view_drag(-200.0, 500.0);
    assert!((cam.yaw_deg - 325.0).abs() < 1e-5);
    assert!((cam.pitch_deg - 80.0).abs() < 1e-5);

    cam.apply_view_drag(0.0, -500.0);
    assert!((cam.pitch_deg - 8.0).abs() < 1e-5);

    // Non-finite inputs must fail safe without producing NaN.
    cam.apply_view_drag(f32::NAN, f32::INFINITY);
    assert!(cam.yaw_deg.is_finite() && cam.pitch_deg.is_finite());
}

#[test]
fn view_wheel_zooms_within_bounds_and_shrinks_visible_width() {
    let dem = [10.0_f32; 4];
    let input = TerrainSurfaceInput {
        dem: &dem,
        grid_w: 2,
        grid_h: 2,
        extent_w_m: 200.0,
        extent_h_m: 200.0,
        no_data: None,
        drape: None,
    };
    let mut cam = OrbitCamera3D::default();
    let d0 = effective_camera_distance_m(&input, &cam).expect("valid dem distance");
    let w0 = visible_width_at_target(d0, 1280, 800);

    cam.apply_view_wheel(2.0);
    assert!(cam.zoom > 1.0, "positive scroll must zoom in");
    let d_in = effective_camera_distance_m(&input, &cam).expect("zoomed-in distance");
    let w_in = visible_width_at_target(d_in, 1280, 800);
    assert!(d_in < d0 && w_in < w0, "zoom-in must shrink visible width");

    for _ in 0..50 {
        cam.apply_view_wheel(5.0);
    }
    assert!(cam.zoom <= 4.0 && cam.zoom >= 0.15);
    for _ in 0..80 {
        cam.apply_view_wheel(-5.0);
    }
    assert!(cam.zoom >= 0.15 && cam.zoom <= 4.0);
}

#[test]
fn effective_camera_distance_matches_basis_and_rejects_nodata() {
    let dem: Vec<f32> = (0..64).map(|i| ((i % 8) * 5 + (i / 8) * 2) as f32).collect();
    let input = TerrainSurfaceInput {
        dem: &dem,
        grid_w: 8,
        grid_h: 8,
        extent_w_m: 320.0,
        extent_h_m: 240.0,
        no_data: Some(HGIS_DEM_NODATA_VAL),
        drape: None,
    };
    let cam = OrbitCamera3D { yaw_deg: 20.0, pitch_deg: 35.0, zoom: 1.6, z_exaggeration: 3.0 };
    let mesh = build_terrain_mesh(&input, TERRAIN3D_MAX_EDGE, cam.z_exaggeration).expect("mesh");
    let basis = CameraBasis::from_mesh(&mesh, &cam, 800, 600);
    let target = [0.0, 0.0, mesh.mesh_z_max_m * 0.25];
    let basis_dist = (basis.eye[0] - target[0])
        .hypot(basis.eye[1] - target[1])
        .hypot(basis.eye[2] - target[2]);
    let got = effective_camera_distance_m(&input, &cam).expect("distance");
    assert!((got - basis_dist).abs() < 1e-6, "got {got} vs basis {basis_dist}");

    let empty = vec![HGIS_DEM_NODATA_VAL; 16];
    let bad_in = TerrainSurfaceInput { dem: &empty, grid_w: 4, grid_h: 4, ..input };
    assert!(effective_camera_distance_m(&bad_in, &cam).is_none());
}
