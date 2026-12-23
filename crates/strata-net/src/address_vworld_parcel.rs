//! Exact VWorld Geocoder 2.0 parcel lookup (`getCoord&type=parcel&refine=false`),
//! Tier-0 PNU coordination (`address_vworld_pnu`), and shorthand parcel candidate search.

use std::collections::BTreeSet;

use serde_json::Value;

use super::address_geocode::{http_get_bytes_until, parcel_not_found_msg, read_json_coord};
use super::address_parcel::{
    build_pnu_19, format_parcel_lot, matches_loose_parcel, normalize_parcel_input,
    parse_lot_number_token, parse_parcel_address, percent_encode, same_parcel, LooseParcelQuery,
    ParcelAddress,
};
use super::address_vworld_pnu::{enrich_parcel_polygon, lookup_parcel_by_pnu_sync};
use super::address_vworld_search::search_vworld_sync;
use super::{KoreaRegionCatalog, LocationHit};

#[cfg(test)]
pub(super) use super::address_vworld_pnu::parse_parcel_polygon_reply;

fn vworld_geocoder_parcel_url(address: &str, key: &str) -> String {
    let addr_enc = percent_encode(address);
    let key_enc = percent_encode(key);
    format!(
        "https://api.vworld.kr/req/address?service=address&request=getCoord&version=2.0&crs=EPSG:4326&address={addr_enc}&refine=false&simple=false&format=json&type=parcel&key={key_enc}"
    )
}

/// Splits optional leading `리` token from VWorld Geocoder `level5` (e.g. `"신덕리 산 12-3임"` ->
/// `(Some("신덕리"), "산 12-3임")`) and verifies exact `(mountain, main, sub)` match.
fn parse_level5_with_optional_ri(level5: &str) -> Option<(Option<String>, bool, u32, u32)> {
    let norm = normalize_parcel_input(level5);
    let mut tokens: Vec<&str> = norm.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }
    let leading_ri = if tokens.len() >= 2 && tokens[0].ends_with('리') {
        Some(tokens.remove(0).to_owned())
    } else {
        None
    };
    let rest = tokens.join(" ");
    let trimmed = rest.trim();
    let (mountain, lot_part) = if let Some(r) = trimmed.strip_prefix('산') {
        (true, r.trim())
    } else {
        (false, trimmed)
    };
    let (main, sub) = parse_lot_number_token(lot_part, true)?;
    Some((leading_ri, mountain, main, sub))
}

fn structure_matches_area(
    structure: Option<&Value>,
    level5_ri: Option<&str>,
    expected: &ParcelAddress,
) -> bool {
    let Some(st) = structure else { return false };
    let level1 = st.get("level1").and_then(Value::as_str).unwrap_or("").trim();
    if level1.is_empty() || !KoreaRegionCatalog::sido_equivalent(level1, &expected.area[0]) {
        return false;
    }
    let level2 = st.get("level2").and_then(Value::as_str).unwrap_or("").trim();
    let level4l = st.get("level4L").and_then(Value::as_str).unwrap_or("").trim();
    if expected.area[0] != "세종특별자치시" && expected.area.len() >= 2 {
        let l2_tokens: Vec<&str> = level2.split_whitespace().collect();
        if !l2_tokens.contains(&expected.area[1].as_str()) {
            return false;
        }
        if expected.area.len() >= 3
            && expected.area[2].ends_with('구')
            && !l2_tokens.contains(&expected.area[2].as_str())
        {
            return false;
        }
    }
    if let Some(want_loc) = expected.area.last() {
        let mut loc_tokens: Vec<&str> = level4l.split_whitespace().collect();
        if let Some(ri) = level5_ri {
            loc_tokens.push(ri);
        }
        if !loc_tokens.contains(&want_loc.as_str()) {
            return false;
        }
        // When expected has both `읍/면` and `리` (e.g. `임하면`, `신덕리`), verify the parent `읍/면` too.
        if want_loc.ends_with('리') && expected.area.len() >= 2 {
            let parent = &expected.area[expected.area.len() - 2];
            if (parent.ends_with('읍') || parent.ends_with('면')) && !loc_tokens.contains(&parent.as_str()) {
                return false;
            }
        }
    }
    true
}

