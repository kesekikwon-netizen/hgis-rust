//! WKT 로 주는 아무 도형의 GEOS 검사 — C++ 검수 상태(ChecklistStateGeometry.cpp)가 QGIS 로 하는 것과 같은 GEOS 함수.
//! `isGeosValid`(GEOSisValid), `area`, 조사구역 안(`QgsGeometry::unaryUnion(구역들).buffer(허용치, 4)` 를 만든 뒤
//! QgsGeometryEngine::contains = GEOSContains).

use geos::{Geom, Geometry, MakeValidMethod, MakeValidParams};

use crate::geom::{collect_polygons, to_geos, PolygonRings};
use crate::{EngineError, Transformer};

/// GEOS isValid.
///
/// # Errors
/// WKT 를 읽지 못함.
pub fn wkt_is_valid(wkt: &str) -> Result<bool, EngineError> {
    Ok(Geometry::new_from_wkt(wkt)?.is_valid()?)
}

/// 평면 넓이(면이 아니면 0).
///
/// # Errors
/// WKT 를 읽지 못함.
pub fn wkt_area(wkt: &str) -> Result<f64, EngineError> {
    Ok(Geometry::new_from_wkt(wkt)?.area()?)
}

/// 평면 길이(GEOSLength) — 면은 테두리 길이(C++ FeatureRecord::measure 의 둘레 = QgsGeometry::length), 선은 선 길이.
///
/// # Errors
/// WKT 를 읽지 못함.
pub fn wkt_length(wkt: &str) -> Result<f64, EngineError> {
    Ok(Geometry::new_from_wkt(wkt)?.length()?)
}

/// 점이 도형 안에 있는가(GEOSContains)와 점까지 거리(GEOSDistance) — C++ FeaturePick 의 contains·distance.
///
/// # Errors
/// WKT 를 읽지 못함.
pub fn wkt_point_relation(wkt: &str, xy: [f64; 2]) -> Result<(bool, f64), EngineError> {
    let g = Geometry::new_from_wkt(wkt)?;
    let p = Geometry::new_from_wkt(&format!("POINT ({} {})", xy[0], xy[1]))?;
    Ok((g.contains(&p)?, g.distance(&p)?))
}

/// 도형들을 합친(unaryUnion) 넓이 — 겹친 곳은 한 번만 센다(C++ pickAutoFillArea 의 OGR Union 넓이).
///
/// # Errors
/// WKT 를 읽지 못하거나 GEOS 가 합치지 못함.
pub fn union_area(wkts: &[String]) -> Result<f64, EngineError> {
    if wkts.is_empty() {
        return Ok(0.0);
    }
    let parts = wkts.iter().map(|w| Geometry::new_from_wkt(w)).collect::<Result<Vec<_>, _>>()?;
    Ok(Geometry::create_geometry_collection(parts)?.unary_union()?.area()?)
}

/// 조사구역들을 합쳐 허용치만큼 넓힌 면.
pub struct SurveyArea {
    area: Geometry,
}

impl std::fmt::Debug for SurveyArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SurveyArea")
    }
}

impl SurveyArea {
    /// 면 WKT 들의 unaryUnion → buffer(허용치, 사분원 4 조각). 면이 없으면 None.
    ///
    /// # Errors
    /// WKT 를 읽지 못하거나 GEOS 가 합치지 못함.
    pub fn new(polygon_wkts: &[String], tolerance: f64) -> Result<Option<Self>, EngineError> {
        if polygon_wkts.is_empty() {
            return Ok(None);
        }
        let parts = polygon_wkts.iter().map(|w| Geometry::new_from_wkt(w)).collect::<Result<Vec<_>, _>>()?;
        let union = Geometry::create_geometry_collection(parts)?.unary_union()?;
        let area = union.buffer(tolerance, 4)?;
        Ok((!area.is_empty()?).then_some(Self { area }))
    }

    /// 도형이 넓힌 조사구역 안에 다 들어가는가(GEOSContains).
    ///
    /// # Errors
    /// WKT 를 읽지 못함.
    pub fn contains(&self, wkt: &str) -> Result<bool, EngineError> {
        Ok(self.area.contains(&Geometry::new_from_wkt(wkt)?)?)
    }
}

