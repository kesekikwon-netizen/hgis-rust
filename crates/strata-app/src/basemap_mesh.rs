//! 3857 타일을 작업 좌표계(TM) 화면에 **이음매 없이** 펴서 그린다.
//!
//! 사용자 지적(2026-11-12): 위성·지적이 「갖다 붙여놓은 것 같이 지저분하다」.
//! 3857 타일은 TM(EPSG:5187/5186)에서 자오선 수렴각(≈ Δλ·sin φ, 춘천·5187 에서 약 0.8°)만큼
//! 기운 사각형이다. 예전에는 두 모서리만 변환해 축에 나란한 사각형으로 그려 이웃 타일 사이에
//! 2~4px 흰 줄과 어긋남이 생겼다. C++ 은 QGIS 가 래스터를 재투영해 그리므로 틈이 없다.
//!
//! 여기서는 타일을 격자 메시로 나눠 꼭짓점마다 따로 변환한다. 꼭짓점은 **전역 타일 좌표**
//! (tx + i/n)에서 계산하므로 이웃 타일의 경계 꼭짓점이 비트까지 같다.

use eframe::egui::{self, Color32, Pos2, Rect};
use strata_engine::Transformer;
use strata_geo::crs_transform::TmParams;
use strata_types::crs::WorkCrs;

use crate::basemap_paint::TileView;
use crate::basemap_tiles::{
    korea_grid_point_5179, korea_tile_of_5179, lon_lat_to_tile, tile_point_lon_lat, TileGrid,
};

/// 타일 한 변을 나누는 칸 수. 넓은 타일(낮은 줌)에서도 TM 곡률을 따라가게 한다.
pub const TILE_MESH_STEPS: usize = 4;

const fn grid_src_epsg(grid: TileGrid) -> u32 {
    match grid {
        TileGrid::WebMercator => 4326,
        TileGrid::Korea5179 => 5179,
    }
}

/// Verifies the legacy `&TmParams` compatibility parameter matches `view.work_crs` so mismatched
/// or non-finite parameters fail closed instead of silently projecting in the wrong belt.
pub(crate) fn params_match_work_crs(params: &TmParams, crs: WorkCrs) -> bool {
    let Some(expected) = TmParams::for_crs(crs.into()) else {
        return false;
    };
    params.lon0_deg.to_bits() == expected.lon0_deg.to_bits()
        && params.lat0_deg.to_bits() == expected.lat0_deg.to_bits()
        && params.k0.to_bits() == expected.k0.to_bits()
        && params.false_e.to_bits() == expected.false_e.to_bits()
        && params.false_n.to_bits() == expected.false_n.to_bits()
}

/// 타일 (z, tx, ty) 의 메시 꼭짓점(화면 좌표). 북→남 행, 서→동 열 순서로 (STEPS+1)² 개.
#[must_use]
pub fn tile_mesh_points(
    view: &TileView,
    params: &TmParams,
    rect: Rect,
    z: u8,
    tx: u32,
    ty: u32,
) -> Option<Vec<Pos2>> {
    tile_grid_points(view, params, rect, z, tx, ty, TILE_MESH_STEPS)
}

/// The same grid with `n` cells along a side (a tile on the rim of a clip circle uses a finer one).
#[must_use]
pub fn tile_grid_points(
    view: &TileView,
    params: &TmParams,
    rect: Rect,
    z: u8,
    tx: u32,
    ty: u32,
    n: usize,
) -> Option<Vec<Pos2>> {
    tile_grid_points_in(TileGrid::WebMercator, view, params, rect, (z, tx, ty), n)
}

/// Projects a tile grid (`WebMercator`: EPSG:4326 -> work CRS, `Korea5179`: EPSG:5179 -> work CRS)
/// using a caller-hoisted PROJ `Transformer`.
#[must_use]
pub(crate) fn tile_grid_points_with(
    grid: TileGrid,
    view: &TileView,
    to_work: &Transformer,
    rect: Rect,
    tile: (u8, u32, u32),
    n: usize,
) -> Option<Vec<Pos2>> {
    if n == 0 {
        return None;
    }
    let (z, tx, ty) = tile;
    let mut pts = Vec::with_capacity((n + 1) * (n + 1));
    for j in 0..=n {
        for i in 0..=n {
            let fx = f64::from(tx) + i as f64 / n as f64;
            let fy = f64::from(ty) + j as f64 / n as f64;
            let src = match grid {
                TileGrid::WebMercator => {
                    let (lon, lat) = tile_point_lon_lat(z, fx, fy);
                    if !lon.is_finite() || !lat.is_finite() {
                        return None;
                    }
                    [lon, lat]
                }
                TileGrid::Korea5179 => korea_grid_point_5179(z, fx, fy)?,
            };
            let m = to_work.transform(src).ok()?;
            if !m[0].is_finite() || !m[1].is_finite() {
                return None;
            }
            let pos = view.meters_to_screen(rect, m);
            if !pos.x.is_finite() || !pos.y.is_finite() {
                return None;
            }
            pts.push(pos);
        }
    }
    Some(pts)
}

/// The mesh of a tile of any grid (`tile`: level, column, row), `n` cells along a side.
/// Uses PROJ (`strata_engine::Transformer`, thread-local cached); `params` is checked against
/// `view.work_crs` to preserve compatibility with out-of-scope callers.
#[must_use]
pub fn tile_grid_points_in(
    grid: TileGrid,
    view: &TileView,
    params: &TmParams,
    rect: Rect,
    tile: (u8, u32, u32),
    n: usize,
) -> Option<Vec<Pos2>> {
    if !params_match_work_crs(params, view.work_crs) {
        return None;
    }
    let to_work = Transformer::new(grid_src_epsg(grid), view.work_crs.epsg_code()).ok()?;
    tile_grid_points_with(grid, view, &to_work, rect, tile, n)
}

