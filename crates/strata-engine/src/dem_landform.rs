//! Offline DEM-based geomorphological landform classification (`지형분류(DEM 분석)`).
//!
//! Combines Horn (1981) 3x3 slope (`crate::dem_raster::slope_degrees`) and Weiss (2001)
//! Topographic Position Index (`dem_landform_tpi.rs`) into 6 landform classes stored as an
//! `EPSG:5186` GeoPackage (1 connected polygon per row for map, drawing, vector PDF, and legend).

use std::path::{Path, PathBuf};

use gdal::raster::{reproject, GdalDataType};
use gdal::spatial_ref::{AxisMappingStrategy, SpatialRef};
use gdal::{Dataset, DriverManager};

use crate::dem_raster::{slope_degrees, DemGrid, DemRasterInfo};
use crate::elevation::{opened, NO_DATA};
use crate::{polygon_area, write_new_table, Cell, ColumnKind, EngineError, Row, Scope, ShapeKind, Shapes, TableLayout};

#[path = "dem_landform_poly.rs"]
mod poly;
#[path = "dem_landform_tpi.rs"]
mod tpi;
#[cfg(test)]
#[path = "dem_landform_tests.rs"]
mod tests;

/// EPSG code of the stored landform GeoPackage (`EPSG:5186`, matching Strata reference maps).
pub const STORED_EPSG: u32 = 5186;
/// Minimum polygon area (m^2) to display an inline map label (`soil_prepare::LABEL_MIN_AREA`).
const LABEL_MIN_AREA: f64 = 40_000.0;
/// Maximum grid width/height in cells to bound memory (< 2 MB) and vectorization latency (< 50 ms).
const MAX_ANALYSIS_SIDE: f64 = 384.0;
/// Target unpadded grid span in cells before TPI border padding.
const TARGET_SPAN_CELLS: f64 = 320.0;

/// Metadata for one of the 6 DEM landform classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LandformClass {
    pub code: u8,
    pub legend: &'static str,
    pub short_label: &'static str,
    pub color_hex: &'static str,
    pub rank: i64,
}

/// Ordered from lowland/valley up to ridge/summit for deterministic Drawing & Vector PDF legends.
pub const LANDFORM_CLASSES: [LandformClass; 6] = [
    LandformClass { code: 1, legend: "곡간·저지", short_label: "곡간", color_hex: "#74B89B", rank: 1 },
    LandformClass { code: 2, legend: "평탄지", short_label: "평탄지", color_hex: "#E3D698", rank: 2 },
    LandformClass { code: 3, legend: "완사면·산록", short_label: "완사면", color_hex: "#B7CF82", rank: 3 },
    LandformClass { code: 4, legend: "구릉·중사면", short_label: "중사면", color_hex: "#D9AC6C", rank: 4 },
    LandformClass { code: 5, legend: "급사면·산지", short_label: "급사면", color_hex: "#C4845E", rank: 5 },
    LandformClass { code: 6, legend: "능선·정상", short_label: "능선", color_hex: "#9E6655", rank: 6 },
];

fn boxes_intersect(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let (x0, y0, x1, y1) = (a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3]));
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1, y1])
}

/// Caps decimated Band-1 extraction so multi-band or lossy-type DEMs never exceed ~8 MB RAM
/// while remaining >2.5x oversampled relative to `MAX_ANALYSIS_SIDE` (384).
const MAX_EXTRACT_SIDE: usize = 1024;

fn is_nodata_f64(v: f64, no_data: Option<f64>) -> bool {
    if !v.is_finite() {
        return true;
    }
    match no_data {
        Some(nd) if nd.is_finite() => {
            v.to_bits() == nd.to_bits() || (v.abs().to_bits() == 0 && nd.abs().to_bits() == 0)
        }
        _ => false,
    }
}