fn rings_wkt(rings: &PolygonRings) -> String {
    let body: Vec<String> = rings
        .iter()
        .map(|r| format!("({})", r.iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(", ")))
        .collect();
    format!("({})", body.join(", "))
}

fn polygons_to_wkt(polys: &[PolygonRings]) -> String {
    if polys.len() == 1 {
        format!("POLYGON {}", rings_wkt(&polys[0]))
    } else {
        let body: Vec<String> = polys.iter().map(rings_wkt).collect();
        format!("MULTIPOLYGON ({})", body.join(", "))
    }
}

/// Reprojects a 2D/3D polygon or multipolygon WKT (preserving all rings and holes) via PROJ `Transformer`.
///
/// # Errors
/// WKT cannot be parsed, CRS is unknown, or PROJ transformation fails.
pub fn reproject_polygon_wkt(wkt: &str, from_epsg: u32, to_epsg: u32) -> Result<String, EngineError> {
    let g = Geometry::new_from_wkt(wkt)?;
    let mut polys = Vec::new();
    collect_polygons(&g, &mut polys)?;
    if polys.is_empty() {
        return Ok("POLYGON EMPTY".to_owned());
    }
    if from_epsg == to_epsg {
        return Ok(polygons_to_wkt(&polys));
    }
    let tr = Transformer::new(from_epsg, to_epsg)?;
    let mut out = Vec::with_capacity(polys.len());
    for rings in polys {
        let mut carried = Vec::with_capacity(rings.len());
        for ring in rings {
            let pts = tr.transform_all(&ring)?;
            if pts.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) {
                return Err(EngineError("좌표 변환 결과에 유한하지 않은 값이 있습니다.".to_owned()));
            }
            carried.push(pts);
        }
        out.push(carried);
    }
    Ok(polygons_to_wkt(&out))
}

/// Repairs and dissolves `polygon_wkts` (in one planar metric CRS) via GEOS `make_valid` + `unary_union`
/// into a single valid OGC `POLYGON` or `MULTIPOLYGON` WKT, its exact planar area in m², and part count.
/// Strips any collapsed non-polygonal linework both before and after union.
///
/// # Errors
/// Invalid WKT, GEOS topology failure, or empty/zero-area result.
pub fn dissolve_polygons_wkt(polygon_wkts: &[String]) -> Result<(String, f64, usize), EngineError> {
    let mut params = MakeValidParams::new()?;
    params.set_method(MakeValidMethod::Linework)?;
    params.set_keep_collapsed(false)?;
    let mut input_rings: Vec<PolygonRings> = Vec::new();
    for wkt in polygon_wkts {
        let trimmed = wkt.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut g = Geometry::new_from_wkt(trimmed)?;
        if g.is_empty()? {
            continue;
        }
        if !g.is_valid()? {
            g = g.make_valid_with_params(&params)?;
        }
        collect_polygons(&g, &mut input_rings)?;
    }
    if input_rings.is_empty() {
        return Err(EngineError("병합할 조사구역 면 도형이 없습니다.".to_owned()));
    }
    let geoms = input_rings.iter().map(to_geos).collect::<Result<Vec<_>, _>>()?;
    let mut merged = Geometry::create_geometry_collection(geoms)?.unary_union()?;
    if !merged.is_valid()? {
        merged = merged.make_valid_with_params(&params)?;
    }
    let mut dissolved: Vec<PolygonRings> = Vec::new();
    collect_polygons(&merged, &mut dissolved)?;
    let area_m2 = merged.area()?;
    if dissolved.is_empty() || !area_m2.is_finite() || area_m2 <= 0.0 {
        return Err(EngineError("병합된 조사구역 면적이 0입니다.".to_owned()));
    }
    Ok((polygons_to_wkt(&dissolved), area_m2, dissolved.len()))
}

#[cfg(test)]
#[path = "geom_wkt_tests.rs"]
mod tests;
