//! Immutable viewport & layer snapshot builder for R7 GeoTIFF export
//! (`target/cpp-ref/src/core/MapGeoTiffExport.cpp:87-160`).

use std::path::{Path, PathBuf};

use strata_engine::{MAX_GEOTIFF_PIXELS, MAX_GEOTIFF_SIDE};
use strata_net::tile_fetcher::BasemapSource;
use strata_types::crs::CrsCode;
use strata_types::schema::LegendGroup;

use super::super::map_offscreen_render::{
    MapRenderSnapshot, PictureRenderItem, RefVectorRenderItem, TileRenderItem,
};
use super::super::map_offscreen_survey::{ExtraShapesSnapshot, SurveyRenderItem};
use crate::app_state::StrataAppState;
use crate::basemap_tiles::TileKind;
use crate::survey_paint_layers::{build_paint_layers_styled, paint_order};

/// Normalizes a path for canonical identity comparison even when the target does not exist yet.
pub(crate) fn canonical_cmp_key(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| {
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if let (Some(parent), Some(name)) = (abs.parent(), abs.file_name()) {
            if let Ok(cp) = std::fs::canonicalize(parent) {
                return cp.join(name);
            }
        }
        abs
    });
    let s = resolved.to_string_lossy();
    let normalized = if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        s.into_owned()
    };
    if cfg!(windows) {
        normalized.replace('/', "\\").to_ascii_lowercase()
    } else {
        normalized
    }
}

pub(crate) fn collect_source_rasters(app: &StrataAppState) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = app.pictures.layers.iter().map(|l| l.file.clone()).collect();
    for e in &app.left_layers.entries {
        if let Some(file) = app.ref_vectors.file_of(&e.layer_key) {
            out.push(file.to_path_buf());
        }
    }
    out
}

/// Returns true if `dest` matches any currently loaded raster/reference source path canonically.
#[must_use]
pub(crate) fn is_source_raster_path(app: &StrataAppState, dest: &Path) -> bool {
    let target = canonical_cmp_key(dest);
    collect_source_rasters(app)
        .iter()
        .any(|src| canonical_cmp_key(src) == target)
}

fn is_entry_visible(app: &StrataAppState, label_ko: &str) -> bool {
    app.home_map.real_survey.is_layer_visible(label_ko)
}

pub(crate) fn has_exportable_layers(app: &StrataAppState) -> bool {
    let has_visible_entry = app.left_layers.entries.iter().any(|e| {
        if !is_entry_visible(app, &e.label_ko) {
            return false;
        }
        e.group != LegendGroup::Basemap
            || !matches!(app.home_map.active_basemap, BasemapSource::VworldCadastralWms)
    });
    let has_extra = !app.home_map.real_survey.survey_rings.is_empty()
        || !app.home_map.real_survey.trenches.is_empty()
        || !app.home_map.real_survey.cadastral_parcels.is_empty()
        || !app.home_map.real_survey.heritage_polys.is_empty();
    has_visible_entry || has_extra
}

