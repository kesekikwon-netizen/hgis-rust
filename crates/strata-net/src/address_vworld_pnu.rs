//! Authoritative Tier-0 direct 19-digit PNU parcel lookup & polygon enrichment via VWorld
//! Data API `LP_PA_CBND_BUBUN` (`EPSG:4326`), using `geo::Area` + `geo::InteriorPoint`.

use geo::{Area, InteriorPoint, LineString, Polygon};
use serde_json::Value;

use super::address_geocode::http_get_bytes_until_timeout;
use super::address_parcel::{extract_lot_tail, percent_encode};
use super::{KoreaRegionCatalog, LocationHit};
use crate::heritage_region::parse_geojson_polygons;
use crate::vworld_client::VworldClient;

/// Parsed geometry + metadata from a VWorld `LP_PA_CBND_BUBUN` GetFeature reply.
#[derive(Debug, Clone)]
pub(super) struct ParcelPolygonReply {
    pub(super) ring: Vec<[f64; 2]>,
    pub(super) bbox: [f64; 4],
    pub(super) interior_lon_lat: [f64; 2],
    pub(super) pnu: String,
    pub(super) addr: String,
    pub(super) jibun: String,
}

fn polygon_from_rings(rings: &[Vec<[f64; 2]>]) -> Option<Polygon<f64>> {
    let ext = rings.first()?;
    if ext.len() < 3 {
        return None;
    }
    let ext_ls: LineString<f64> = ext.iter().map(|&[x, y]| geo::coord! { x: x, y: y }).collect();
    let holes: Vec<LineString<f64>> = rings[1..]
        .iter()
        .filter(|r| r.len() >= 3)
        .map(|r| r.iter().map(|&[x, y]| geo::coord! { x: x, y: y }).collect())
        .collect();
    Some(Polygon::new(ext_ls, holes))
}

