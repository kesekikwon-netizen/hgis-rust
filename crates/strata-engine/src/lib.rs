//! 엔진 연결부 — C++ 앱(QGIS)이 쓰는 것과 같은 엔진을 붙이는 유일한 크레이트.
//!
//! - 좌표 변환 = PROJ(georust `proj` 0.31, 소스 빌드 PROJ 9.6.2). QGIS `QgsCoordinateTransform` 처럼
//!   `proj_create_crs_to_crs` 뒤 `proj_normalize_for_visualization`(x = 경도·동, y = 위도·북).
//! - 도형 검사·고치기 = GEOS(georust `geos` 11.3, 정적 빌드 GEOS 3.15.1). QGIS `isGeosValid`·
//!   `makeValid()`(linework, keepCollapsed = false)와 같은 GEOS 함수.
//!
//! 다른 크레이트는 proj·geos 를 직접 쓰지 않고 이 크레이트의 함수만 부른다. 판 고정도 여기에 있다.

#![forbid(unsafe_code)]

mod crs;
mod crs_box;
#[cfg(feature = "gdal")]
mod contour_dxf;
#[cfg(feature = "gdal")]
mod contour_files;
#[cfg(feature = "gdal")]
mod dem_landform;
#[cfg(feature = "gdal")]
mod dem_raster;
#[cfg(feature = "gdal")]
mod dxf_lines;
#[cfg(feature = "gdal")]
mod dxf_shapes;
#[cfg(feature = "gdal")]
mod elevation;
mod geom;
mod geom_wkt;
#[cfg(feature = "gdal")]
mod gpkg_layers;
#[cfg(feature = "gdal")]
mod hillshade_file;
#[cfg(feature = "gdal")]
mod map_geotiff;
#[cfg(feature = "gdal")]
mod picture;
#[cfg(feature = "gdal")]
mod raster_alignment;
mod rings;
mod scope;
mod surface;
#[cfg(feature = "gdal")]
mod submit_shp;
#[cfg(feature = "gdal")]
mod submit_shp_names;
#[cfg(feature = "gdal")]
mod vector_table;

pub use crs::{area_of_use, Transformer};
#[cfg(feature = "gdal")]
pub use contour_dxf::read_dxf_survey_points;
#[cfg(feature = "gdal")]
pub use contour_files::{write_contour_package, ContourOutput};
#[cfg(feature = "gdal")]
pub use dem_landform::{build_dem_landform_gpkg, LandformClass, LANDFORM_CLASSES};
#[cfg(feature = "gdal")]
pub use dem_raster::{read_float_band, read_float_window, slope_degrees, DemGrid, DemRasterInfo};
#[cfg(feature = "gdal")]
pub use dxf_lines::{dxf_layer_extents, read_dxf_lines, DxfFacts, DxfLayerExtent, DxfLine, DxfShape};
#[cfg(feature = "gdal")]
pub use dxf_shapes::{decode_cad_text, insunits_scale, read_dxf_features, DxfFeatures, DxfPoint, DxfPolygon};
#[cfg(feature = "gdal")]
pub use elevation::{check_elevation_file, read_elevation_grid, ElevationGrid};
#[cfg(feature = "gdal")]
pub use gpkg_layers::{list_gpkg_layers, list_gpkg_layers_fast, GpkgLayerInfo};
#[cfg(feature = "gdal")]
pub use hillshade_file::{
    hillshade_output_path, run_hillshade_file, try_hillshade_output_path, HillshadeMode,
    HillshadeOptions,
};
#[cfg(feature = "gdal")]
pub use map_geotiff::{write_map_geotiff, MapGeoTiffSpec, MAX_GEOTIFF_PIXELS, MAX_GEOTIFF_SIDE};
#[cfg(feature = "gdal")]
pub use picture::{picture_info, read_picture, PictureInfo};
#[cfg(feature = "gdal")]
pub use raster_alignment::{create_aligned_raster, AlignedRaster};
pub use geom::{make_valid_polygon_parts, normalized_wkt, polygon_area, polygon_is_valid, polygon_perimeter, PolygonRings};
pub use geom_wkt::{
    dissolve_polygons_wkt, reproject_polygon_wkt, union_area, wkt_area, wkt_is_valid, wkt_length,
    wkt_point_relation, SurveyArea,
};
pub use rings::{distance_rings, ring_label_points};
pub use scope::{Scope, ScopeTest};
pub use surface::{point_on_surface, polygons_area};
#[cfg(feature = "gdal")]
pub use vector_table::{read_shapefile, read_shapefile_within, shapefile_extent, shapefile_facts, shapefile_holds_points};
#[cfg(feature = "gdal")]
pub use vector_table::{append_to_table, read_table, read_table_within, table_facts, write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableFacts, TableLayout};
#[cfg(feature = "gdal")]
pub use submit_shp::{
    convert_layer_to_shp_5179, export_layer_to_epsg5179_shp,
    export_layer_to_epsg5179_shp_cancellable, export_memory_layer_to_epsg5179_shp,
    export_memory_layer_to_epsg5179_shp_cancellable, install_submit_proj_db, normalized_path_key,
    set_gdal_proj_search_paths, shapefile_has_valid_srs, write_submit_shapefiles, MemoryFeature,
    MemoryFieldDef, MemoryFieldKind, MemoryGeomType, MemoryLayerExport, MemoryValue,
    ShpLayerReport, SubmitEncoding, SubmitSource, TargetLockGuard, SUBMIT_KEYS,
};

