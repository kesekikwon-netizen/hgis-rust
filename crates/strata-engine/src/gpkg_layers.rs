//! Lists vector tables inside a GeoPackage file through GDAL's GPKG driver.
//!
//! C++ inspects sublayers of a non-survey `.gpkg` via `querySublayers` and skips empty tables when the
//! file holds more than one (`target/cpp-ref/src/app/MainWindow.cpp:2995-3005`).

use std::path::Path;

use gdal::vector::{geometry_type_flatten, LayerAccess, OGRwkbGeometryType};

use crate::vector_table::{open, ShapeKind};
use crate::EngineError;

#[cfg(test)]
#[path = "gpkg_layers_tests.rs"]
mod tests;

/// Summary of one vector table inside a GeoPackage.
#[derive(Debug, Clone, PartialEq)]
pub struct GpkgLayerInfo {
    pub name: String,
    pub epsg: Option<u32>,
    pub kind: ShapeKind,
    pub rows: u64,
    /// `[min x, min y, max x, max y]` in the table's own CRS when available.
    pub extent: Option<[f64; 4]>,
}

fn shape_kind_of(ty: OGRwkbGeometryType::Type) -> Option<ShapeKind> {
    match geometry_type_flatten(ty) {
        OGRwkbGeometryType::wkbPoint | OGRwkbGeometryType::wkbMultiPoint => Some(ShapeKind::Points),
        OGRwkbGeometryType::wkbLineString | OGRwkbGeometryType::wkbMultiLineString => Some(ShapeKind::Lines),
        OGRwkbGeometryType::wkbPolygon | OGRwkbGeometryType::wkbMultiPolygon => Some(ShapeKind::Polygons),
        _ => None,
    }
}

/// Lists usable vector layers inside `path`. Empty tables are skipped when more than one vector table
/// exists (`MainWindow.cpp:3000-3004`).
///
/// # Errors
/// The file is missing, unreadable, or not a GeoPackage.
pub fn list_gpkg_layers(path: &Path) -> Result<Vec<GpkgLayerInfo>, EngineError> {
    list_layers_impl(path, true)
}

/// As [`list_gpkg_layers`], but reads only cached header extents (`try_get_extent`) so scanning large
/// GeoPackages whose `gpkg_contents` bounds are NULL never triggers a full-table scan.
///
/// # Errors
/// The file is missing, unreadable, or not a GeoPackage.
pub fn list_gpkg_layers_fast(path: &Path) -> Result<Vec<GpkgLayerInfo>, EngineError> {
    list_layers_impl(path, false)
}

fn list_layers_impl(path: &Path, force_extent: bool) -> Result<Vec<GpkgLayerInfo>, EngineError> {
    let dataset = open(path, false)?;
    let mut found = Vec::new();
    for layer in dataset.layers() {
        let Some(kind) = layer.defn().geom_fields().next().and_then(|g| shape_kind_of(g.field_type())) else {
            continue;
        };
        let epsg = layer.spatial_ref().as_ref().and_then(crate::spatial_ref_epsg);
        let rows = layer.feature_count();
        let raw_extent = if force_extent {
            layer.get_extent().ok()
        } else {
            layer.try_get_extent().ok().flatten()
        };
        let extent = raw_extent
            .map(|e| [e.MinX, e.MinY, e.MaxX, e.MaxY])
            .filter(|b| b.iter().all(|v| v.is_finite()) && b[2] >= b[0] && b[3] >= b[1]);
        found.push(GpkgLayerInfo {
            name: layer.name(),
            epsg,
            kind,
            rows,
            extent,
        });
    }
    if found.len() > 1 {
        found.retain(|item| item.rows > 0);
    }
    Ok(found)
}
