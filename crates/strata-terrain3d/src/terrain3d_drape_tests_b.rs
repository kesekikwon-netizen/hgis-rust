use crate::terrain3d_camera::CameraBasis;
use crate::terrain3d_dem::{build_terrain_mesh, normalize3_f64};
use crate::terrain3d_render::compute_vertex_normals;
use crate::terrain3d_zbuf::{
    rasterize_triangle_perspective, sample_drape_bilinear, RasterTarget, ScreenVertex,
};
use crate::viewport3d_renderer::*;

fn pixel_at(buf: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let off = (y * w + x) * 4;
    [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
}

/// P1-6 / P1-2: Sloped DEM with a central NoData hole must not poison neighboring valid normals.
#[test]
fn sloped_dem_nodata_hole_does_not_poison_adjacent_normals() {
    let (gw, gh) = (16usize, 16usize);
    let mut dem_full = vec![0.0_f32; gw * gh];
    for r in 0..gh {
        for c in 0..gw {
            // cell spacing = 10 m; dz/dx = +0.3, dz/dy = -0.2 (since r increases southward)
            dem_full[r * gw + c] = 100.0 + (c as f32) * 3.0 + (r as f32) * 2.0;
        }
    }
    let mut dem_hole = dem_full.clone();
    for r in 6..10 {
        for c in 6..10 {
            dem_hole[r * gw + c] = if r == 7 && c == 7 { f32::NAN } else { HGIS_DEM_NODATA_VAL };
        }
    }
    let full_in = TerrainSurfaceInput {
        dem: &dem_full,
        grid_w: gw,
        grid_h: gh,
        extent_w_m: 150.0,
        extent_h_m: 150.0,
        no_data: Some(HGIS_DEM_NODATA_VAL),
        drape: None,
    };
    let hole_in = TerrainSurfaceInput { dem: &dem_hole, ..full_in };
    let Some(mesh_hole) = build_terrain_mesh(&hole_in, TERRAIN3D_MAX_EDGE, 2.0) else {
        panic!("holed sloped DEM must build mesh");
    };
    let normals = compute_vertex_normals(&mesh_hole);
    // With z_exag = 2.0, dz/dx = +0.6, dz/dy = -0.4 -> plane normal = normalize(-0.6, +0.4, 1.0).
    let expected_n = normalize3_f64([-0.6, 0.4, 1.0]);
    for r in 5..=10 {
        for c in 5..=10 {
            let idx = r * gw + c;
            if mesh_hole.valid[idx] {
                let n = normals[idx];
                assert!(n.iter().all(|v| v.is_finite()));
                for k in 0..3 {
                    assert!(
                        (n[k] - expected_n[k]).abs() < 1e-6,
                        "hole boundary normal poisoned at ({c},{r}): {n:?} vs {expected_n:?}"
                    );
                }
            }
        }
    }

    let cam = OrbitCamera3D { yaw_deg: 25.0, pitch_deg: 55.0, zoom: 1.1, z_exaggeration: 2.0 };
    let (w, h) = (200_u32, 160_u32);
    let buf_full = render_real_terrain3d(&full_in, &cam, w, h);
    let buf_hole = render_real_terrain3d(&hole_in, &cam, w, h);
    let Some(mesh_full) = build_terrain_mesh(&full_in, TERRAIN3D_MAX_EDGE, cam.z_exaggeration) else {
        panic!("full sloped DEM must build mesh");
    };
    let basis = CameraBasis::from_mesh(&mesh_full, &cam, w as usize, h as usize);
    for pt in [[-55.0, 0.0, 45.0], [55.0, 0.0, 95.0], [0.0, -55.0, 90.0], [0.0, 55.0, 50.0]] {
        let Some(p) = basis.project(pt) else { panic!("ring pt must project"); };
        let (px, py) = (p[0].round() as usize, p[1].round() as usize);
        let (a, b) = (pixel_at(&buf_full, w as usize, px, py), pixel_at(&buf_hole, w as usize, px, py));
        assert_ne!(a, TERRAIN3D_PAPER_BG_RGBA);
        for ch in 0..3 {
            assert!((i16::from(a[ch]) - i16::from(b[ch])).abs() <= 1, "full={a:?} hole={b:?}");
        }
    }
}

/// P1-1 / P1-6: High-zoom low-pitch near-plane clipping must keep visible foreground terrain.
#[test]
fn high_zoom_low_pitch_near_plane_clipping_keeps_foreground_terrain() {
    let dem = [0.0_f32; 4];
    let tex = TerrainDrapeTexture { width: 2, height: 2, rgba: [30, 180, 50, 255].repeat(4) };
    let input = TerrainSurfaceInput {
        dem: &dem,
        grid_w: 2,
        grid_h: 2,
        extent_w_m: 200.0,
        extent_h_m: 200.0,
        no_data: None,
        drape: Some(&tex),
    };
    let cam = OrbitCamera3D { yaw_deg: 0.0, pitch_deg: 10.0, zoom: 3.5, z_exaggeration: 1.0 };
    let Some(mesh) = build_terrain_mesh(&input, TERRAIN3D_MAX_EDGE, 1.0) else {
        panic!("2x2 quad must build mesh");
    };
    let basis = CameraBasis::from_mesh(&mesh, &cam, 200, 150);
    let behind = mesh
        .positions
        .iter()
        .filter(|&&p| basis.world_to_cam(p).is_some_and(|c| c[2] < basis.near_z))
        .count();
    let in_front = mesh
        .positions
        .iter()
        .filter(|&&p| basis.world_to_cam(p).is_some_and(|c| c[2] >= basis.near_z))
        .count();
    assert!(behind == 2 && in_front == 2, "expected 2 behind & 2 in front, got {behind}/{in_front}");

    let buf = render_real_terrain3d(&input, &cam, 200, 150);
    let green_px = buf
        .chunks_exact(4)
        .filter(|c| c[1] > c[0] && c[1] > c[2] && *c != TERRAIN3D_PAPER_BG_RGBA)
        .count();
    assert!(green_px > 1000, "clipped foreground terrain must stay visible, got {green_px} px");
}

/// P0-1 / P0-2 / P0-3 / P1-4: Direct rasterizer NaN/Inf/bounds guards, OOM caps, OrbitCamera & DEM bilinear.
#[test]
fn rasterizer_fail_closed_on_nan_inf_bounds_oom_and_camera_nan() {
    let ok_v = ScreenVertex {
        sx: 1.0,
        sy: 1.0,
        cz: 5.0,
        u: 0.5,
        v: 0.5,
        shade: 1.0,
        base_rgb: [100.0, 100.0, 100.0],
    };
    let mut buf = vec![255_u8; 4 * 4 * 4];
    let mut zbuf = vec![f32::INFINITY; 4 * 4];
    for bad in [
        ScreenVertex { sx: f32::NAN, ..ok_v },
        ScreenVertex { sy: f32::INFINITY, ..ok_v },
        ScreenVertex { cz: f32::NAN, ..ok_v },
        ScreenVertex { cz: f32::INFINITY, ..ok_v },
        ScreenVertex { u: f32::NAN, ..ok_v },
        ScreenVertex { v: f32::NEG_INFINITY, ..ok_v },
        ScreenVertex { shade: f32::NAN, ..ok_v },
        ScreenVertex { base_rgb: [f32::NAN, 0.0, 0.0], ..ok_v },
    ] {
        let mut target = RasterTarget { buf: &mut buf, zbuf: &mut zbuf, w: 4, h: 4 };
        rasterize_triangle_perspective(&mut target, [bad, ok_v, ok_v], None);
    }
    assert!(buf.iter().all(|&b| b == 255));

    // Zero dims and short slices must fail closed without panicking.
    let tri = [
        ScreenVertex { sx: 0.0, sy: 0.0, ..ok_v },
        ScreenVertex { sx: 3.5, sy: 0.0, ..ok_v },
        ScreenVertex { sx: 0.0, sy: 3.5, ..ok_v },
    ];
    let mut short_buf = vec![0_u8; 4];
    let mut short_z = vec![f32::INFINITY; 1];
    rasterize_triangle_perspective(&mut RasterTarget { buf: &mut short_buf, zbuf: &mut short_z, w: 0, h: 4 }, tri, None);
    rasterize_triangle_perspective(&mut RasterTarget { buf: &mut short_buf, zbuf: &mut short_z, w: 4, h: 0 }, tri, None);
    rasterize_triangle_perspective(&mut RasterTarget { buf: &mut short_buf, zbuf: &mut short_z, w: 4, h: 4 }, tri, None);

    // OOM/overflow caps on render_real_terrain3d, render_terrain3d_rgba, and build_terrain_mesh.
    let dem = [10.0_f32; 4];
    let input = TerrainSurfaceInput {
        dem: &dem,
        grid_w: 2,
        grid_h: 2,
        extent_w_m: 100.0,
        extent_h_m: 100.0,
        no_data: None,
        drape: None,
    };
    let cam_def = OrbitCamera3D::default();
    assert!(render_real_terrain3d(&input, &cam_def, TERRAIN3D_MAX_OUTPUT_SIDE + 1, 16).is_empty());
    assert!(render_real_terrain3d(&input, &cam_def, 8000, 8000).is_empty());
    assert!(render_real_terrain3d(&input, &cam_def, u32::MAX, u32::MAX).is_empty());
    assert!(render_terrain3d_rgba(&[10.0; 4], 2, 2, &cam_def, u32::MAX, u32::MAX).is_empty());
    let big_dem = vec![10.0_f32; 1100 * 2];
    let big_in = TerrainSurfaceInput { dem: &big_dem, grid_w: 1100, grid_h: 2, ..input };
    let Some(capped) = build_terrain_mesh(&big_in, usize::MAX, 1.0) else {
        panic!("1100x2 DEM must cap at TERRAIN3D_MAX_EDGE_CAP");
    };
    assert_eq!(capped.cols, TERRAIN3D_MAX_EDGE_CAP);

    let mut cam = OrbitCamera3D::default();
    cam.apply_orbit_drag(f32::NAN, f32::INFINITY);
    assert!(cam.yaw_deg.is_finite() && cam.pitch_deg.is_finite() && cam.z_exaggeration.is_finite());
    cam.set_vertical_exaggeration(f32::NAN);
    assert!(cam.z_exaggeration.is_finite());
    assert_eq!(sample_dem_bilinear(&[1.0; 4], usize::MAX, 2, 0.0, 0.0, 1.0, 0.0, 0.0, true), HGIS_DEM_NODATA_VAL);
    assert_eq!(sample_dem_bilinear(&[1.0; 4], 2, 2, 0.0, 0.0, 1.0, f64::NAN, 0.0, true), HGIS_DEM_NODATA_VAL);
}

/// P0-2 / P1-5 / P1-6: Premultiplied-alpha drape avoids dark halo; C++ paper_shade/z_span parity.
#[test]
fn semitransparent_alpha_drape_blends_cleanly_without_dark_halo() {
    let edge_tex = TerrainDrapeTexture { width: 2, height: 1, rgba: vec![240, 20, 20, 255, 0, 0, 0, 0] };
    let mid = sample_drape_bilinear(&edge_tex, 0.5, 0.0);
    assert!((mid[0] - 240.0).abs() < 1e-2 && (mid[3] - 127.5).abs() < 1e-2, "halo bleed: {mid:?}");
    assert!(sample_drape_bilinear(&edge_tex, f32::NAN, f32::INFINITY).iter().all(|c| c.is_finite()));

    let semi_blue = TerrainDrapeTexture { width: 2, height: 2, rgba: [20, 40, 240, 128].repeat(4) };
    let dem = [50.0_f32; 4];
    let input = TerrainSurfaceInput {
        dem: &dem,
        grid_w: 2,
        grid_h: 2,
        extent_w_m: 100.0,
        extent_h_m: 100.0,
        no_data: None,
        drape: Some(&semi_blue),
    };
    let cam = OrbitCamera3D { yaw_deg: 0.0, pitch_deg: 60.0, zoom: 1.0, z_exaggeration: 1.0 };
    let buf = render_real_terrain3d(&input, &cam, 120, 120);
    let c = pixel_at(&buf, 120, 60, 60);
    assert_ne!(c, TERRAIN3D_PAPER_BG_RGBA);
    assert!(c[2] > 110 && c[1] > 55, "50% blue over green base must blend: {c:?}");

    // C++ Terrain3dService.cpp:311 zSpan = max(1.0, zMax): a 0.05m micro-slope must not blow up colour range.
    let micro_in = TerrainSurfaceInput { dem: &[10.0, 10.05, 10.0, 10.05], drape: None, ..input };
    let buf_micro = render_real_terrain3d(&micro_in, &cam, 100, 100);
    let (mut rmin, mut rmax) = (255u8, 0u8);
    for px in buf_micro.chunks_exact(4).filter(|p| *p != TERRAIN3D_PAPER_BG_RGBA) {
        rmin = rmin.min(px[0]);
        rmax = rmax.max(px[0]);
    }
    assert!(rmax - rmin <= 8, "0.05m micro-relief must stay muted under z_span.max(1.0): {rmin}..{rmax}");
}

/// P1-6 / P0-2: GDAL -3.4028235e38 NoData sentinel and degenerate extents fail safely.
#[test]
fn gdal_flt_min_nodata_and_degenerate_extents_handled_safely() {
    let gdal_nd = -3.4028235e38_f32;
    let cam = OrbitCamera3D::default();
    let all_nd = vec![gdal_nd; 16];
    let input_nd = TerrainSurfaceInput {
        dem: &all_nd,
        grid_w: 4,
        grid_h: 4,
        extent_w_m: 100.0,
        extent_h_m: 100.0,
        no_data: Some(gdal_nd),
        drape: None,
    };
    assert!(render_real_terrain3d(&input_nd, &cam, 64, 64)
        .chunks_exact(4)
        .all(|c| c == TERRAIN3D_PAPER_BG_RGBA));

    let dem_ok = [20.0_f32; 4];
    for bad_ext in [0.0, -50.0, f64::NAN, f64::INFINITY, 1e20] {
        let bad_in = TerrainSurfaceInput {
            dem: &dem_ok,
            grid_w: 2,
            grid_h: 2,
            extent_w_m: bad_ext,
            extent_h_m: 100.0,
            no_data: None,
            drape: None,
        };
        assert!(build_terrain_mesh(&bad_in, TERRAIN3D_MAX_EDGE, 1.0).is_none());
        assert!(render_real_terrain3d(&bad_in, &cam, 48, 48)
            .chunks_exact(4)
            .all(|c| c == TERRAIN3D_PAPER_BG_RGBA));
    }
}