/// Ensures a 1-band `Float32` dataset with canonical `NO_DATA` for `GDALReprojectImage` when a
/// user DEM carries extra bands or a lossy storage type (`Float64`, `Int32`, `Int64`, etc.).
fn single_band_source(source: Dataset) -> Result<Dataset, EngineError> {
    let band = source.rasterband(1)?;
    let lossy = band.band_type().is_conversion_lossy(GdalDataType::Float32);
    if source.raster_count() == 1 && !lossy {
        return Ok(source);
    }
    let (w, h) = source.raster_size();
    let (out_w, out_h) = (w.clamp(1, MAX_EXTRACT_SIDE), h.clamp(1, MAX_EXTRACT_SIDE));
    let mut gt = source.geo_transform()?;
    #[allow(clippy::cast_precision_loss)]
    {
        gt[1] *= w as f64 / out_w as f64;
        gt[5] *= h as f64 / out_h as f64;
    }
    let srs = source.spatial_ref()?;
    let nodata = band.no_data_value();
    let (_, raw) = band.read_as::<f64>((0, 0), (w, h), (out_w, out_h), None)?.into_shape_and_vec();
    #[allow(clippy::cast_possible_truncation)]
    let vals: Vec<f32> = raw
        .into_iter()
        .map(|v| if is_nodata_f64(v, nodata) { NO_DATA as f32 } else { v as f32 })
        .collect();
    let mut mem = DriverManager::get_driver_by_name("MEM")?.create_with_band_type::<f32, _>("", out_w, out_h, 1)?;
    mem.set_geo_transform(&gt)?;
    mem.set_spatial_ref(&srs)?;
    let mut dst_band = mem.rasterband(1)?;
    dst_band.set_no_data_value(Some(NO_DATA))?;
    let mut buf = gdal::raster::Buffer::new((out_w, out_h), vals);
    dst_band.write((0, 0), (out_w, out_h), &mut buf)?;
    Ok(mem)
}

