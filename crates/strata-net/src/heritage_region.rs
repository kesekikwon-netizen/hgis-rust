//! Which city the survey area lies in (`target/cpp-ref/src/core/HeritageRegionResolver.cpp`): the heritage
//! intranet gives its data by city, so one point of the survey area is asked of VWorld's address service
//! with the user's key. This file builds the question and reads the answer; it sends nothing.

pub use crate::address_search::KoreaRegionCatalog;

#[cfg(test)]
#[path = "heritage_region_tests.rs"]
mod tests;

/// Why no city could be given (`:296-345`).
pub const NO_KEY: &str = "VWorld 키가 없어 시·군을 판정하지 못했습니다. 더보기에서 키를 넣거나 시·군을 직접 고르세요.";
pub const NOT_REACHED: &str = "행정구역 서버에 연결하지 못했습니다. 인터넷 연결을 확인한 뒤 다시 누르세요.";
pub const NOT_FOUND: &str = "좌표로 시·군을 찾지 못했습니다. 시·군을 직접 고르세요.";
/// The service is given this long (`:56`).
pub const TIMEOUT_SECS: u64 = 15;
/// Adjacent 시·군 within this distance of the survey area are auto-selected ON by default.
pub const NEARBY_AUTO_M: f64 = 1_000.0;
/// Adjacent 시·군 within this distance are listed in the dialog (`HeritageNearbyRegions.h`).
pub const NEARBY_LIST_M: f64 = 5_000.0;

/// A province and a city of it, by the names of the list the dialog offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeritageRegion {
    pub sido: String,
    pub city: String,
}

/// One 시·군·구 boundary feature returned by VWorld `LT_C_ADSIGG_INFO` in EPSG:4326 (`[lon, lat]`).
#[derive(Debug, Clone, PartialEq)]
pub struct DistrictFeature {
    pub region: HeritageRegion,
    pub polygons: Vec<Vec<Vec<[f64; 2]>>>,
}

/// Parsed answer of `LT_C_ADSIGG_INFO` (`HeritageNearbyRegions.cpp:89-132`).
#[derive(Debug, Clone, PartialEq)]
pub struct DistrictReply {
    pub features: Vec<DistrictFeature>,
    pub more: bool,
}

/// Whether two regions name the same canonical 시·도 and 시·군 (`HeritageFetchPlan.cpp:15-18`).
#[must_use]
pub fn same_region(a: &HeritageRegion, b: &HeritageRegion) -> bool {
    KoreaRegionCatalog::canonical_sido(&a.sido) == KoreaRegionCatalog::canonical_sido(&b.sido)
        && a.city.trim() == b.city.trim()
}

/// Human-readable label for a region (`HeritageFetchPlan.cpp:8-13`).
#[must_use]
pub fn display_region(region: &HeritageRegion) -> String {
    let s = region.sido.trim();
    let c = region.city.trim();
    if s.is_empty() || c.is_empty() {
        String::new()
    } else if s == c {
        s.to_owned()
    } else {
        format!("{s} {c}")
    }
}

/// Deduplicated follow-up cities, excluding the primary (`HeritageFetchPlan.cpp:20-32`).
#[must_use]
pub fn normalized_follow_ups(first: &HeritageRegion, picked: &[HeritageRegion]) -> Vec<HeritageRegion> {
    let mut out: Vec<HeritageRegion> = Vec::new();
    for candidate in picked {
        let sido = KoreaRegionCatalog::canonical_sido(&candidate.sido);
        let city = candidate.city.trim().to_owned();
        if sido.is_empty() || city.is_empty() {
            continue;
        }
        let item = HeritageRegion { sido, city };
        if same_region(&item, first) || out.iter().any(|kept| same_region(kept, &item)) {
            continue;
        }
        out.push(item);
    }
    out
}

/// VWorld Data API URL for `LT_C_ADSIGG_INFO` in EPSG:4326 (`HeritageNearbyRegions.cpp:65-87`).
#[must_use]
pub fn districts_url(key: &str, bbox_wgs84: [f64; 4]) -> String {
    let [min_x, min_y, max_x, max_y] = bbox_wgs84;
    format!(
        "https://api.vworld.kr/req/data?service=data&version=2.0&request=GetFeature&format=json&data=LT_C_ADSIGG_INFO&size=100&page=1&crs=EPSG:4326&geometry=true&attribute=true&geomFilter=BOX({min_x:.8},{min_y:.8},{max_x:.8},{max_y:.8})&key={key}"
    )
}

fn parse_ring(value: &serde_json::Value) -> Vec<[f64; 2]> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pt| {
            let arr = pt.as_array()?;
            let lon = arr.first()?.as_f64()?;
            let lat = arr.get(1)?.as_f64()?;
            (lon.is_finite() && lat.is_finite()).then_some([lon, lat])
        })
        .collect()
}

fn parse_polygon_rings(value: &serde_json::Value) -> Vec<Vec<[f64; 2]>> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(parse_ring)
        .filter(|ring| ring.len() >= 3)
        .collect()
}

