//! In-memory vector layer export to 2D EPSG:5179 ESRI Shapefile via PROJ/GDAL.
//! Used for live survey domain tables (including unsaved edits) and distance buffer rings/labels.
//! Contract: all geometries are explicitly flattened to 2D (`flatten_to_2d()`) so 3D/measured WKT
//! inputs match the 2D shapefile layer type deterministically. All DTOs are `Send + 'static`.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use gdal::spatial_ref::{AxisMappingStrategy, SpatialRef};
use gdal::vector::{geometry_type_flatten, Geometry, OGRwkbGeometryType};

use super::submit_shp_convert::{validate_source_srs, write_table_atomic};
use super::submit_shp_proj;
use super::submit_shp_read::{Field, Kind, Table, Value};
use super::SubmitEncoding;
use crate::{EngineError, Transformer};

/// Attribute column kind for an in-memory layer export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryFieldKind {
    Integer,
    Integer64,
    Real,
    Date,
    DateTime,
    Boolean,
    String,
}

/// Attribute column definition (`Send + 'static`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryFieldDef {
    pub name: String,
    pub kind: MemoryFieldKind,
    pub width: i32,
    pub precision: i32,
}

/// Attribute cell value (`Send + 'static`).
#[derive(Debug, Clone, PartialEq)]
pub enum MemoryValue {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Bool(bool),
}

/// Declared geometry type of an in-memory layer (`Send + 'static`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryGeomType {
    Point,
    MultiPoint,
    LineString,
    MultiLineString,
    Polygon,
    MultiPolygon,
}

/// One feature row in WKT + typed attribute values (`Send + 'static`).
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryFeature {
    pub wkt: String,
    pub values: Vec<MemoryValue>,
}

/// Complete snapshot of an in-memory vector layer ready for background EPSG:5179 SHP export.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryLayerExport {
    pub title: String,
    pub source_epsg: i32,
    pub geom_type: MemoryGeomType,
    pub fields: Vec<MemoryFieldDef>,
    pub features: Vec<MemoryFeature>,
}

fn to_kind(kind: MemoryFieldKind) -> Kind {
    match kind {
        MemoryFieldKind::Integer => Kind::Integer,
        MemoryFieldKind::Integer64 => Kind::Integer64,
        MemoryFieldKind::Real => Kind::Real,
        MemoryFieldKind::Date => Kind::Date,
        MemoryFieldKind::DateTime => Kind::DateTime,
        MemoryFieldKind::Boolean => Kind::Boolean,
        MemoryFieldKind::String => Kind::String,
    }
}

fn to_value(v: &MemoryValue) -> Value {
    match v {
        MemoryValue::Null => Value::Null,
        MemoryValue::Int(x) => Value::Int(*x),
        MemoryValue::Real(x) => Value::Real(*x),
        MemoryValue::Text(s) => Value::Text(s.clone()),
        MemoryValue::Bool(b) => Value::Bool(*b),
    }
}

fn to_ogr_geom_type(ty: MemoryGeomType) -> OGRwkbGeometryType::Type {
    match ty {
        MemoryGeomType::Point => OGRwkbGeometryType::wkbPoint,
        MemoryGeomType::MultiPoint => OGRwkbGeometryType::wkbMultiPoint,
        MemoryGeomType::LineString => OGRwkbGeometryType::wkbLineString,
        MemoryGeomType::MultiLineString => OGRwkbGeometryType::wkbMultiLineString,
        MemoryGeomType::Polygon => OGRwkbGeometryType::wkbPolygon,
        MemoryGeomType::MultiPolygon => OGRwkbGeometryType::wkbMultiPolygon,
    }
}

fn is_compatible_geom(declared: MemoryGeomType, actual: OGRwkbGeometryType::Type) -> bool {
    let flat = geometry_type_flatten(actual);
    match declared {
        MemoryGeomType::Point | MemoryGeomType::MultiPoint => {
            matches!(flat, OGRwkbGeometryType::wkbPoint | OGRwkbGeometryType::wkbMultiPoint)
        }
        MemoryGeomType::LineString | MemoryGeomType::MultiLineString => {
            matches!(flat, OGRwkbGeometryType::wkbLineString | OGRwkbGeometryType::wkbMultiLineString)
        }
        MemoryGeomType::Polygon | MemoryGeomType::MultiPolygon => {
            matches!(flat, OGRwkbGeometryType::wkbPolygon | OGRwkbGeometryType::wkbMultiPolygon)
        }
    }
}

/// Exports an in-memory vector layer to an EPSG:5179 ESRI Shapefile atomically via PROJ.
///
/// # Errors
/// Invalid/unknown `source_epsg`, empty layer, invalid WKT, mismatched geometry/fields,
/// PROJ failure, or write/verify/replace failure.
pub fn export_memory_layer_to_epsg5179_shp(
    spec: &MemoryLayerExport,
    out_shp: &Path,
    enc: SubmitEncoding,
) -> Result<(PathBuf, u64), EngineError> {
    export_memory_layer_to_epsg5179_shp_cancellable(spec, out_shp, enc, None)
}