/// Classifies DEM raster file(s) into 6 landform classes and writes an `EPSG:5186` GeoPackage.
///
/// # Errors
/// Returns `EngineError` if no DEM file is supplied, any DEM lacks a valid CRS or is rotated,
/// the DEM does not overlap `scope_5186`, the run is cancelled, or the output GPKG cannot be saved.
pub fn build_dem_landform_gpkg(
    dem_files: &[PathBuf],
    scope_5186: Option<&Scope>,
    gpkg: &Path,
    table: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, EngineError> {
    if cancelled() {
        return Err(EngineError("DEM 지형분류 작업이 취소되었습니다.".to_owned()));
    }
    if dem_files.is_empty() {
        return Err(EngineError("지형분류에 사용할 DEM 파일이 없습니다.".to_owned()));
    }
    let mut target = SpatialRef::from_epsg(STORED_EPSG)?;
    target.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    let mut sources = Vec::with_capacity(dem_files.len());
    let (mut union_box, mut native_cell) = ([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], f64::INFINITY);
    for file in dem_files {
        if cancelled() {
            return Err(EngineError("DEM 지형분류 작업이 취소되었습니다.".to_owned()));
        }
        let (ds, carried, side) = opened(file, &target)?;
        union_box = [union_box[0].min(carried[0]), union_box[1].min(carried[1]), union_box[2].max(carried[2]), union_box[3].max(carried[3])];
        native_cell = native_cell.min(side);
        sources.push((ds, carried));
    }
    let base_box = match scope_5186 {
        Some(sc) => boxes_intersect(sc.bbox()?, union_box).ok_or_else(|| EngineError("DEM 범위가 조사구역 반경과 겹치지 않습니다.".to_owned()))?,
        None => union_box,
    };
    let base_span = (base_box[2] - base_box[0]).max(base_box[3] - base_box[1]);
    let mut cell = native_cell.max(base_span / TARGET_SPAN_CELLS).max(1.0);
    let analysis_box = if scope_5186.is_some() {
        let pad = tpi::TPI_RADIUS_M + 2.0 * cell;
        boxes_intersect([base_box[0] - pad, base_box[1] - pad, base_box[2] + pad, base_box[3] + pad], union_box).unwrap_or(base_box)
    } else {
        base_box
    };
    let padded_span = (analysis_box[2] - analysis_box[0]).max(analysis_box[3] - analysis_box[1]);
    cell = cell.max(padded_span / (MAX_ANALYSIS_SIDE - 4.0));
    let (left, top) = ((analysis_box[0] / cell).floor() * cell, (analysis_box[3] / cell).ceil() * cell);
    let (across, down) = (((analysis_box[2] - left) / cell).ceil(), ((top - analysis_box[1]) / cell).ceil());
    if !(1.0..=MAX_ANALYSIS_SIDE).contains(&across)
        || !(1.0..=MAX_ANALYSIS_SIDE).contains(&down)
        || across * down < 4.0
    {
        return Err(EngineError("DEM 지형분류 격자 크기가 유효 범위를 벗어났습니다.".to_owned()));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (w, h) = (across as usize, down as usize);
    let mut mem = DriverManager::get_driver_by_name("MEM")?.create_with_band_type::<f32, _>("", w, h, 1)?;
    let gt = [left, cell, 0.0, top, 0.0, -cell];
    mem.set_geo_transform(&gt)?;
    mem.set_spatial_ref(&target)?;
    {
        let mut band = mem.rasterband(1)?;
        band.set_no_data_value(Some(NO_DATA))?;
        band.fill(NO_DATA, None)?;
    }
    for (ds, carried) in sources {
        if cancelled() {
            return Err(EngineError("DEM 지형분류 작업이 취소되었습니다.".to_owned()));
        }
        if boxes_intersect(carried, analysis_box).is_none() {
            continue;
        }
        let single = single_band_source(ds)?;
        reproject(&single, &mem)?;
    }
    let (_, raw_heights) = mem.rasterband(1)?.read_band_as::<f32>()?.into_shape_and_vec();
    #[allow(clippy::float_cmp, clippy::cast_possible_truncation)]
    let heights: Vec<f32> = raw_heights.into_iter().map(|v| if v == NO_DATA as f32 || !v.is_finite() { f32::NAN } else { v }).collect();
    if !heights.iter().any(|v| v.is_finite()) {
        return Err(EngineError("선택한 범위에 유효한 DEM 표고값이 없습니다.".to_owned()));
    }
    let dem_grid = DemGrid {
        info: DemRasterInfo { width: w, height: h, geotransform: gt, no_data: None, projection_wkt: target.to_wkt().unwrap_or_default(), is_geographic: false },
        values: heights.clone(),
    };
    let mut slopes = slope_degrees(&dem_grid, 1.0)?;
    tpi::fill_edge_slopes(&heights, &mut slopes, w, h, cell);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let stat_box = [
        ((base_box[0] - left) / cell).floor().clamp(0.0, w as f64) as usize,
        ((top - base_box[3]) / cell).floor().clamp(0.0, h as f64) as usize,
        ((base_box[2] - left) / cell).ceil().clamp(0.0, w as f64) as usize,
        ((top - base_box[1]) / cell).ceil().clamp(0.0, h as f64) as usize,
    ];
    let (tpi_vals, sd) = tpi::compute_tpi(&heights, w, h, cell, stat_box);
    let classes = tpi::classify_and_smooth(&heights, &slopes, &tpi_vals, sd, w, h);
    let scope_test = match scope_5186 {
        Some(sc) => Some(sc.test()?),
        None => None,
    };
    let geom = poly::GridGeom { width: w, height: h, left, top, cell };
    let mut rows = Vec::new();
    for cls in LANDFORM_CLASSES {
        let polys = poly::extract_class_polygons(&classes, geom, cls.code, scope_test.as_ref(), cancelled)?;
        for rings in polys {
            let area = polygon_area(&rings).unwrap_or(0.0);
            let map_label = if area >= LABEL_MIN_AREA { cls.short_label } else { "" };
            rows.push(Row {
                shapes: Shapes::Polygons(vec![rings]),
                cells: vec![
                    Cell::Integer(i64::from(cls.code)),
                    Cell::Text(cls.legend.to_owned()),
                    Cell::Text(map_label.to_owned()),
                    Cell::Text(cls.color_hex.to_owned()),
                    Cell::Integer(cls.rank),
                ],
            });
        }
    }
    if rows.is_empty() {
        return Err(EngineError("지형분류 도형을 생성하지 못했습니다.".to_owned()));
    }
    if cancelled() {
        return Err(EngineError("DEM 지형분류 작업이 취소되었습니다.".to_owned()));
    }
    let layout = TableLayout {
        table,
        epsg: STORED_EPSG,
        kind: ShapeKind::Polygons,
        columns: &[
            ("ka_class", ColumnKind::Integer),
            ("ka_legend", ColumnKind::Text),
            ("ka_label", ColumnKind::Text),
            ("ka_color", ColumnKind::Text),
            ("ka_rank", ColumnKind::Integer),
        ],
    };
    write_new_table(gpkg, &layout, &mut rows.into_iter())
}