pub(crate) fn parse_geojson_polygons(geom: &serde_json::Value) -> Vec<Vec<Vec<[f64; 2]>>> {
    let coords = &geom["coordinates"];
    match geom["type"].as_str() {
        Some("Polygon") => {
            let poly = parse_polygon_rings(coords);
            if poly.is_empty() { Vec::new() } else { vec![poly] }
        }
        Some("MultiPolygon") => coords
            .as_array()
            .into_iter()
            .flatten()
            .map(parse_polygon_rings)
            .filter(|poly| !poly.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// Parses a VWorld `LT_C_ADSIGG_INFO` GeoJSON response (`HeritageNearbyRegions.cpp:89-132`).
/// Returns `None` if the response status is neither `OK` nor `NOT_FOUND`.
#[must_use]
pub fn parse_districts(body: &[u8]) -> Option<DistrictReply> {
    let root: serde_json::Value = serde_json::from_slice(body).ok()?;
    let response = &root["response"];
    let status = response["status"].as_str().unwrap_or_default();
    if status.eq_ignore_ascii_case("NOT_FOUND") {
        return Some(DistrictReply { features: Vec::new(), more: false });
    }
    if !status.eq_ignore_ascii_case("OK") {
        return None;
    }
    let mut features = Vec::new();
    for feat in response["result"]["featureCollection"]["features"].as_array().into_iter().flatten() {
        let Some(name) = feat["properties"]["full_nm"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(region) = region_of_address(name) else {
            continue;
        };
        let polygons = parse_geojson_polygons(&feat["geometry"]);
        if polygons.is_empty() {
            continue;
        }
        features.push(DistrictFeature { region, polygons });
    }
    let total_pages = response["page"]["total"]
        .as_u64()
        .or_else(|| response["page"]["total"].as_str().and_then(|s| s.parse::<u64>().ok()))
        .unwrap_or(1);
    Some(DistrictReply { features, more: total_pages > 1 })
}

/// The question for a point in degrees (WGS 84).
#[must_use]
pub fn address_url(key: &str, lon: f64, lat: f64) -> String {
    format!("https://api.vworld.kr/req/address?service=address&request=getAddress&version=2.0&crs=EPSG:4326&point={lon:.8},{lat:.8}&format=json&type=both&zipcode=false&simple=false&key={key}")
}

/// The province and the city an address names.
#[must_use]
pub fn region_of_address(text: &str) -> Option<HeritageRegion> {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if words.first() == Some(&"대한민국") {
        words.remove(0);
    }
    // The province is one of the first two words (`:131-140`).
    let known = |name: &str| KoreaRegionCatalog::all_sido().iter().any(|sido| sido.name == name);
    let (at, sido) = words.iter().take(2).enumerate().map(|(at, word)| (at, KoreaRegionCatalog::canonical_sido(word))).find(|(_, sido)| known(sido))?;
    let cities = KoreaRegionCatalog::cities_of(&sido);
    let rest = &words[at + 1..];
    // Two words first: 「수원시 장안구」 folds into the 「수원시」 of the list (`:145-159`).
    let listed = [2, 1].into_iter().filter(|take| rest.len() >= *take).find_map(|take| {
        let joined = rest[..take].join(" ");
        cities.iter().find(|city| **city == joined).or_else(|| cities.iter().find(|city| joined.starts_with(&format!("{city} ")))).cloned()
    });
    // A name the list does not know (a new or renamed city): the first word ending in 시, 군 or 구.
    let unlisted = || rest.iter().find(|word| ["시", "군", "구"].iter().any(|end| word.ends_with(end))).map(|word| (*word).to_owned());
    // A province with one city, as 세종.
    let only = || (cities.len() == 1).then(|| cities[0].clone());
    let city = listed.or_else(unlisted).or_else(only)?;
    Some(HeritageRegion { sido, city })
}

/// Reads the answer of the service: the city, or `None` when the answer names none.
///
/// # Errors
/// The answer is not OK; the words are for the user and never hold the server's text.
pub fn parse_address(body: &[u8]) -> Result<Option<HeritageRegion>, String> {
    let root: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let response = &root["response"];
    if !response["status"].as_str().is_some_and(|status| status.eq_ignore_ascii_case("OK")) {
        // Neither the server's text nor the request is repeated: either can hold the key.
        return Err(match response["error"]["code"].as_str() {
            Some(code @ ("INVALID_KEY" | "INCORRECT_KEY")) => format!("VWorld API 키가 서버에서 거절되었습니다 ({code}).\n더보기 → API 키 입력에서 유효한 VWorld 키를 저장한 뒤 다시 누르세요.\n이 키는 조사구역의 자동 시·도 판정과 지적도에 함께 사용됩니다."),
            _ => "VWorld에서 조사구역의 주소를 받지 못했습니다. 잠시 뒤 다시 시도하세요.".to_owned(),
        });
    }
    let text = |value: &serde_json::Value| value.as_str().map(str::trim).unwrap_or_default().to_owned();
    for item in response["result"].as_array().into_iter().flatten() {
        let (level1, level2) = (text(&item["structure"]["level1"]), text(&item["structure"]["level2"]));
        let by_structure = (!level1.is_empty()).then(|| region_of_address(&format!("{level1} {level2}"))).flatten();
        if let Some(region) = by_structure.or_else(|| region_of_address(&text(&item["text"]))) {
            return Ok(Some(region));
        }
    }
    Ok(None)
}