/// Cancel-aware variant of [`export_memory_layer_to_epsg5179_shp`]; checks `cancel` before
/// staging and immediately before Phase 1 of sidecar replacement (`S3-EXP5179-FIX2` R2-P1-3).
///
/// # Errors
/// Same as [`export_memory_layer_to_epsg5179_shp`], or cancelled before sidecar swap.
pub fn export_memory_layer_to_epsg5179_shp_cancellable(
    spec: &MemoryLayerExport,
    out_shp: &Path,
    enc: SubmitEncoding,
    cancel: Option<&AtomicBool>,
) -> Result<(PathBuf, u64), EngineError> {
    submit_shp_proj::ensure_submit_proj_db()?;
    let epsg = u32::try_from(spec.source_epsg).ok().filter(|&c| c > 0).ok_or_else(|| {
        EngineError(format!(
            "「{}」 레이어에 좌표계가 없어 EPSG:5179로 바꿀 수 없습니다. 레이어 좌표계를 지정한 뒤 다시 시도하세요.",
            spec.title
        ))
    })?;
    // Fail-closed PROJ check (`AGENTS.md`: all CRS conversions validated via PROJ Transformer).
    Transformer::new(epsg, 5179).map_err(|e| {
        EngineError(format!(
            "「{}」 레이어의 좌표계(EPSG:{epsg})를 EPSG:5179로 변환할 수 없습니다: {}",
            spec.title, e.0
        ))
    })?;
    let mut srs = SpatialRef::from_epsg(epsg).map_err(|e| {
        EngineError(format!(
            "「{}」 레이어의 좌표계(EPSG:{epsg})를 읽지 못했습니다: {e}",
            spec.title
        ))
    })?;
    // CRITICAL: GDAL SpatialRef::from_epsg defaults to AuthorityCompliant (N/E for 5186/5187/5179);
    // WKT coordinates are always traditional GIS order (X/Easting, Y/Northing).
    srs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    validate_source_srs(Some(&srs), &spec.title)?;

    if spec.features.is_empty() {
        return Err(EngineError("이 레이어에는 도형이 없습니다.".to_owned()));
    }
    let fields: Vec<Field> = spec
        .fields
        .iter()
        .map(|f| Field {
            name: f.name.clone(),
            kind: to_kind(f.kind),
            width: f.width,
            precision: f.precision,
        })
        .collect();

    let mut rows: Vec<(Vec<Value>, Option<Geometry>)> = Vec::with_capacity(spec.features.len());
    let mut non_empty_geoms = 0_usize;
    let mut saw_multipoint = false;

    for (idx, feat) in spec.features.iter().enumerate() {
        if feat.values.len() != fields.len() {
            return Err(EngineError(format!(
                "도형 #{}의 속성 수({})가 열 수({})와 맞지 않습니다.",
                idx + 1,
                feat.values.len(),
                fields.len()
            )));
        }
        let values: Vec<Value> = feat.values.iter().map(to_value).collect();
        let trimmed = feat.wkt.trim();
        let geom = if trimmed.is_empty() {
            None
        } else {
            let mut g = Geometry::from_wkt(trimmed).map_err(|e| {
                EngineError(format!("도형 #{}의 WKT를 읽지 못했습니다: {e}", idx + 1))
            })?;
            if g.is_empty() {
                return Err(EngineError(format!("도형 #{}의 WKT가 비어 있습니다.", idx + 1)));
            }
            // Explicit 2D shapefile output contract: drop Z/M dimensions before writing 2D SHP.
            g.flatten_to_2d();
            let flat = geometry_type_flatten(g.geometry_type());
            if !is_compatible_geom(spec.geom_type, flat) {
                return Err(EngineError(format!(
                    "도형 #{}의 형식({})이 레이어 형식과 다릅니다.",
                    idx + 1,
                    g.geometry_name()
                )));
            }
            if flat == OGRwkbGeometryType::wkbMultiPoint {
                saw_multipoint = true;
            }
            non_empty_geoms += 1;
            Some(g)
        };
        rows.push((values, geom));
    }

    if non_empty_geoms == 0 {
        return Err(EngineError("이 레이어에는 도형이 없습니다.".to_owned()));
    }

    let mut geom_type = to_ogr_geom_type(spec.geom_type);
    if geom_type == OGRwkbGeometryType::wkbPoint && saw_multipoint {
        geom_type = OGRwkbGeometryType::wkbMultiPoint;
    }
    if geom_type == OGRwkbGeometryType::wkbMultiPoint {
        for (_, geom) in &mut rows {
            if let Some(g) = geom.take() {
                if geometry_type_flatten(g.geometry_type()) == OGRwkbGeometryType::wkbPoint {
                    let mut mp = Geometry::empty(OGRwkbGeometryType::wkbMultiPoint)?;
                    mp.add_geometry(g)?;
                    *geom = Some(mp);
                } else {
                    *geom = Some(g);
                }
            }
        }
    }

    let table = Table { fields, rows, srs, geom_type };
    write_table_atomic(&table, out_shp, enc, cancel)
}

#[cfg(test)]
#[path = "submit_shp_memory_tests.rs"]
mod tests;
