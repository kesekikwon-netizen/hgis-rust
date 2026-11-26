//! Immutable snap and terrain inputs (`target/cpp-ref/src/core/LayerOps.cpp:1278-1282,2866-2873`,
//! `TrenchTerrain.cpp:24-69`).
use std::path::PathBuf;
use std::sync::Arc;

use strata_engine::{
    read_shapefile, read_table, shapefile_facts, table_facts, Cell, ElevationGrid, ShapeKind, Shapes,
    Transformer,
};
use strata_geo::trench_plan::ElevSample;

use super::{
    data::{Look, RefVectorData},
    elevation::Drawn,
    RefVectorLayers, Shapes as LayerShapes,
};

const MAX_CONTOUR_SAMPLES: usize = 4000;

pub(crate) enum GeometrySnapshot {
    Waiting,
    Ready(u32, Arc<RefVectorData>),
    Failed,
}

/// Owned descriptor of a `Look::Lines` reference layer for off-UI-thread contour scanning.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ContourLayerSpec {
    pub(crate) key: String,
    pub(crate) file: PathBuf,
    pub(crate) table: String,
    pub(crate) work_epsg: u32,
}

impl RefVectorLayers {
    pub(crate) fn geometry_snapshot(&self, key: &str) -> GeometrySnapshot {
        let Some(layer) = self.layers.iter().find(|l| l.key == key) else {
            return GeometrySnapshot::Failed;
        };
        match &layer.shapes {
            LayerShapes::Ready(Drawn::Shapes(data)) => {
                GeometrySnapshot::Ready(layer.spec.work_epsg, data.clone())
            }
            LayerShapes::Wanted | LayerShapes::Loading(_) => GeometrySnapshot::Waiting,
            LayerShapes::Failed | LayerShapes::Ready(Drawn::Heights(_)) => GeometrySnapshot::Failed,
        }
    }

    /// Loaded elevation grid for a DEM layer (`DEM_KEY`), if ready in memory.
    pub(crate) fn elevation_grid(&self, key: &str) -> Option<Arc<ElevationGrid>> {
        let layer = self.layers.iter().find(|l| l.key == key)?;
        match &layer.shapes {
            LayerShapes::Ready(Drawn::Heights(grid)) => Some(grid.clone()),
            _ => None,
        }
    }

    /// In-memory descriptors of `Look::Lines` reference layers (zero disk I/O).
    pub(crate) fn contour_line_specs(&self) -> Vec<ContourLayerSpec> {
        self.layers
            .iter()
            .filter(|layer| matches!(layer.spec.look, Look::Lines { .. }))
            .map(|layer| ContourLayerSpec {
                key: layer.key.clone(),
                file: layer.spec.file.clone(),
                table: layer.spec.table.clone(),
                work_epsg: layer.spec.work_epsg,
            })
            .collect()
    }
}

/// Samples vertices with numeric `elevation` attribute from line reference layers inside `bbox`
/// (`[min_x, min_y, max_x, max_y]`, `target_epsg`; `TrenchTerrain.cpp:24-69`). Safe to run off the UI thread.
pub(crate) fn scan_contour_specs(
    specs: &[ContourLayerSpec],
    bbox: [f64; 4],
    target_epsg: u32,
) -> Vec<ElevSample> {
    let mut out = Vec::new();
    for spec in specs {
        let is_shp = spec.file.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp"));
        let encoding = is_shp.then(|| strata_refmap::heritage::shapefile_encoding(&spec.file));
        let Ok(facts) = (match &encoding {
            Some(enc) => shapefile_facts(&spec.file, enc),
            None => table_facts(&spec.file, &spec.table),
        }) else {
            continue;
        };
        if facts.kind != ShapeKind::Lines {
            continue;
        }
        let Some(src_epsg) = facts.epsg.or(is_shp.then_some(spec.work_epsg)) else {
            continue;
        };
        let Ok(checked) = Transformer::new(src_epsg, target_epsg) else {
            continue;
        };
        let carry = (src_epsg != target_epsg).then_some(checked);
        let cols = ["elevation"];
        let mut each = |row: strata_engine::Row| -> bool {
            let z = match row.cells.first() {
                Some(Cell::Real(v)) if v.is_finite() => *v,
                Some(Cell::Integer(v)) => *v as f64,
                Some(Cell::Text(s)) => match s.trim().parse::<f64>() {
                    Ok(v) if v.is_finite() => v,
                    _ => return true,
                },
                _ => return true,
            };
            if let Shapes::Lines(lines) = row.shapes {
                for line in lines {
                    let pts = match &carry {
                        Some(tr) => match tr.transform_all(&line) {
                            Ok(v) => v,
                            Err(_) => continue,
                        },
                        None => line,
                    };
                    for p in pts {
                        if (bbox[0]..=bbox[2]).contains(&p[0])
                            && (bbox[1]..=bbox[3]).contains(&p[1])
                        {
                            out.push(ElevSample { x: p[0], y: p[1], z });
                            if out.len() >= MAX_CONTOUR_SAMPLES {
                                return false;
                            }
                        }
                    }
                }
            }
            true
        };
        let _ = match &encoding {
            Some(enc) => read_shapefile(&spec.file, enc, &cols, &mut each),
            None => read_table(&spec.file, &spec.table, &cols, &mut each),
        };
        if out.len() >= MAX_CONTOUR_SAMPLES {
            break;
        }
    }
    out
}
