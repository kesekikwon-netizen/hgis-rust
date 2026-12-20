//! Section split / clip overlapping layers (`target/cpp-ref/src/app/MainWindowEditing.cpp:1282-1390`,
//! `target/cpp-ref/src/core/LayerOps.cpp:676-795`).

use std::collections::BTreeMap;

use geo::{BooleanOps, Intersects, LineString, MultiLineString, MultiPolygon, Point, Polygon};
use strata_geo::polygon_erase::{merged, Rings};
use strata_geo::polygon_split::overlap;
use strata_storage::edit_buffer::LayerEditBuffer;
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::app_state_layer_remove::UndoStep;
use crate::checklist_state_geometry::{moved, parts_wkt};
use crate::left_layer_panel::LayerTreeEntry;

#[path = "section_split_dialog.rs"]
mod dialog;

pub(crate) const SECTION_SPLIT_TITLE: &str = "겹치는 구간 분리 (클립)";
pub(crate) const SECTION_SPLIT_INFO: &str =
    "기준 바운더리 레이어와 겹치는 구간만 잘라내어 새 레이어로 분리합니다.";
pub(crate) const SECTION_SPLIT_NEED_LAYERS: &str =
    "구간을 분리하려면 최소 1개의 폴리곤(바운더리) 레이어와 대상 레이어가 필요합니다.";
pub(crate) const SECTION_SPLIT_SAME_LAYER: &str = "같은 레이어로는 구간을 나눌 수 없습니다.";
pub(crate) const SECTION_SPLIT_NO_OVERLAP: &str = "바운더리와 겹치는 구간(피처)이 없습니다.";
pub(crate) const SECTION_SPLIT_EMPTY_BOUNDARY: &str =
    "바운더리 레이어에 유효한 지오메트리가 없습니다.";
pub(crate) const SECTION_SPLIT_CRS_ERR: &str =
    "좌표계 정보가 없거나 변환할 수 없어 구간을 분리하지 못했습니다.";

fn rings_to_multi_polygon(shapes: &[Rings]) -> MultiPolygon<f64> {
    let line = |r: &[[f64; 2]]| {
        LineString::from(r.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>())
    };
    MultiPolygon(
        shapes
            .iter()
            .filter(|rings| !rings.is_empty() && rings[0].len() >= 4)
            .map(|rings| {
                Polygon::new(line(&rings[0]), rings[1..].iter().map(|r| line(r)).collect())
            })
            .collect(),
    )
}

fn clip_feature_parts(
    parts: &[WkbGeometry],
    boundary_rings: &[Rings],
    boundary_mp: &MultiPolygon<f64>,
) -> Vec<WkbGeometry> {
    let mut out = Vec::new();
    let mut target_polys = Vec::new();
    let mut target_lines = Vec::new();
    for part in parts {
        match part {
            WkbGeometry::Polygon(r) => target_polys.push(r.clone()),
            WkbGeometry::LineString(l) => target_lines.push(l.clone()),
            WkbGeometry::Point(xy) => {
                // target/cpp-ref/src/core/LayerOps.cpp:753-755: intersects keeps boundary points too.
                if boundary_mp.intersects(&Point::new(xy[0], xy[1])) {
                    out.push(WkbGeometry::Point(*xy));
                }
            }
        }
    }
    if !target_polys.is_empty() {
        for piece in overlap(&target_polys, boundary_rings) {
            out.push(WkbGeometry::Polygon(piece));
        }
    }
    if !target_lines.is_empty() {
        let mls = MultiLineString(
            target_lines
                .into_iter()
                .map(|l| LineString::from(l.into_iter().map(|p| (p[0], p[1])).collect::<Vec<_>>()))
                .collect(),
        );
        for ls in boundary_mp.clip(&mls, false) {
            let coords: Vec<[f64; 2]> = ls.coords().map(|c| [c.x, c.y]).collect();
            if coords.len() >= 2 {
                out.push(WkbGeometry::LineString(coords));
            }
        }
    }
    out
}

impl StrataAppState {
    fn next_clip_key(&self, target_key: &str) -> String {
        let base = format!("clip_{target_key}");
        if !self.survey_tables.iter().any(|t| t.table == base)
            && !self.left_layers.entries.iter().any(|e| e.layer_key == base)
        {
            return base;
        }
        let mut suffix = 1usize;
        loop {
            let candidate = format!("{base}_{suffix}");
            if !self.survey_tables.iter().any(|t| t.table == candidate)
                && !self
                    .left_layers
                    .entries
                    .iter()
                    .any(|e| e.layer_key == candidate)
            {
                return candidate;
            }
            suffix += 1;
        }
    }

