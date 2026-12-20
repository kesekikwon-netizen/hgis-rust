//! Reads points (including TEXT labels) and polygons from a DXF drawing through GDAL's DXF driver.
//!
//! Complements `dxf_lines::read_dxf_lines` for general CAD import (`KaCadImport.cpp`, `CadDrawingReader.cpp`).

use std::path::Path;

use gdal::config::{clear_thread_local_config_option, get_thread_local_config_option, set_thread_local_config_option};
use gdal::vector::{geometry_type_flatten, FieldValue, Geometry, LayerAccess, OGRwkbGeometryType};
use gdal::{Dataset, DatasetOptions, GdalOpenFlags};

use crate::dxf_lines::{read_dxf_lines, DxfLine};
use crate::EngineError;

#[cfg(test)]
#[path = "dxf_shapes_tests.rs"]
mod tests;

/// One point or text entity of a DXF drawing, in the drawing's own coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct DxfPoint {
    pub layer: String,
    pub point: [f64; 2],
    pub text: Option<String>,
}

/// One polygon entity of a DXF drawing, in the drawing's own coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct DxfPolygon {
    pub layer: String,
    pub rings: Vec<Vec<[f64; 2]>>,
}

/// All supported entities read from a DXF drawing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DxfFeatures {
    pub lines: Vec<DxfLine>,
    pub points: Vec<DxfPoint>,
    pub polygons: Vec<DxfPolygon>,
    pub others: u64,
}

fn xy_of(geom: &Geometry) -> Vec<[f64; 2]> {
    let mut xyz = Vec::new();
    geom.get_points(&mut xyz);
    xyz.into_iter().map(|(x, y, _)| [x, y]).collect()
}

fn rings_of(poly: &Geometry) -> Vec<Vec<[f64; 2]>> {
    (0..poly.geometry_count()).map(|i| xy_of(&poly.get_geometry(i))).collect()
}

struct DxfEncodingGuard {
    prev: Option<String>,
}

impl DxfEncodingGuard {
    fn utf8() -> Self {
        let prev = get_thread_local_config_option("DXF_ENCODING", "").ok().filter(|s| !s.is_empty());
        let _ = set_thread_local_config_option("DXF_ENCODING", "UTF-8");
        Self { prev }
    }
}

impl Drop for DxfEncodingGuard {
    fn drop(&mut self) {
        match &self.prev {
            Some(val) => {
                let _ = set_thread_local_config_option("DXF_ENCODING", val);
            }
            None => {
                let _ = clear_thread_local_config_option("DXF_ENCODING");
            }
        }
    }
}

/// Reads lines (via `dxf_lines::read_dxf_lines`), points/texts, and polygons from `path`.
///
/// Forces `DXF_ENCODING=UTF-8` while reading so UTF-8 Korean layer names and texts are not
/// mis-decoded as Latin-1 (callers with legacy CP949 DXFs decode to UTF-8 first).
///
/// # Errors
/// The file is missing, unreadable, or not a valid DXF drawing.
pub fn read_dxf_features(path: &Path) -> Result<DxfFeatures, EngineError> {
    let _enc = DxfEncodingGuard::utf8();
    let mut out = DxfFeatures::default();
    read_dxf_lines(path, &mut |line| {
        if line.points.iter().all(|p| p[0].is_finite() && p[1].is_finite()) {
            out.lines.push(line);
        }
        true
    })?;

    let named = |e: &dyn std::fmt::Display| EngineError(format!("{}: {e}", path.display()));
    let options = DatasetOptions {
        open_flags: GdalOpenFlags::GDAL_OF_VECTOR | GdalOpenFlags::GDAL_OF_READONLY,
        allowed_drivers: Some(&["DXF"]),
        open_options: None,
        sibling_files: None,
    };
    let dataset = Dataset::open_ex(path, options).map_err(|e| named(&e))?;
    let mut layer = dataset.layer_by_name("entities").map_err(|e| named(&e))?;
    let layer_field = layer.defn().fields().position(|f| f.name() == "Layer");
    let text_field = layer.defn().fields().position(|f| f.name() == "Text");
    for feature in layer.features() {
        let Some(geometry) = feature.geometry() else {
            out.others += 1;
            continue;
        };
        let cad_layer = match layer_field.and_then(|i| feature.field(i).ok().flatten()) {
            Some(FieldValue::StringValue(s)) => s,
            _ => String::new(),
        };
        let text = match text_field.and_then(|i| feature.field(i).ok().flatten()) {
            Some(FieldValue::StringValue(s)) if !s.is_empty() => Some(s),
            _ => None,
        };
        match geometry_type_flatten(geometry.geometry_type()) {
            OGRwkbGeometryType::wkbPoint => {
                if let Some(pt) = xy_of(geometry).into_iter().next() {
                    if pt[0].is_finite() && pt[1].is_finite() {
                        out.points.push(DxfPoint { layer: cad_layer, point: pt, text });
                    }
                }
            }
            OGRwkbGeometryType::wkbMultiPoint => {
                for i in 0..geometry.geometry_count() {
                    if let Some(pt) = xy_of(&geometry.get_geometry(i)).into_iter().next() {
                        if pt[0].is_finite() && pt[1].is_finite() {
                            out.points.push(DxfPoint { layer: cad_layer.clone(), point: pt, text: text.clone() });
                        }
                    }
                }
            }
            OGRwkbGeometryType::wkbPolygon => {
                let rings = rings_of(geometry);
                if rings.first().is_some_and(|r| r.len() >= 4) && rings.iter().all(|r| r.iter().all(|p| p[0].is_finite() && p[1].is_finite())) {
                    out.polygons.push(DxfPolygon { layer: cad_layer, rings });
                }
            }
            OGRwkbGeometryType::wkbMultiPolygon => {
                for i in 0..geometry.geometry_count() {
                    let rings = rings_of(&geometry.get_geometry(i));
                    if rings.first().is_some_and(|r| r.len() >= 4) && rings.iter().all(|r| r.iter().all(|p| p[0].is_finite() && p[1].is_finite())) {
                        out.polygons.push(DxfPolygon { layer: cad_layer.clone(), rings });
                    }
                }
            }
            OGRwkbGeometryType::wkbLineString | OGRwkbGeometryType::wkbMultiLineString => {}
            _ => out.others += 1,
        }
    }
    Ok(out)
}