/// Parses a VWorld Geocoder 2.0 `getCoord&type=parcel&refine=false` JSON response and verifies
/// that BOTH the returned region (including `읍·면·리`) and exact lot match `expected`.
pub(super) fn parse_vworld_geocoder_parcel(body: &[u8], expected: &ParcelAddress) -> Option<LocationHit> {
    let root: Value = serde_json::from_slice(body).ok()?;
    let resp = root.get("response")?;
    if !resp.get("status").and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("OK")) {
        return None;
    }
    let pt = resp.pointer("/result/point")?;
    let lon = read_json_coord(pt.get("x"))?;
    let lat = read_json_coord(pt.get("y"))?;
    if !(124.0..=132.0).contains(&lon) || !(33.0..=39.0).contains(&lat) {
        return None;
    }
    let refined_text = resp.pointer("/refined/text").and_then(Value::as_str).unwrap_or("").trim();
    let structure = resp.pointer("/refined/structure");
    let level5 = structure.and_then(|s| s.get("level5")).and_then(Value::as_str).unwrap_or("").trim();
    let cleaned_text = refined_text.trim_end_matches(|c: char| !c.is_ascii_digit());

    let verified = if let Some(parsed_refined) = parse_parcel_address(refined_text).or_else(|| parse_parcel_address(cleaned_text)) {
        same_parcel(expected, &parsed_refined)
    } else if !level5.is_empty() {
        parse_level5_with_optional_ri(level5).is_some_and(|(ri, mtn, main, sub)| {
            mtn == expected.mountain
                && main == expected.main
                && sub == expected.sub
                && structure_matches_area(structure, ri.as_deref(), expected)
        })
    } else {
        false
    };
    if !verified {
        return None;
    }

    let bjd10 = structure
        .and_then(|s| s.get("level4LC"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|c| c.len() == 10 && c.chars().all(|ch| ch.is_ascii_digit()));
    // Geocoder `level4LC` for a rural `리` often returns the parent `읍·면` code ending in `"00"`;
    // skip synthesizing a bogus PNU in that case so Tier 3 enriches via `POINT(lon lat)`.
    let want_is_ri = expected.area.last().is_some_and(|t| t.ends_with('리'));
    let pnu = bjd10
        .filter(|c| !(want_is_ri && c.ends_with("00")))
        .and_then(|c| build_pnu_19(c, expected.mountain, expected.main, expected.sub))
        .unwrap_or_default();
    let fallback_title = format!(
        "{} {}",
        expected.area.join(" "),
        format_parcel_lot(expected.mountain, expected.main, expected.sub)
    );
    let title = if refined_text.is_empty() { fallback_title } else { refined_text.to_owned() };
    Some(LocationHit {
        title: title.clone(),
        detail: title,
        lon,
        lat,
        bbox: None,
        pnu,
        ring_wgs84: Vec::new(),
    })
}

fn try_geocoder_parcel(
    query: &str,
    expected: &ParcelAddress,
    key: &str,
    give_up: &dyn Fn() -> bool,
) -> Result<Option<LocationHit>, String> {
    let geo_url = vworld_geocoder_parcel_url(query, key);
    if let Ok(body) = http_get_bytes_until(&geo_url, give_up) {
        if let Some(mut hit) = parse_vworld_geocoder_parcel(&body, expected) {
            enrich_parcel_polygon(&mut hit, key, give_up);
            return Ok(Some(hit));
        }
    } else if give_up() {
        return Err("cancelled".to_owned());
    }
    Ok(None)
}