    /// Clip `target_key` features against the union of `boundary_key` polygons (in `target_key`'s CRS).
    /// Creates a new layer while leaving both originals untouched and records `UndoStep::LayerAdded`.
    /// Fails closed on unknown/invalid CRS (`strata_engine::Transformer` only).
    pub(crate) fn clip_layer_by_boundary(
        &mut self,
        target_key: &str,
        boundary_key: &str,
    ) -> Result<String, String> {
        // target/cpp-ref/src/app/MainWindowEditing.cpp:1357-1365
        if target_key == boundary_key {
            return Err(SECTION_SPLIT_SAME_LAYER.to_owned());
        }
        let target = self
            .survey_tables
            .iter()
            .find(|t| t.table == target_key)
            .ok_or_else(|| "자를 대상 레이어가 올바르지 않습니다.".to_owned())?;
        let boundary = self
            .survey_tables
            .iter()
            .find(|t| t.table == boundary_key)
            .ok_or_else(|| "기준 바운더리 레이어가 올바르지 않습니다.".to_owned())?;

        // Fail-closed CRS check: unknown CRS is an error, never identity pass-through.
        if target.srs_id <= 0 || boundary.srs_id <= 0 {
            return Err(SECTION_SPLIT_CRS_ERR.to_owned());
        }
        let dst_epsg = u32::try_from(target.srs_id).map_err(|_| SECTION_SPLIT_CRS_ERR.to_owned())?;
        let src_epsg =
            u32::try_from(boundary.srs_id).map_err(|_| SECTION_SPLIT_CRS_ERR.to_owned())?;
        let carry = if src_epsg != dst_epsg {
            Some(
                strata_engine::Transformer::new(src_epsg, dst_epsg)
                    .map_err(|_| SECTION_SPLIT_CRS_ERR.to_owned())?,
            )
        } else {
            None
        };

        // Transform boundary polygons into target CRS and union via strata_geo::polygon_erase::merged.
        let mut b_shapes: Vec<Vec<Rings>> = Vec::new();
        for f in &boundary.layer.features {
            if f.wkt_geom.trim().is_empty() {
                continue;
            }
            let Ok(parts) = wkt_to_parts(&f.wkt_geom) else { continue };
            let carried = match &carry {
                Some(tr) => moved(&parts, tr).ok_or_else(|| SECTION_SPLIT_CRS_ERR.to_owned())?,
                None => parts,
            };
            let polys: Vec<Rings> = carried
                .into_iter()
                .filter_map(|p| match p {
                    WkbGeometry::Polygon(rings) if !rings.is_empty() => Some(rings),
                    _ => None,
                })
                .collect();
            if !polys.is_empty() {
                b_shapes.push(polys);
            }
        }
        if b_shapes.is_empty() {
            return Err(SECTION_SPLIT_EMPTY_BOUNDARY.to_owned());
        }
        let boundary_rings = merged(&b_shapes);
        if boundary_rings.is_empty() {
            return Err(SECTION_SPLIT_EMPTY_BOUNDARY.to_owned());
        }
        let boundary_mp = rings_to_multi_polygon(&boundary_rings);

        // Clip target features while preserving attributes verbatim (LayerOps.cpp:745-774).
        let mut out_features: Vec<(String, BTreeMap<String, String>)> = Vec::new();
        for f in &target.layer.features {
            if f.wkt_geom.trim().is_empty() {
                continue;
            }
            let Ok(parts) = wkt_to_parts(&f.wkt_geom) else { continue };
            let clipped = clip_feature_parts(&parts, &boundary_rings, &boundary_mp);
            if !clipped.is_empty() {
                out_features.push((parts_wkt(&clipped), f.attributes.clone()));
            }
        }
        if out_features.is_empty() {
            return Err(SECTION_SPLIT_NO_OVERLAP.to_owned());
        }

        let target_label = self.layer_label_of(target_key);
        let out_title = format!("[클립] {target_label}");
        let new_key = self.next_clip_key(target_key);
        let srs_id = target.srs_id;
        let geometry_type = target.geometry_type.clone();
        let columns = target.columns.clone();
        let mut new_layer = LayerEditBuffer::default();
        new_layer.visible = true;
        let count = out_features.len();
        for (wkt, attrs) in out_features {
            new_layer.add_unsaved_feature(wkt, attrs);
        }
        self.survey_tables.push(SurveyFileTable {
            table: new_key.clone(),
            srs_id,
            geometry_type,
            columns,
            baseline: Vec::new(),
            layer: new_layer,
        });
        self.left_layers.entries.insert(
            0,
            LayerTreeEntry {
                layer_key: new_key.clone(),
                label_ko: out_title.clone(),
                group: LegendGroup::SurveyData,
                visible: true,
                opacity: 1.0,
                brightness: 0.0,
                read_only: false,
                snap_enabled: true,
                feature_count: count,
            },
        );
        self.home_map
            .real_survey
            .layer_visible
            .insert(out_title.clone(), true);
        self.redo_tables.clear();
        self.undo_tables.push(UndoStep::LayerAdded(new_key.clone()));
        self.is_dirty = true;
        self.show_status_message(format!(
            "겹치는 구간을 분리하여 「{out_title}」 레이어를 생성했습니다. (Ctrl+Z로 되돌리기 가능)"
        ));
        Ok(new_key)
    }
}

#[cfg(test)]
#[path = "section_split_tests.rs"]
mod tests;