/// 엔진 오류(PROJ·GEOS 가 돌려준 글).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineError(pub String);

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EngineError {}

impl From<geos::Error> for EngineError {
    fn from(e: geos::Error) -> Self {
        Self(e.to_string())
    }
}

#[cfg(feature = "gdal")]
fn towgs84_params(srs: &gdal::spatial_ref::SpatialRef) -> Option<[f64; 7]> {
    let mut vals = [0.0_f64; 7];
    let mut found = false;
    for (i, slot) in vals.iter_mut().enumerate() {
        if let Ok(Some(raw)) = srs.get_attr_value("TOWGS84", i) {
            if let Ok(parsed) = raw.parse::<f64>() {
                *slot = parsed;
                found = true;
            }
        }
    }
    found.then_some(vals)
}

#[cfg(feature = "gdal")]
fn is_known_korean_bessel_towgs84(v: &[f64; 7], semi_major: f64) -> bool {
    if (semi_major - 6_377_397.155).abs() > 1.0 {
        return false;
    }
    const KNOWN: [[f64; 7]; 4] = [
        [-115.80, 474.99, 674.11, 1.16, -2.31, -1.63, 6.43],
        [-115.80, 474.99, 674.11, -1.16, 2.31, 1.63, 6.43],
        [-145.907, 505.034, 685.756, -1.162, 2.347, 1.592, 6.342],
        [-145.907, 505.034, 685.756, 1.162, -2.347, -1.592, 6.342],
    ];
    KNOWN.iter().any(|k| v.iter().zip(k).all(|(a, b)| (a - b).abs() <= 0.05))
}

