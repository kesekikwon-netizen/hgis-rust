use std::collections::HashSet;

use crate::terrain3d_camera::CameraBasis;
use crate::terrain3d_dem::build_terrain_mesh;
use crate::viewport3d_renderer::*;

fn pixel_at(buf: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let off = (y * w + x) * 4;
    [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
}

fn project_pt(
    input: &TerrainSurfaceInput<'_>,
    cam: &OrbitCamera3D,
    w: u32,
    h: u32,
    pt: [f64; 3],
) -> Option<[f64; 3]> {
    let mesh = build_terrain_mesh(input, TERRAIN3D_MAX_EDGE, cam.z_exaggeration)?;
    CameraBasis::from_mesh(&mesh, cam, w as usize, h as usize).project(pt)
}

fn make_quadrant_texture(size: usize) -> TerrainDrapeTexture {
    let half = size / 2;
    let mut rgba = vec![0_u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let col = match (x < half, y < half) {
                (true, true) => [240_u8, 20, 20, 255],   // NW: Red
                (false, true) => [20, 220, 20, 255],     // NE: Green
                (true, false) => [20, 40, 240, 255],     // SW: Blue
                (false, false) => [240, 220, 20, 255],   // SE: Yellow
            };
            rgba[(y * size + x) * 4..(y * size + x) * 4 + 4].copy_from_slice(&col);
        }
    }
    TerrainDrapeTexture { width: size, height: size, rgba }
}

fn surface<'a>(
    dem: &'a [f32],
    grid_w: usize,
    grid_h: usize,
    extent_w_m: f64,
    extent_h_m: f64,
    no_data: Option<f32>,
    drape: Option<&'a TerrainDrapeTexture>,
) -> TerrainSurfaceInput<'a> {
    TerrainSurfaceInput { dem, grid_w, grid_h, extent_w_m, extent_h_m, no_data, drape }
}

