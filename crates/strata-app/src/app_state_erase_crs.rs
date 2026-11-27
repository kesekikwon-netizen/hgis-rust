//! CRS-consistent area comparison and PROJ geometry carry helpers for `app_state_erase`
//! (`target/cpp-ref/src/core/PolygonErase.cpp:35-50,227-245`).

use strata_geo::polygon_erase::Rings;
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::wkb_codec::WkbGeometry;

use crate::app_state::StrataAppState;
use crate::checklist_state_geometry::{moved, parts_wkt};

use super::ShapeId;

pub(super) const CRS_MISSING_ERR: &str =
    "고른 도형 레이어의 좌표계 정보가 없어 겹친 곳을 지울 수 없습니다.";
pub(super) const CRS_TRANSFORM_ERR: &str =
    "고른 도형의 좌표계를 변환할 수 없어 겹친 곳을 지울 수 없습니다.";

pub(super) fn polygons(wkt: &str) -> Option<Vec<Rings>> {
    let parts = wkt_to_parts(wkt).ok()?;
    let rings: Vec<Rings> = parts
        .into_iter()
        .filter_map(|part| if let WkbGeometry::Polygon(rings) = part { Some(rings) } else { None })
        .collect();
    (!rings.is_empty()).then_some(rings)
}

pub(super) fn area_of(wkt: &str) -> f64 {
    strata_engine::wkt_area(wkt).map_or(0.0, f64::abs)
}

impl StrataAppState {
    /// Area of `id` in `work_crs` square metres (`PolygonErase.cpp:233`, Fail-Closed on `srs_id <= 0` or PROJ error).
    pub(super) fn shape_area_in_work_crs(&self, (key, fid): &ShapeId) -> Result<f64, String> {
        let table = self.table(key).ok_or_else(|| CRS_MISSING_ERR.to_owned())?;
        if table.srs_id <= 0 {
            return Err(CRS_MISSING_ERR.to_owned());
        }
        let feature = table
            .layer
            .features
            .iter()
            .find(|f| f.fid == *fid)
            .ok_or_else(|| "지울 도형을 찾지 못했습니다. 도형을 다시 고르세요.".to_owned())?;
        let src = u32::try_from(table.srs_id).map_err(|_| CRS_MISSING_ERR.to_owned())?;
        let dst = self.work_crs.epsg_code();
        if src == dst {
            return Ok(area_of(&feature.wkt_geom));
        }
        let tr = strata_engine::Transformer::new(src, dst)
            .map_err(|_| CRS_TRANSFORM_ERR.to_owned())?;
        let parts = wkt_to_parts(&feature.wkt_geom).map_err(|_| CRS_TRANSFORM_ERR.to_owned())?;
        let carried = moved(&parts, &tr).ok_or_else(|| CRS_TRANSFORM_ERR.to_owned())?;
        Ok(area_of(&parts_wkt(&carried)))
    }

    /// The cutter as the layer `to` holds its shapes (`moved`): carried into that layer's CRS (Fail-Closed).
    pub(super) fn carried(&self, cutter: &[Rings], from: &str, to: &str) -> Option<Vec<Rings>> {
        let (from, to) = (self.table(from)?.srs_id, self.table(to)?.srs_id);
        if from <= 0 || to <= 0 {
            return None;
        }
        if from == to {
            return Some(cutter.to_vec());
        }
        let carry =
            strata_engine::Transformer::new(u32::try_from(from).ok()?, u32::try_from(to).ok()?).ok()?;
        let parts: Vec<WkbGeometry> = cutter.iter().cloned().map(WkbGeometry::Polygon).collect();
        Some(
            moved(&parts, &carry)?
                .into_iter()
                .filter_map(|part| if let WkbGeometry::Polygon(rings) = part { Some(rings) } else { None })
                .collect(),
        )
    }
}