fn prop_trimmed(feat: &Value, key: &str) -> String {
    feat.pointer(&format!("/properties/{key}"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

/// Parses a VWorld `LP_PA_CBND_BUBUN` response: picks largest polygon by `geo::Area`, computes
/// union bbox across all polygons and guaranteed-interior `[lon, lat]` via `geo::InteriorPoint`.
pub(super) fn parse_parcel_polygon_full(body: &[u8]) -> Option<ParcelPolygonReply> {
    let root: Value = serde_json::from_slice(body).ok()?;
    let resp = root.get("response")?;
    if !resp.get("status").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("OK")) {
        return None;
    }
    let feat = resp.pointer("/result/featureCollection/features")?.as_array()?.first()?;
    let polys = parse_geojson_polygons(feat.get("geometry")?);
    if polys.is_empty() {
        return None;
    }
    let (mut west, mut south, mut east, mut north) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut best_area = -1.0_f64;
    let mut best_ring: Option<Vec<[f64; 2]>> = None;
    let mut best_poly: Option<Polygon<f64>> = None;
    for rings in polys {
        let Some(ext) = rings.first() else { continue };
        if ext.len() < 3 {
            continue;
        }
        for &[lon, lat] in ext {
            if lon.is_finite() && lat.is_finite() {
                west = west.min(lon);
                south = south.min(lat);
                east = east.max(lon);
                north = north.max(lat);
            }
        }
        let poly = polygon_from_rings(&rings);
        let area = poly.as_ref().map_or(0.0, Area::unsigned_area);
        if area > best_area {
            best_area = area;
            best_ring = Some(ext.clone());
            best_poly = poly;
        }
    }
    let ring = best_ring?;
    if !(west.is_finite() && south.is_finite() && east.is_finite() && north.is_finite() && west < east && south < north) {
        return None;
    }
    let fallback_center = [(west + east) * 0.5, (south + north) * 0.5];
    let interior_lon_lat = best_poly
        .as_ref()
        .and_then(InteriorPoint::interior_point)
        .map(|pt| [pt.x(), pt.y()])
        .filter(|xy| (124.0..=132.0).contains(&xy[0]) && (33.0..=39.0).contains(&xy[1]))
        .unwrap_or(fallback_center);
    let pnu = prop_trimmed(feat, "pnu");
    let valid_pnu = if pnu.len() == 19 && pnu.chars().all(|c| c.is_ascii_digit()) { pnu } else { String::new() };
    let addr = prop_trimmed(feat, "addr");
    let jibun = prop_trimmed(feat, "jibun");
    Some(ParcelPolygonReply { ring, bbox: [west, south, east, north], interior_lon_lat, pnu: valid_pnu, addr, jibun })
}

#[cfg(test)]
pub(super) fn parse_parcel_polygon_reply(body: &[u8]) -> Option<(Vec<[f64; 2]>, [f64; 4], String)> {
    let r = parse_parcel_polygon_full(body)?;
    Some((r.ring, r.bbox, r.pnu))
}

/// Fail-soft Tier 3 enrichment: fetches exact parcel polygon (`LP_PA_CBND_BUBUN`) with a 5 s cap.
pub(super) fn enrich_parcel_polygon(hit: &mut LocationHit, key: &str, give_up: &dyn Fn() -> bool) {
    if give_up() || key.trim().is_empty() {
        return;
    }
    let key_enc = percent_encode(key.trim());
    let url = if hit.pnu.len() == 19 && hit.pnu.chars().all(|c| c.is_ascii_digit()) {
        let flt = percent_encode(&format!("pnu:=:{}", hit.pnu));
        format!(
            "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LP_PA_CBND_BUBUN&size=1&page=1&crs=EPSG:4326&geometry=true&attribute=true&attrFilter={flt}&key={key_enc}"
        )
    } else {
        let geom = percent_encode(&format!("POINT({:.7} {:.7})", hit.lon, hit.lat));
        format!(
            "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LP_PA_CBND_BUBUN&size=1&page=1&crs=EPSG:4326&geometry=true&attribute=true&geomFilter={geom}&key={key_enc}"
        )
    };
    let Ok(body) = http_get_bytes_until_timeout(&url, 5, give_up) else {
        return;
    };
    if let Some(reply) = parse_parcel_polygon_full(&body) {
        hit.ring_wgs84 = reply.ring;
        hit.bbox = Some(reply.bbox);
        if hit.pnu.is_empty() && !reply.pnu.is_empty() {
            hit.pnu = reply.pnu;
        }
    }
}

fn addr_matches_expected_locality(addr: &str, expected_area: &[String]) -> bool {
    let a = addr.trim();
    if a.is_empty() {
        return true;
    }
    let tokens: Vec<&str> = a.split_whitespace().collect();
    if let (Some(first), Some(want_sido)) = (tokens.first(), expected_area.first()) {
        if !KoreaRegionCatalog::sido_equivalent(first, want_sido) {
            return false;
        }
    }
    let Some(want_loc) = expected_area.last() else {
        return true;
    };
    if !tokens.contains(&want_loc.as_str()) {
        return false;
    }
    if want_loc.ends_with('리') && expected_area.len() >= 2 {
        let parent = &expected_area[expected_area.len() - 2];
        if (parent.ends_with('읍') || parent.ends_with('면')) && !tokens.contains(&parent.as_str()) {
            return false;
        }
    }
    true
}

fn format_pnu_hit_title(addr: &str, jibun: &str, expected_label: &str) -> String {
    let a = addr.trim();
    if a.is_empty() {
        return expected_label.to_owned();
    }
    if extract_lot_tail(a).is_some() {
        return a.to_owned();
    }
    let j = jibun.trim().trim_end_matches(|c: char| !c.is_ascii_digit());
    if !j.is_empty() {
        format!("{a} {j}")
    } else {
        expected_label.to_owned()
    }
}

/// Authoritative Tier-0 lookup: queries `LP_PA_CBND_BUBUN` directly by 19-digit PNU (5 s cap).
/// Returns `Ok(Some(hit))` on exact verified match, `Ok(None)` on `NOT_FOUND`, transient error,
/// or locality mismatch (falling back to Tier 1/2), and `Err(...)` immediately on cancel or key error.
pub(super) fn lookup_parcel_by_pnu_sync(
    pnu19: &str,
    expected_area: &[String],
    expected_label: &str,
    key: &str,
    give_up: &dyn Fn() -> bool,
) -> Result<Option<LocationHit>, String> {
    if give_up() {
        return Err("cancelled".to_owned());
    }
    let flt = percent_encode(&format!("pnu:=:{pnu19}"));
    let key_enc = percent_encode(key.trim());
    let url = format!(
        "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LP_PA_CBND_BUBUN&size=1&page=1&crs=EPSG:4326&geometry=true&attribute=true&attrFilter={flt}&key={key_enc}"
    );
    let body = match http_get_bytes_until_timeout(&url, 5, give_up) {
        Ok(b) => b,
        Err(e) if e == "cancelled" => return Err(e),
        Err(_) => return Ok(None),
    };
    if let Ok(root) = serde_json::from_slice::<Value>(&body) {
        let status = root.pointer("/response/status").and_then(Value::as_str).unwrap_or("");
        let code = root.pointer("/response/error/code").and_then(Value::as_str).unwrap_or("");
        if matches!(code, "INVALID_KEY" | "INCORRECT_KEY" | "OVER_LIMIT") {
            let msg = VworldClient::admin_boundary_error(status, code)
                .unwrap_or("VWorld API 키를 확인해 주세요.");
            return Err(msg.to_owned());
        }
        if status.eq_ignore_ascii_case("NOT_FOUND") {
            return Ok(None);
        }
    }
    let Some(reply) = parse_parcel_polygon_full(&body) else {
        return Ok(None);
    };
    // Strictly verify returned PNU and locality token so stale/drifted codes never return wrong parcel.
    if reply.pnu != pnu19 || !addr_matches_expected_locality(&reply.addr, expected_area) {
        return Ok(None);
    }
    let [lon, lat] = reply.interior_lon_lat;
    if !(124.0..=132.0).contains(&lon) || !(33.0..=39.0).contains(&lat) {
        return Ok(None);
    }
    let title = format_pnu_hit_title(&reply.addr, &reply.jibun, expected_label);
    Ok(Some(LocationHit {
        title: title.clone(),
        detail: title,
        lon,
        lat,
        bbox: Some(reply.bbox),
        pnu: reply.pnu,
        ring_wgs84: reply.ring,
    }))
}
