//! Immutable snap and terrain inputs (`target/cpp-ref/src/core/LayerOps.cpp:1278-1282,2866-2873`,
//! `TrenchTerrain.cpp:24-69`).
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

    /// Samples vertices with numeric `elevation` attribute from loaded line reference layers
    /// inside `bbox` (`[min_x, min_y, max_x, max_y]`, work CRS; `TrenchTerrain.cpp:24-69`).
    pub(crate) fn contour_elevation_samples(&self, bbox: [f64; 4]) -> Vec<ElevSample> {
        let mut out = Vec::new();
        for layer in &self.layers {
            if !matches!(layer.spec.look, Look::Lines { .. }) {
                continue;
            }
            let spec = &layer.spec;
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
            let Ok(checked) = Transformer::new(src_epsg, spec.work_epsg) else {
                continue;
            };
            let carry = (src_epsg != spec.work_epsg).then_some(checked);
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
                            if p[0] >= bbox[0]
                                && p[0] <= bbox[2]
                                && p[1] >= bbox[1]
                                && p[1] <= bbox[3]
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
}