#[cfg(feature = "gdal")]
fn same_tm_params(a: &gdal::spatial_ref::SpatialRef, b: &gdal::spatial_ref::SpatialRef) -> bool {
    let close = |x: f64, y: f64| (x - y).abs() <= 1e-6 * x.abs().max(y.abs()).max(1.0);
    if a.is_projected() != b.is_projected() || a.is_geographic() != b.is_geographic() {
        return false;
    }
    let (Ok(a_sm), Ok(b_sm)) = (a.semi_major(), b.semi_major()) else { return false };
    let (Ok(a_smin), Ok(b_smin)) = (a.semi_minor(), b.semi_minor()) else { return false };
    if !close(a_sm, b_sm) {
        return false;
    }
    let inv_flat = |sm: f64, smin: f64| {
        if (sm - smin).abs() <= 1e-12 { 0.0 } else { sm / (sm - smin) }
    };
    if !close(inv_flat(a_sm, a_smin), inv_flat(b_sm, b_smin)) {
        return false;
    }
    let (a_u, b_u) = (a.linear_units(), b.linear_units());
    if !(a_u.is_finite() && b_u.is_finite() && a_u > 0.0 && b_u > 0.0 && close(a_u, b_u)) {
        return false;
    }
    let pm = |s: &gdal::spatial_ref::SpatialRef| {
        s.get_attr_value("PRIMEM", 1)
            .ok()
            .flatten()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    if !close(pm(a), pm(b)) {
        return false;
    }
    match (towgs84_params(a), towgs84_params(b)) {
        (Some(av), Some(bv)) if !av.iter().zip(bv).all(|(&x, y)| close(x, y)) => return false,
        (Some(v), None) if v.iter().any(|&x| x.abs() > 1e-6) && !is_known_korean_bessel_towgs84(&v, b_sm) => return false,
        (None, Some(v)) if v.iter().any(|&x| x.abs() > 1e-6) && !is_known_korean_bessel_towgs84(&v, a_sm) => return false,
        _ => {}
    }
    for param in [
        "central_meridian",
        "latitude_of_origin",
        "scale_factor",
        "false_easting",
        "false_northing",
    ] {
        match (a.get_proj_param(param), b.get_proj_param(param)) {
            (Ok(Some(x)), Ok(Some(y))) if close(x, y) => {}
            (Ok(None), Ok(None)) => {}
            _ => return false,
        }
    }
    true
}

/// Reads an EPSG code from a GDAL `SpatialRef` without modifying it; falls back to
/// `auto_identify_epsg()`, `from_esri`, and GDAL/PROJ equivalence matching against
/// standard Korean/global CRSs when `.prj` omits `AUTHORITY["EPSG",...]`.
#[cfg(feature = "gdal")]
pub(crate) fn spatial_ref_epsg(srs: &gdal::spatial_ref::SpatialRef) -> Option<u32> {
    use gdal::spatial_ref::SpatialRef;
    const KNOWN_EPSG: [u32; 23] = [
        5185, 5186, 5187, 5188, 5179, 5173, 5174, 5175, 5176, 5177, 5178, 5180, 5181, 5182, 5183,
        5184, 2096, 2097, 2098, 4326, 3857, 32651, 32652,
    ];
    let read = |s: &SpatialRef| {
        (s.auth_name().as_deref() == Some("EPSG"))
            .then(|| s.auth_code().ok())
            .flatten()
            .and_then(|code| u32::try_from(code).ok())
            .filter(|&code| code > 0)
    };
    if let Some(code) = read(srs) {
        return Some(code);
    }
    let mut cloned = srs.clone();
    let _ = cloned.auto_identify_epsg();
    if let Some(code) = read(&cloned) {
        return Some(code);
    }
    let mut probes = vec![cloned];
    if let Ok(wkt) = srs.to_wkt() {
        let trimmed = wkt.trim();
        if !trimmed.is_empty() {
            if let Ok(mut esri) = SpatialRef::from_esri(trimmed) {
                let _ = esri.auto_identify_epsg();
                if let Some(code) = read(&esri) {
                    return Some(code);
                }
                probes.push(esri);
            }
        }
    }
    for probe in &probes {
        let probe_name = probe.name();
        for code in KNOWN_EPSG {
            if let Ok(cand) = SpatialRef::from_epsg(code) {
                let params_match = same_tm_params(probe, &cand);
                let same_named = probe_name.is_some() && probe_name == cand.name() && params_match;
                if (*probe == cand && params_match) || same_named {
                    return Some(code);
                }
            }
        }
    }
    None
}

/// Resolves an OGC WKT or ESRI `.prj` definition string to a known EPSG code via GDAL/PROJ.
#[cfg(feature = "gdal")]
pub fn wkt_to_epsg(wkt: &str) -> Option<u32> {
    use gdal::spatial_ref::SpatialRef;
    let trimmed = wkt.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(srs) = SpatialRef::from_wkt(trimmed) {
        if let Some(code) = spatial_ref_epsg(&srs) {
            return Some(code);
        }
    }
    if let Ok(srs) = SpatialRef::from_esri(trimmed) {
        if let Some(code) = spatial_ref_epsg(&srs) {
            return Some(code);
        }
    }
    None
}

#[cfg(all(test, feature = "gdal"))]
#[path = "spatial_ref_epsg_tests.rs"]
mod spatial_ref_epsg_tests;
