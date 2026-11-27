//! Static specifications of online reference tile layers (대동여지도, 지형맵, 1919 지형도).

use crate::basemap_tiles::TileKind;

use super::history;

/// One online reference tile layer.
pub(crate) struct RefTileLayer {
    /// `layer_key` of its legend row.
    pub(crate) key: &'static str,
    /// Legend title as in C++ (`BasemapOps.cpp:1566`).
    pub(crate) title: &'static str,
    pub(crate) kind: TileKind,
    /// Deepest zoom asked of the service; a closer view stretches those tiles.
    pub(crate) max_zoom: u8,
    /// Radius of the circle around the survey area, in metres of the work CRS plane (its scale error over
    /// this distance is far below the width of a tile).
    pub(crate) radius_m: f64,
    /// Status text after the command.
    pub(crate) added_text: &'static str,
    /// Status text when no survey area is drawn (modelled on `MainWindowCadastral.cpp:114`).
    pub(crate) needs_area_text: &'static str,
    /// What the command does to the view.
    pub(crate) on_add: ViewOnAdd,
}

/// What adding a layer does to the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewOnAdd {
    /// The whole circle in view, the survey area in the middle (a small-scale map such as 대동여지도).
    FrameCircle,
    /// The view stays, except that a view centred outside the circle (it would show nothing of the map) is
    /// moved onto the survey area at its scale. Not the C++ rule: addXyzBasemap zooms to 1:10,000 around the
    /// view centre when the view is smaller-scale than 1:80,000 (`BasemapOps.cpp:961-972`).
    Keep,
}

/// 대동여지도 (1861). The picture of the service has the resolution of zoom 12 (about 30 m per pixel in
/// Korea): a zoom-15 tile fetched on 2026-11-15 was made of 8-pixel blocks. Deeper tiles add requests, no detail.
pub(crate) const DAEDONGYEOJIDO: RefTileLayer = RefTileLayer {
    key: "ref_daedongyeojido",
    title: "대동여지도",
    kind: TileKind::Daedongyeojido,
    max_zoom: 12,
    radius_m: 100_000.0,
    added_text: "대동여지도를 올렸습니다. 조사구역에서 반경 100km 안에 보입니다.",
    needs_area_text: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 100km 안의 대동여지도를 올립니다.",
    on_add: ViewOnAdd::FrameCircle,
};

/// 지형맵 — OpenTopoMap, zoom 5 to 17 (`BasemapOps.cpp:1580-1590`); the ribbon button 「지형」
/// (`MainWindowRibbon.cpp:369-377`, `MainWindowOverlay.cpp:239-267`).
pub(crate) const TERRAIN_MAP: RefTileLayer = RefTileLayer {
    key: "ref_terrain_map",
    title: "지형맵",
    kind: TileKind::Terrain,
    max_zoom: 17,
    radius_m: 100_000.0,
    added_text: "지형맵을 올렸습니다. 다시 누르면 숨깁니다.",
    needs_area_text: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 100km 안의 지형맵을 올립니다.",
    on_add: ViewOnAdd::Keep,
};

pub(super) const REF_TILE_LAYERS: [&RefTileLayer; 3] = [&DAEDONGYEOJIDO, &TERRAIN_MAP, &history::MAP_1919];

/// The reference tile layer whose legend row has this `layer_key`.
pub(crate) fn ref_tile_layer(key: &str) -> Option<&'static RefTileLayer> {
    REF_TILE_LAYERS.iter().copied().find(|l| l.key == key)
}
