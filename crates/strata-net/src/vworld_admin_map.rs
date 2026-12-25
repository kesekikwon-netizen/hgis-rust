//! Interactive Korea administrative boundary map loader (VWorld Data API 2.0:
//! `LT_C_ADSIDO_INFO`, `LT_C_ADSIGG_INFO`, `LT_C_ADEMD_INFO`, `LT_C_ADRI_INFO`).
//! Preserves polygon exterior + interior hole rings for accurate enclave hit-testing,
//! handles Sejong (`세종특별자치시`) and merged `전남광주통합특별시`, and caches locally.

use serde::{Deserialize, Serialize};

use super::vworld_wms::{percent_encode, VworldClient};
use crate::address_search::KoreaRegionCatalog;
use crate::reference_http::reference_get_from;

#[path = "vworld_admin_map_parse.rs"]
mod parse;
pub use parse::parse_admin_boundary_features_with_emd;

/// Administrative hierarchy level for the interactive region boundary selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AdminBoundaryLevel {
    Sido,
    Sigungu,
    Emd,
    Ri,
}

/// One administrative boundary feature in EPSG:4326 (`[lon, lat]`).
/// `polygons` holds `[exterior, hole1, hole2, ...]` per polygon so enclave cities (`서울`, `대구`,
/// `대전`, `세종`, `광주`) never false-hit inside surrounding provinces (`경기`, `경북`, `충남`, `전남`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminBoundaryFeature {
    pub name: String,
    pub short_name: String,
    pub full_name: String,
    pub code: String,
    /// `[west, south, east, north]` in EPSG:4326.
    pub bbox_wgs84: [f64; 4],
    /// Polygons (`Vec<Ring>` where ring 0 is exterior and rings 1.. are holes) in EPSG:4326.
    pub polygons: Vec<Vec<Vec<[f64; 2]>>>,
}

/// Normalizes an `emd_cd` (8 or 10 ASCII digits) to an 8-digit prefix (`sig_cd + emd`).
#[must_use]
pub fn emd_code_prefix8(code: &str) -> Option<&str> {
    let t = code.trim();
    if (t.len() == 8 || t.len() == 10) && t.chars().all(|c| c.is_ascii_digit()) {
        t.get(..8)
    } else {
        None
    }
}

/// Normalizes a terminal `동`/`가`/`로` `emd_cd` (8 or 10 ASCII digits) to a 10-digit legal code.
/// Never returns a code for `읍`/`면` (which require a `리` `li_cd`).
#[must_use]
pub fn terminal_emd_bjd10(emd_name: &str, emd_code: &str) -> Option<String> {
    let name = emd_name.trim();
    if name.ends_with('읍') || name.ends_with('면') {
        return None;
    }
    let code = emd_code.trim();
    if !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match code.len() {
        8 => Some(format!("{code}00")),
        10 => Some(code.to_owned()),
        _ => None,
    }
}

/// Builds VWorld Data API URL for all Korean provinces (`LT_C_ADSIDO_INFO`, EPSG:4326).
#[must_use]
pub fn sido_boundaries_url(api_key: &str) -> String {
    let key = percent_encode(api_key.trim());
    format!(
        "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LT_C_ADSIDO_INFO&size=100&page=1&crs=EPSG:4326&geometry=true&attribute=true&geomFilter=BOX(124.5,33.0,131.9,38.7)&key={key}"
    )
}

/// Builds VWorld Data API URL for `LT_C_ADSIGG_INFO` districts inside one province (`EPSG:4326`).
/// Uses `geomFilter=BOX(...)` for merged `전남광주통합특별시` (`12`) so both `12xxx` and legacy
/// `29xxx`/`46xxx` districts load reliably without `LIKE '%12%'` collisions.
#[must_use]
pub fn sigungu_boundaries_url(
    api_key: &str,
    bbox_wgs84: [f64; 4],
    sido_code_prefix: Option<&str>,
) -> String {
    let key = percent_encode(api_key.trim());
    let [w, s, e, n] = bbox_wgs84;
    if let Some(pfx) = sido_code_prefix
        .filter(|p| p.len() >= 2 && p.chars().all(|c| c.is_ascii_digit()) && !p.starts_with("12"))
    {
        let flt = percent_encode(&format!("sig_cd:like:{}", &pfx[..2]));
        format!(
            "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LT_C_ADSIGG_INFO&size=1000&page=1&crs=EPSG:4326&geometry=true&attribute=true&attrFilter={flt}&key={key}"
        )
    } else {
        format!(
            "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LT_C_ADSIGG_INFO&size=1000&page=1&crs=EPSG:4326&geometry=true&attribute=true&geomFilter=BOX({w:.6},{s:.6},{e:.6},{n:.6})&key={key}"
        )
    }
}