/// TDD 1: Flat DEM (z = 50.0 m everywhere) produces zero fabricated peaks, river carving, or AOI box.
#[test]
fn flat_dem_produces_zero_synthetic_peaks_or_river_carving() {
    let dem = vec![50.0_f32; 64 * 64];
    let input = surface(&dem, 64, 64, 630.0, 630.0, Some(HGIS_DEM_NODATA_VAL), None);
    let Some(mesh) = build_terrain_mesh(&input, TERRAIN3D_MAX_EDGE, 2.0) else {
        panic!("flat valid DEM must build a mesh");
    };
    assert!(mesh.mesh_z_max_m.abs() < 1e-6);
    for (i, &pos) in mesh.positions.iter().enumerate() {
        assert!(mesh.valid[i] && pos[2].abs() < 1e-6);
    }

    let buf = render_real_terrain3d(&input, &OrbitCamera3D::default(), 200, 140);
    let terrain_px: Vec<[u8; 4]> = buf
        .chunks_exact(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .filter(|&p| p != TERRAIN3D_PAPER_BG_RGBA)
        .collect();
    assert!(terrain_px.len() > 1000, "flat DEM must render visible pixels");
    let first = terrain_px[0];
    for &p in &terrain_px {
        for ch in 0..3 {
            let diff = (i16::from(p[ch]) - i16::from(first[ch])).abs();
            assert!(diff <= 1, "flat DEM must be uniform (no fake relief/river/AOI): {p:?} vs {first:?}");
        }
        assert!(!(p[0] > 200 && p[1] < 60 && p[2] < 60), "fabricated red AOI pixel: {p:?}");
    }
}

/// TDD 2 & C++ `test_terrain_3d.cpp:323-330`: all-NoData/NaN/empty DEM renders clean paper background.
#[test]
fn all_nodata_dem_renders_clean_paper_background_without_mountains() {
    let cam = OrbitCamera3D::default();
    let nd_explicit = vec![HGIS_DEM_NODATA_VAL; 16 * 16];
    let input_nd = surface(&nd_explicit, 16, 16, 150.0, 150.0, Some(HGIS_DEM_NODATA_VAL), None);
    assert!(build_terrain_mesh(&input_nd, TERRAIN3D_MAX_EDGE, 2.0).is_none());
    let buf_nd = render_real_terrain3d(&input_nd, &cam, 120, 80);
    assert_eq!(buf_nd.len(), 120 * 80 * 4);
    assert!(buf_nd.chunks_exact(4).all(|c| c == TERRAIN3D_PAPER_BG_RGBA));

    let nd_nan = vec![f32::NAN; 16 * 16];
    let input_nan = surface(&nd_nan, 16, 16, 150.0, 150.0, None, None);
    assert!(render_real_terrain3d(&input_nan, &cam, 80, 60)
        .chunks_exact(4)
        .all(|c| c == TERRAIN3D_PAPER_BG_RGBA));
    assert!(render_terrain3d_rgba(&vec![f64::NAN; 16 * 16], 16, 16, &cam, 80, 60)
        .chunks_exact(4)
        .all(|c| c == TERRAIN3D_PAPER_BG_RGBA));
}

/// TDD 3: Partial NoData hole skips touching triangles so clean background shows through.
#[test]
fn partial_nodata_hole_skips_touching_triangles_and_exposes_background() {
    let mut dem = vec![50.0_f32; 32 * 32];
    for r in 11..21 {
        for c in 11..21 {
            dem[r * 32 + c] = if r == 15 && c == 15 { f32::NAN } else { HGIS_DEM_NODATA_VAL };
        }
    }
    let tex = TerrainDrapeTexture { width: 4, height: 4, rgba: [30, 120, 45, 255].repeat(16) };
    let input = surface(&dem, 32, 32, 310.0, 310.0, Some(HGIS_DEM_NODATA_VAL), Some(&tex));
    let cam = OrbitCamera3D { yaw_deg: 0.0, pitch_deg: 65.0, zoom: 1.1, z_exaggeration: 1.0 };
    let (w, h) = (240_u32, 200_u32);
    let buf = render_real_terrain3d(&input, &cam, w, h);

    let Some(c_proj) = project_pt(&input, &cam, w, h, [0.0, 0.0, 0.0]) else {
        panic!("center point must project onto screen");
    };
    assert_eq!(
        pixel_at(&buf, w as usize, c_proj[0].round() as usize, c_proj[1].round() as usize),
        TERRAIN3D_PAPER_BG_RGBA
    );
    for pt in [[-110.0, 0.0, 0.0], [110.0, 0.0, 0.0], [0.0, -110.0, 0.0], [0.0, 110.0, 0.0]] {
        let Some(p) = project_pt(&input, &cam, w, h, pt) else {
            panic!("valid ring point {pt:?} must project");
        };
        let px = pixel_at(&buf, w as usize, p[0].round() as usize, p[1].round() as usize);
        assert_ne!(px, TERRAIN3D_PAPER_BG_RGBA);
        assert!(px[1] > px[0] && px[1] > px[2], "ring pixel must show draped green: {px:?}");
    }
}

/// TDD 4: 1/z perspective-correct UV drape on a strongly pitched (25 deg) 2-triangle quad.
/// Affine UV interpolation warps the horizontal seam by > 40 px; 1/z holds within <= 1.5 px.
#[test]
fn perspective_correct_inv_z_drape_maps_quadrant_cross_on_pitched_plane() {
    let dem = [0.0_f32; 4];
    let tex64 = make_quadrant_texture(64);
    let input = surface(&dem, 2, 2, 200.0, 200.0, None, Some(&tex64));
    let cam = OrbitCamera3D { yaw_deg: 0.0, pitch_deg: 25.0, zoom: 1.4, z_exaggeration: 1.0 };
    let (w, h) = (320_u32, 240_u32);
    let buf = render_real_terrain3d(&input, &cam, w, h);
    let Some(center) = project_pt(&input, &cam, w, h, [0.0, 0.0, 0.0]) else {
        panic!("plane center (u=0.5, v=0.5) must project");
    };
    let (cx, cy, wu) = (center[0], center[1], w as usize);

    let x_west = (cx - 24.0).round() as usize;
    let y_rb = (2..h as usize - 2)
        .find(|&y| {
            let p = pixel_at(&buf, wu, x_west, y);
            p != TERRAIN3D_PAPER_BG_RGBA && p[2] > p[0]
        })
        .unwrap_or_else(|| panic!("expected Red->Blue transition along x={x_west}"));
    assert!((y_rb as f64 - cy).abs() <= 1.5, "west seam y={y_rb} vs cy={cy:.1}");

    let x_east = (cx + 24.0).round() as usize;
    let y_gy = (2..h as usize - 2)
        .find(|&y| {
            let p = pixel_at(&buf, wu, x_east, y);
            p != TERRAIN3D_PAPER_BG_RGBA && p[0] > 120 && p[1] > 120 && p[2] < 80
        })
        .unwrap_or_else(|| panic!("expected Green->Yellow transition along x={x_east}"));
    assert!((y_gy as f64 - cy).abs() <= 1.5, "east seam y={y_gy} vs cy={cy:.1}");

    let y_north = (cy - 12.0).round() as usize;
    let x_rg = (2..wu - 2)
        .find(|&x| {
            let p = pixel_at(&buf, wu, x, y_north);
            p != TERRAIN3D_PAPER_BG_RGBA && p[1] > p[0]
        })
        .unwrap_or_else(|| panic!("expected Red->Green transition along y={y_north}"));
    assert!((x_rg as f64 - cx).abs() <= 1.5, "north seam x={x_rg} vs cx={cx:.1}");

    let tex2 = make_quadrant_texture(2);
    let buf2 = render_real_terrain3d(&TerrainSurfaceInput { drape: Some(&tex2), ..input }, &cam, w, h);
    let quad_pts = [[-50.0, 50.0, 0.0], [50.0, 50.0, 0.0], [-50.0, -50.0, 0.0], [50.0, -50.0, 0.0]];
    for (label, b) in [("64x64", &buf), ("2x2", &buf2)] {
        let px: Vec<[u8; 4]> = quad_pts
            .iter()
            .map(|&pt| {
                let p = project_pt(&input, &cam, w, h, pt)
                    .unwrap_or_else(|| panic!("quad point {pt:?} must project"));
                pixel_at(b, wu, p[0].round() as usize, p[1].round() as usize)
            })
            .collect();
        assert!(px[0][0] > px[0][1] && px[0][0] > px[0][2], "{label} NW Red: {:?}", px[0]);
        assert!(px[1][1] > px[1][0] && px[1][1] > px[1][2], "{label} NE Green: {:?}", px[1]);
        assert!(px[2][2] > px[2][0] && px[2][2] > px[2][1], "{label} SW Blue: {:?}", px[2]);
        assert!(px[3][0] > px[3][2] && px[3][1] > px[3][2], "{label} SE Yellow: {:?}", px[3]);
    }
}

/// TDD 5 & C++ `test_terrain_3d.cpp:133-141`, `:571-576`: max_edge=160, aspect ratio, FOV=50 deg.
#[test]
fn max_edge_160_aspect_ratio_and_fov_50_deg_parity() {
    assert_eq!(TERRAIN3D_MAX_EDGE, 160);
    assert!((TERRAIN3D_FOV_DEG - 50.0).abs() < 1e-6);

    let dem_rect = vec![100.0_f32; 320 * 160];
    let rect_in = surface(&dem_rect, 320, 160, 3200.0, 1600.0, None, None);
    let Some(mesh) = build_terrain_mesh(&rect_in, TERRAIN3D_MAX_EDGE, 1.0) else {
        panic!("320x160 DEM must build mesh");
    };
    assert_eq!((mesh.cols, mesh.rows), (160, 80));
    assert!((mesh.positions[0][0] + 1600.0).abs() < 1e-9 && (mesh.positions[0][1] - 800.0).abs() < 1e-9);
    let last = mesh.positions[mesh.positions.len() - 1];
    assert!((last[0] - 1600.0).abs() < 1e-9 && (last[1] + 800.0).abs() < 1e-9);

    let expected_w = 2.0 * 100.0 * (25.0_f64.to_radians()).tan();
    assert!((visible_width_at_target(100.0, 1000, 1000) - expected_w).abs() < 1e-6);
    let inv_d = distance_for_visible_width(visible_width_at_target(120.0, 1600, 1000), 1600, 1000);
    assert!((inv_d - 120.0).abs() < 1e-6);

    let cam = OrbitCamera3D { yaw_deg: 0.0, pitch_deg: 45.0, zoom: 1.0, z_exaggeration: 1.0 };
    let sq = surface(&[0.0_f32; 4], 2, 2, 200.0, 200.0, None, None);
    let (Some(p0), Some(px)) = (
        project_pt(&sq, &cam, 200, 200, [0.0, 0.0, 0.0]),
        project_pt(&sq, &cam, 200, 200, [50.0, 0.0, 0.0]),
    ) else {
        panic!("FOV test points must project");
    };
    let expected_dx = 50.0 * (200.0 / (2.0 * (25.0_f64.to_radians()).tan())) / p0[2];
    assert!(((px[0] - p0[0]) - expected_dx).abs() < 1e-4, "projected dx must match FOV=50 deg");
}

/// TDD 5 (determinism) & C++ `test_terrain_3d.cpp:94-110`, `:209-227`, `:332-383`.
#[test]
fn deterministic_render_and_cpp_shading_texture_detail_parity() {
    let dem: Vec<f32> = (0..64).map(|i| ((i % 8) * 4 + (i / 8)) as f32).collect();
    let tex_gray = TerrainDrapeTexture { width: 8, height: 8, rgba: [180, 180, 180, 255].repeat(64) };
    let input = surface(&dem, 8, 8, 80.0, 80.0, None, Some(&tex_gray));
    let Some(mesh) = build_terrain_mesh(&input, 16, 2.0) else {
        panic!("8x8 ramp DEM must build mesh");
    };
    assert!((mesh.mesh_z_max_m - 70.0).abs() < 1e-5);

    let cam = OrbitCamera3D { yaw_deg: 35.0, pitch_deg: 42.0, zoom: 1.0, z_exaggeration: 2.0 };
    let buf_a = render_real_terrain3d(&input, &cam, 180, 130);
    assert_eq!(buf_a, render_real_terrain3d(&input, &cam, 180, 130), "must be deterministic");

    let (mut paper, mut terrain, mut sum, mut gmin, mut gmax) = (0usize, 0usize, 0u64, 255u8, 0u8);
    for c in buf_a.chunks_exact(4) {
        if c == TERRAIN3D_PAPER_BG_RGBA {
            paper += 1;
        } else {
            let g = ((u16::from(c[0]) + u16::from(c[1]) + u16::from(c[2])) / 3) as u8;
            terrain += 1;
            sum += u64::from(g);
            gmin = gmin.min(g);
            gmax = gmax.max(g);
        }
    }
    assert!(paper > 100 && terrain > 500 && (sum as f64 / terrain as f64) > 135.0 && gmax - gmin < 70);

    let mut check = vec![0_u8; 16 * 16 * 4];
    for y in 0..16 {
        for x in 0..16 {
            let col = if ((x / 4) + (y / 4)) % 2 == 1 { [220, 40, 40, 255] } else { [40, 40, 220, 255] };
            check[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4].copy_from_slice(&col);
        }
    }
    let tex_chk = TerrainDrapeTexture { width: 16, height: 16, rgba: check };
    let out = render_real_terrain3d(&surface(&[0.0_f32; 4], 2, 2, 24.0, 24.0, None, Some(&tex_chk)), &cam, 96, 96);
    let distinct: HashSet<[u8; 3]> = out.chunks_exact(4).map(|c| [c[0], c[1], c[2]]).collect();
    assert!(distinct.len() > 8, "draped texture must keep bilinear detail, got {}", distinct.len());
}