/// 메시를 텍스처로 칠한다. `uv` 는 텍스처에서 쓸 부분이다(전체면 0..1).
pub fn paint_tile_mesh(
    painter: &egui::Painter,
    texture: egui::TextureId,
    pts: &[Pos2],
    uv: Rect,
    tint: Color32,
) {
    let n = TILE_MESH_STEPS;
    let w = n + 1;
    if pts.len() != w * w {
        return;
    }
    let mut mesh = egui::Mesh::with_texture(texture);
    mesh.reserve_vertices(pts.len());
    mesh.reserve_triangles(2 * n * n);
    for j in 0..=n {
        for i in 0..=n {
            let u = uv.min.x + uv.width() * i as f32 / n as f32;
            let v = uv.min.y + uv.height() * j as f32 / n as f32;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: pts[j * w + i],
                uv: Pos2::new(u, v),
                color: tint,
            });
        }
    }
    let w32 = w as u32;
    for j in 0..n as u32 {
        for i in 0..n as u32 {
            let a = j * w32 + i;
            let c = a + w32;
            mesh.add_triangle(a, a + 1, c);
            mesh.add_triangle(a + 1, c + 1, c);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Paints a solid-colour overlay over the exact tile mesh geometry (`WHITE_UV`, untextured).
pub fn paint_tile_overlay(painter: &egui::Painter, pts: &[Pos2], color: Color32) {
    let white_uv = Rect::from_min_max(egui::epaint::WHITE_UV, egui::epaint::WHITE_UV);
    paint_tile_mesh(painter, egui::TextureId::default(), pts, white_uv, color);
}

/// 화면이 걸치는 타일 번호 범위 `(x0, y0, x1, y1)`.
#[must_use]
pub fn screen_tile_range(
    view: &TileView,
    params: &TmParams,
    rect: Rect,
    z: u8,
) -> Option<(u32, u32, u32, u32)> {
    screen_tile_range_in(TileGrid::WebMercator, view, params, rect, z)
}

/// Screen tile range `(x0, y0, x1, y1)` using a caller-hoisted PROJ `Transformer`
/// (`work_crs -> EPSG:4326` for `WebMercator`, `work_crs -> EPSG:5179` for `Korea5179`).
#[must_use]
pub(crate) fn screen_tile_range_with(
    grid: TileGrid,
    view: &TileView,
    to_grid: &Transformer,
    rect: Rect,
    z: u8,
) -> Option<(u32, u32, u32, u32)> {
    let corners = [
        view.screen_to_meters(rect, rect.left_top()),
        view.screen_to_meters(rect, rect.right_top()),
        view.screen_to_meters(rect, rect.left_bottom()),
        view.screen_to_meters(rect, rect.right_bottom()),
    ];
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for m in corners {
        if !m[0].is_finite() || !m[1].is_finite() {
            return None;
        }
        let [gx, gy] = to_grid.transform(m).ok()?;
        if !gx.is_finite() || !gy.is_finite() {
            return None;
        }
        min_x = min_x.min(gx);
        max_x = max_x.max(gx);
        min_y = min_y.min(gy);
        max_y = max_y.max(gy);
    }
    let box_corners = [(min_x, max_y), (max_x, max_y), (min_x, min_y), (max_x, min_y)];
    let mut x0 = u32::MAX;
    let mut y0 = u32::MAX;
    let mut x1 = 0_u32;
    let mut y1 = 0_u32;
    for (gx, gy) in box_corners {
        let (tx, ty) = match grid {
            TileGrid::WebMercator => lon_lat_to_tile(gx, gy, z),
            TileGrid::Korea5179 => korea_tile_of_5179(gx, gy, z)?,
        };
        x0 = x0.min(tx);
        y0 = y0.min(ty);
        x1 = x1.max(tx);
        y1 = y1.max(ty);
    }
    Some((x0, y0, x1, y1))
}

/// The same for any grid. A grid that stands askew to longitude and latitude (EPSG:5179) is asked at all
/// four corners of the box, so that no tile of the screen is left out.
#[must_use]
pub fn screen_tile_range_in(
    grid: TileGrid,
    view: &TileView,
    params: &TmParams,
    rect: Rect,
    z: u8,
) -> Option<(u32, u32, u32, u32)> {
    if !params_match_work_crs(params, view.work_crs) {
        return None;
    }
    let to_grid = Transformer::new(view.work_crs.epsg_code(), grid_src_epsg(grid)).ok()?;
    screen_tile_range_with(grid, view, &to_grid, rect, z)
}

/// 화면 가운데의 위도(EPSG:4326, 지적 줌 고르기에 쓴다). Returns `f64::NAN` on CRS/transform failure
/// so `cadastral_zoom_for` fails closed (`None`).
#[must_use]
pub fn screen_center_lat(view: &TileView, params: &TmParams, rect: Rect) -> f64 {
    if !params_match_work_crs(params, view.work_crs) {
        return f64::NAN;
    }
    let m = view.screen_to_meters(rect, rect.center());
    if !m[0].is_finite() || !m[1].is_finite() {
        return f64::NAN;
    }
    let Ok(to_wgs) = Transformer::new(view.work_crs.epsg_code(), 4326) else {
        return f64::NAN;
    };
    match to_wgs.transform(m) {
        Ok([lon, lat]) if lon.is_finite() && lat.is_finite() && (-90.0..=90.0).contains(&lat) => {
            lat
        }
        _ => f64::NAN,
    }
}