/// Builds VWorld Data API URL for `LT_C_ADEMD_INFO` legal dongs/eups/myeons inside one city (`EPSG:4326`).
#[must_use]
pub fn emd_boundaries_url(
    api_key: &str,
    sido: &str,
    city: &str,
    sig_code_prefix: Option<&str>,
) -> String {
    let key = percent_encode(api_key.trim());
    let canon = KoreaRegionCatalog::canonical_sido(sido);
    let query_sido = KoreaRegionCatalog::legacy_sido_for_city(&canon, city).unwrap_or(canon.as_str());
    let filter = if let Some(pfx) = sig_code_prefix.filter(|p| p.len() >= 5 && p.chars().all(|c| c.is_ascii_digit())) {
        format!("emd_cd:like:{}", &pfx[..5])
    } else if canon == "세종특별자치시" {
        "emd_cd:like:36110".to_owned()
    } else {
        format!("full_nm:like:{} {}", query_sido.trim(), city.trim())
    };
    let flt = percent_encode(&filter);
    format!(
        "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LT_C_ADEMD_INFO&size=1000&page=1&crs=EPSG:4326&geometry=true&attribute=true&attrFilter={flt}&key={key}"
    )
}

/// Builds VWorld Data API URL for `LT_C_ADRI_INFO` rural `리` boundaries inside one `읍`/`면` (`EPSG:4326`).
#[must_use]
pub fn ri_boundaries_url(
    api_key: &str,
    sido: &str,
    city: &str,
    emd: &str,
    emd_code_prefix: Option<&str>,
) -> String {
    let key = percent_encode(api_key.trim());
    let canon = KoreaRegionCatalog::canonical_sido(sido);
    let query_sido = KoreaRegionCatalog::legacy_sido_for_city(&canon, city).unwrap_or(canon.as_str());
    let filter = if let Some(pfx8) = emd_code_prefix.and_then(emd_code_prefix8) {
        format!("li_cd:like:{pfx8}")
    } else if canon == "세종특별자치시" || city.trim() == "세종시" {
        format!("full_nm:like:세종특별자치시 {}", emd.trim())
    } else {
        format!("full_nm:like:{} {} {}", query_sido.trim(), city.trim(), emd.trim())
    };
    let flt = percent_encode(&filter);
    format!(
        "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LT_C_ADRI_INFO&size=1000&page=1&crs=EPSG:4326&geometry=true&attribute=true&attrFilter={flt}&key={key}"
    )
}

/// 4-arg compatibility wrapper for parsing Sido/Sigungu/Emd boundaries.
pub fn parse_admin_boundary_features(
    body: &[u8],
    level: AdminBoundaryLevel,
    filter_sido: Option<&str>,
    filter_city: Option<&str>,
) -> Result<Vec<AdminBoundaryFeature>, String> {
    parse_admin_boundary_features_with_emd(body, level, filter_sido, filter_city, None, None)
}

/// Fetches and parses VWorld administrative boundaries with `Referer: https://localhost`.
pub fn fetch_admin_boundaries(
    url: &str,
    level: AdminBoundaryLevel,
    filter_sido: Option<&str>,
    filter_city: Option<&str>,
    give_up: &dyn Fn() -> bool,
) -> Result<Vec<AdminBoundaryFeature>, String> {
    fetch_admin_boundaries_with_emd(url, level, filter_sido, filter_city, None, None, give_up)
}

/// Fetches and parses VWorld administrative boundaries with optional parent `emd` & code prefix filter.
pub fn fetch_admin_boundaries_with_emd(
    url: &str,
    level: AdminBoundaryLevel,
    filter_sido: Option<&str>,
    filter_city: Option<&str>,
    filter_emd: Option<&str>,
    code_prefix: Option<&str>,
    give_up: &dyn Fn() -> bool,
) -> Result<Vec<AdminBoundaryFeature>, String> {
    let body = reference_get_from(
        url,
        "ka-hgis/0.3",
        Some(VworldClient::REFERER_HEADER),
        15,
        30,
        give_up,
    )
    .map_err(|_| "행정경계 서버에 연결하지 못했습니다.".to_owned())?;
    parse_admin_boundary_features_with_emd(&body, level, filter_sido, filter_city, filter_emd, code_prefix)
}