/// Captures an immutable snapshot of the current map viewport and visible layers for offscreen rendering.
pub(crate) fn build_map_export_snapshot(
    app: &StrataAppState,
    dpi: f32,
) -> Result<MapRenderSnapshot, String> {
    if !dpi.is_finite() || dpi <= 0.0 {
        return Err("해상도(DPI)가 올바르지 않습니다.".to_owned());
    }
    let vp = app.home_map.viewport;
    let [sw, sh] = vp.screen_size_px;
    if !sw.is_finite() || !sh.is_finite() || sw <= 0.0 || sh <= 0.0 {
        return Err("현재 지도 화면 크기가 올바르지 않아 GeoTIFF를 내보낼 수 없습니다.".to_owned());
    }
    let scale = f64::from(dpi) / 96.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let width = (sw * scale).round() as usize;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let height = (sh * scale).round() as usize;
    if width == 0
        || height == 0
        || width > MAX_GEOTIFF_SIDE
        || height > MAX_GEOTIFF_SIDE
        || (width as u64).saturating_mul(height as u64) > MAX_GEOTIFF_PIXELS
    {
        return Err("지도 영상은 한 변 8,192픽셀, 총 3,200만 픽셀 이내여야 합니다.".to_owned());
    }
    let extent = vp.world_bbox();
    #[allow(clippy::cast_precision_loss)]
    let px_w = (extent[2] - extent[0]) / width as f64;
    #[allow(clippy::cast_precision_loss)]
    let px_h = (extent[3] - extent[1]) / height as f64;
    if !(px_w.is_finite() && px_h.is_finite() && px_w > 0.0 && px_h > 0.0) {
        return Err("현재 지도 범위가 올바르지 않습니다.".to_owned());
    }
    let geo_transform = [extent[0], px_w, 0.0, extent[3], 0.0, -px_h];
    let work_code = CrsCode::from(app.work_crs);
    let work_epsg = work_code.epsg_number();

    let mut tiles = Vec::new();
    let mut pictures = Vec::new();
    let mut ref_vectors = Vec::new();
    for entry in app.left_layers.entries.iter().rev() {
        if !is_entry_visible(app, &entry.label_ko) {
            continue;
        }
        if entry.group == LegendGroup::Basemap {
            let kind = match app.home_map.active_basemap {
                BasemapSource::VworldSatellite => Some(TileKind::Satellite),
                BasemapSource::VworldBase => Some(TileKind::Base),
                BasemapSource::Daedongyeojido => Some(TileKind::Daedongyeojido),
                BasemapSource::History1919 => Some(TileKind::History1919),
                BasemapSource::VworldCadastralWms => None,
            };
            if let Some(k) = kind {
                tiles.push(TileRenderItem { kind: k, opacity: entry.opacity * app.home_map.basemap_opacity });
            }
        } else if let Some(rt) = crate::ref_tile_layers::ref_tile_layer(&entry.layer_key) {
            tiles.push(TileRenderItem { kind: rt.kind, opacity: entry.opacity });
        }
        if let Some(pic) = app.pictures.layers.iter().find(|l| l.key == entry.layer_key && !l.align_pending) {
            pictures.push(PictureRenderItem {
                file: pic.file.clone(),
                size: pic.size,
                transform: pic.transform,
                source_epsg: pic.source_epsg,
                knock_out_white: pic.knock_out_white,
                brightness: pic.brightness,
                opacity: entry.opacity,
            });
        }
        if let Some(spec) = app.ref_vectors.spec_of(&entry.layer_key) {
            ref_vectors.push(RefVectorRenderItem { spec: spec.clone(), opacity: entry.opacity });
        }
    }

    let paint_layers = build_paint_layers_styled(
        &app.survey_tables,
        work_code,
        &app.home_map.real_survey.label_views,
        &app.home_map.real_survey.layer_styles,
    );
    let order = paint_order(&app.left_layers.entries, &paint_layers);
    let mut survey = Vec::new();
    for idx in order {
        let layer = &paint_layers[idx];
        let Some(entry) = app.left_layers.entries.iter().find(|e| e.layer_key == layer.table) else {
            continue;
        };
        if !is_entry_visible(app, &entry.label_ko) {
            continue;
        }
        let show_labels = app
            .home_map
            .real_survey
            .label_visible
            .get(&entry.label_ko)
            .copied()
            .unwrap_or(true);
        let label_size_pt = app
            .home_map
            .real_survey
            .label_views
            .get(&layer.table)
            .and_then(|v| v.size_tenths)
            .map_or(0.0, |t| f32::from(t) * 0.1);
        survey.push(SurveyRenderItem {
            layer: layer.clone(),
            base_style: layer.style,
            opacity: entry.opacity,
            show_labels,
            label_size_pt,
        });
    }

    let rs = &app.home_map.real_survey;
    let extra = ExtraShapesSnapshot {
        survey_rings: rs.survey_rings.clone(),
        trenches: rs.trenches.iter().map(|t| t.ring.clone()).collect(),
        cadastral: rs.cadastral_parcels.iter().map(|p| p.ring.clone()).collect(),
        heritage: rs.heritage_polys.iter().map(|h| h.ring.clone()).collect(),
        distance_rings: rs.distance_rings.values().flat_map(|r| r.lines.clone()).collect(),
    };

    Ok(MapRenderSnapshot {
        width,
        height,
        dpi,
        work_epsg,
        extent,
        geo_transform,
        tiles,
        pictures,
        ref_vectors,
        survey,
        extra,
        source_rasters: collect_source_rasters(app),
    })
}