/// Tier 0 (Direct 19-digit PNU on `LP_PA_CBND_BUBUN`) -> Tier 1 (VWorld Geocoder `refine=false`)
/// -> Tier 2 (VWorld Search exact PNU) -> Tier 3 (polygon enrichment).
pub(super) fn search_exact_parcel_sync(
    parsed: &ParcelAddress,
    bjd_code10: Option<&str>,
    key: &str,
    give_up: &dyn Fn() -> bool,
) -> Result<Vec<LocationHit>, String> {
    if give_up() {
        return Err("cancelled".to_owned());
    }
    let lot_str = format_parcel_lot(parsed.mountain, parsed.main, parsed.sub);
    let normalized_q = format!("{} {lot_str}", parsed.area.join(" "));
    // Tier 0: direct authoritative 19-digit PNU lookup when user picked a verified boundary code.
    if let Some(pnu19) = bjd_code10.and_then(|c| build_pnu_19(c, parsed.mountain, parsed.main, parsed.sub)) {
        if let Some(hit) = lookup_parcel_by_pnu_sync(&pnu19, &parsed.area, &normalized_q, key, give_up)? {
            return Ok(vec![hit]);
        }
    }
    // Tier 1: exact Geocoder lookup (fast, authoritative even when Search API returns >1000 fuzzy hits).
    if let Some(hit) = try_geocoder_parcel(&normalized_q, parsed, key, give_up)? {
        return Ok(vec![hit]);
    }
    // Legacy sido retry when VWorld Geocoder lags behind merged `전남광주통합특별시`.
    let legacy_q = parsed
        .area
        .get(1)
        .and_then(|city| KoreaRegionCatalog::legacy_sido_for_city(&parsed.area[0], city))
        .map(|legacy| {
            let mut area = parsed.area.clone();
            area[0] = legacy.to_owned();
            format!("{} {lot_str}", area.join(" "))
        });
    if let Some(ref lq) = legacy_q {
        if let Some(hit) = try_geocoder_parcel(lq, parsed, key, give_up)? {
            return Ok(vec![hit]);
        }
    }
    // Tier 2: VWorld Search API with strict 19-digit PNU verification.
    let mut hits = match search_vworld_sync(&normalized_q, true, false, key, give_up) {
        Ok(h) => h,
        Err(_) if legacy_q.is_some() => {
            search_vworld_sync(legacy_q.as_deref().unwrap_or(&normalized_q), true, false, key, give_up)?
        }
        Err(e) => return Err(e),
    };
    if hits.len() == 1 {
        enrich_parcel_polygon(&mut hits[0], key, give_up);
    }
    Ok(hits)
}

/// Shorthand parcel search (e.g. `방촌동 123-4`) returning exact-lot candidates for user selection.
pub(super) fn search_loose_parcel_sync(
    loose: &LooseParcelQuery,
    key: &str,
    give_up: &dyn Fn() -> bool,
) -> Result<Vec<LocationHit>, String> {
    if give_up() {
        return Err("cancelled".to_owned());
    }
    let q = format!(
        "{} {}",
        loose.area_suffix.join(" "),
        format_parcel_lot(loose.mountain, loose.main, loose.sub)
    );
    let q_enc = percent_encode(&q);
    let key_enc = percent_encode(key);
    let url = format!(
        "https://api.vworld.kr/req/search?service=search&request=search&version=2.0&crs=EPSG:4326&size=100&page=1&query={q_enc}&type=ADDRESS&category=PARCEL&format=json&errorformat=json&key={key_enc}"
    );
    let body = http_get_bytes_until(&url, give_up).map_err(|e| {
        if e == "cancelled" {
            e
        } else {
            "지번 검색 서버에 연결하지 못했습니다. 인터넷 연결을 확인한 뒤 다시 검색하세요.".to_owned()
        }
    })?;
    let root: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if root.pointer("/response/status").and_then(Value::as_str) != Some("OK") {
        return Err(parcel_not_found_msg());
    }
    let items = root.pointer("/response/result/items").and_then(Value::as_array).ok_or_else(parcel_not_found_msg)?;
    let mut seen_pnus = BTreeSet::new();
    let mut hits = Vec::new();
    for o in items {
        let parcel_str = o.pointer("/address/parcel").and_then(Value::as_str).unwrap_or("");
        let Some(res_addr) = parse_parcel_address(parcel_str) else { continue };
        if !matches_loose_parcel(loose, &res_addr) {
            continue;
        }
        let pnu = o.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
        if pnu.len() != 19 || !pnu.chars().all(|c| c.is_ascii_digit()) || !seen_pnus.insert(pnu.clone()) {
            continue;
        }
        let (Some(lon), Some(lat)) = (
            read_json_coord(o.pointer("/point/x")),
            read_json_coord(o.pointer("/point/y")),
        ) else {
            continue;
        };
        if !(124.0..=132.0).contains(&lon) || !(33.0..=39.0).contains(&lat) {
            continue;
        }
        hits.push(LocationHit {
            title: parcel_str.to_owned(),
            detail: parcel_str.to_owned(),
            lon,
            lat,
            bbox: None,
            pnu,
            ring_wgs84: Vec::new(),
        });
    }
    if hits.is_empty() {
        return Err(parcel_not_found_msg());
    }
    if hits.len() == 1 {
        enrich_parcel_polygon(&mut hits[0], key, give_up);
    }
    Ok(hits)
}
