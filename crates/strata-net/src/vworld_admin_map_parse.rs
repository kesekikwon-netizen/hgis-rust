//! VWorld administrative boundary JSON parser (`LT_C_ADSIDO_INFO`, `LT_C_ADSIGG_INFO`,
//! `LT_C_ADEMD_INFO`, `LT_C_ADRI_INFO`) with `전남광주통합특별시` equivalence and `시 구` preservation.

use serde_json::Value;

use super::{AdminBoundaryFeature, AdminBoundaryLevel};
use crate::address_search::KoreaRegionCatalog;
use crate::heritage_region::{parse_geojson_polygons, region_of_address};
use crate::vworld_client::VworldClient;

fn short_sido_name(full: &str) -> String {
    let canon = KoreaRegionCatalog::canonical_sido(full);
    if canon == "전남광주통합특별시" {
        return "전남·광주".to_owned();
    }
    KoreaRegionCatalog::all_sido()
        .iter()
        .find(|s| s.name == canon)
        .map_or_else(|| full.to_owned(), |s| s.short_name.to_owned())
}

fn prop_str(props: &Value, keys: &[&str]) -> String {
    for &k in keys {
        if let Some(v) = props.get(k) {
            if let Some(s) = v.as_str() {
                let t = s.trim();
                if !t.is_empty() {
                    return t.to_owned();
                }
            } else if let Some(n) = v.as_i64() {
                return n.to_string();
            }
        }
    }
    String::new()
}

fn ring_bbox_area(ring: &[[f64; 2]]) -> f64 {
    let (mut w, mut s, mut e, mut n) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &[lon, lat] in ring {
        if lon.is_finite() && lat.is_finite() {
            w = w.min(lon);
            s = s.min(lat);
            e = e.max(lon);
            n = n.max(lat);
        }
    }
    if w.is_finite() && e > w && n > s { (e - w) * (n - s) } else { 0.0 }
}

fn polygons_bbox(polygons: &[Vec<Vec<[f64; 2]>>]) -> Option<[f64; 4]> {
    let (mut w, mut s, mut e, mut n) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for poly in polygons {
        if let Some(ext) = poly.first() {
            for &[lon, lat] in ext {
                if lon.is_finite() && lat.is_finite() {
                    w = w.min(lon);
                    s = s.min(lat);
                    e = e.max(lon);
                    n = n.max(lat);
                }
            }
        }
    }
    (w.is_finite() && s.is_finite() && e.is_finite() && n.is_finite() && w < e && s < n)
        .then_some([w, s, e, n])
}

/// Preserves `"{시} {구}"` (e.g. `"포항시 남구"`) from `full_nm` instead of bare `"남구"`.
fn sigungu_display_name(sig: &str, full: &str) -> String {
    let tokens: Vec<&str> = full.split_whitespace().collect();
    if tokens.len() >= 3 && KoreaRegionCatalog::is_known_sido(tokens[0]) {
        let joined = tokens[1..].join(" ");
        if !joined.is_empty() {
            return joined;
        }
    }
    if !sig.is_empty() {
        sig.to_owned()
    } else {
        tokens.last().copied().unwrap_or("").to_owned()
    }
}

fn full_matches_sido(full: &str, want_sido: &str) -> bool {
    if full.is_empty() {
        return true;
    }
    if let Some(first) = full.split_whitespace().next() {
        if KoreaRegionCatalog::sido_equivalent(first, want_sido) {
            return true;
        }
    }
    region_of_address(full).is_some_and(|r| KoreaRegionCatalog::sido_equivalent(&r.sido, want_sido))
}

fn full_has_exact_token(full: &str, want: &str) -> bool {
    full.is_empty() || full.split_whitespace().any(|t| t == want)
}

/// Parses a VWorld `LT_C_ADSIDO_INFO` / `LT_C_ADSIGG_INFO` / `LT_C_ADEMD_INFO` / `LT_C_ADRI_INFO`
/// GeoJSON reply, optionally filtering by parent `(sido, city, emd)` and exact code prefix.
pub fn parse_admin_boundary_features_with_emd(
    body: &[u8],
    level: AdminBoundaryLevel,
    filter_sido: Option<&str>,
    filter_city: Option<&str>,
    filter_emd: Option<&str>,
    code_prefix: Option<&str>,
) -> Result<Vec<AdminBoundaryFeature>, String> {
    let root: Value = serde_json::from_slice(body).map_err(|_| "행정경계 응답을 읽지 못했습니다.".to_owned())?;
    let resp = root.get("response").ok_or_else(|| "행정경계 응답 형식이 올바르지 않습니다.".to_owned())?;
    let status = resp.get("status").and_then(Value::as_str).unwrap_or("");
    if status.eq_ignore_ascii_case("NOT_FOUND") {
        return Ok(Vec::new());
    }
    if !status.eq_ignore_ascii_case("OK") {
        let code = resp.pointer("/error/code").and_then(Value::as_str).unwrap_or("");
        return Err(VworldClient::admin_boundary_error(status, code).unwrap_or("행정경계 서버 오류").to_owned());
    }
    let Some(features) = resp.pointer("/result/featureCollection/features").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let canon_filter_sido = filter_sido.map(KoreaRegionCatalog::canonical_sido).filter(|s| !s.is_empty());
    let trim_filter_city = filter_city.map(str::trim).filter(|s| !s.is_empty());
    let trim_filter_emd = filter_emd.map(str::trim).filter(|s| !s.is_empty());
    let pfx = code_prefix.map(str::trim).filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));

    let mut out = Vec::new();
    for feat in features {
        let props = feat.get("properties").unwrap_or(&Value::Null);
        let (name, short_name, full_name, code) = match level {
            AdminBoundaryLevel::Sido => {
                let raw = prop_str(props, &["ctp_kor_nm", "full_nm"]);
                if raw.is_empty() { continue; }
                let canon = KoreaRegionCatalog::canonical_sido(&raw);
                let short = short_sido_name(&canon);
                (canon.clone(), short, canon, prop_str(props, &["ctprvn_cd"]))
            }
            AdminBoundaryLevel::Sigungu => {
                let full = prop_str(props, &["full_nm"]);
                let sig = prop_str(props, &["sig_kor_nm"]);
                let code = prop_str(props, &["sig_cd"]);
                if let Some(p) = pfx.filter(|p| *p != "12") {
                    if !code.is_empty() && !code.starts_with(p) { continue; }
                }
                if let Some(ref want_sido) = canon_filter_sido {
                    if !full_matches_sido(&full, want_sido) { continue; }
                }
                let display = sigungu_display_name(&sig, &full);
                if display.is_empty() { continue; }
                let full_out = if full.is_empty() { display.clone() } else { full };
                (display.clone(), display, full_out, code)
            }
            AdminBoundaryLevel::Emd => {
                let full = prop_str(props, &["full_nm"]);
                let emd = prop_str(props, &["emd_kor_nm"]);
                let code = prop_str(props, &["emd_cd"]);
                if let Some(p) = pfx {
                    if !code.is_empty() && !code.starts_with(p) { continue; }
                }
                if let Some(ref want_sido) = canon_filter_sido {
                    if !full_matches_sido(&full, want_sido) { continue; }
                }
                let is_sejong = canon_filter_sido.as_deref() == Some("세종특별자치시") || trim_filter_city == Some("세종시");
                if is_sejong {
                    if !full.is_empty() && !full.contains("세종") { continue; }
                } else if let Some(want_city) = trim_filter_city {
                    if !full.is_empty() && !want_city.split_whitespace().all(|tok| full_has_exact_token(&full, tok)) {
                        continue;
                    }
                }
                let display = if !emd.is_empty() { emd } else { full.split_whitespace().last().unwrap_or("").to_owned() };
                if display.is_empty() { continue; }
                let full_out = if full.is_empty() { display.clone() } else { full };
                (display.clone(), display, full_out, code)
            }
            AdminBoundaryLevel::Ri => {
                let full = prop_str(props, &["full_nm"]);
                let li = prop_str(props, &["li_kor_nm"]);
                let code = prop_str(props, &["li_cd"]);
                if let Some(p) = pfx {
                    if !code.is_empty() && !code.starts_with(p) { continue; }
                }
                if let Some(ref want_sido) = canon_filter_sido {
                    if !full_matches_sido(&full, want_sido) { continue; }
                }
                if let Some(want_emd) = trim_filter_emd {
                    if !full_has_exact_token(&full, want_emd) { continue; }
                }
                let is_sejong = canon_filter_sido.as_deref() == Some("세종특별자치시") || trim_filter_city == Some("세종시");
                if !is_sejong {
                    if let Some(want_city) = trim_filter_city {
                        if !full.is_empty() && !want_city.split_whitespace().all(|tok| full_has_exact_token(&full, tok)) {
                            continue;
                        }
                    }
                }
                let display = if !li.is_empty() { li } else { full.split_whitespace().last().unwrap_or("").to_owned() };
                if display.is_empty() { continue; }
                let full_out = if full.is_empty() { display.clone() } else { full };
                (display.clone(), display, full_out, code)
            }
        };

        let mut polygons: Vec<Vec<Vec<[f64; 2]>>> = parse_geojson_polygons(feat.get("geometry").unwrap_or(&Value::Null))
            .into_iter()
            .filter(|poly| poly.first().is_some_and(|ext| ext.len() >= 3))
            .collect();
        if polygons.is_empty() { continue; }
        // Sort by exterior bbox area descending so mainland/largest islands are always kept.
        polygons.sort_by(|a, b| ring_bbox_area(&b[0]).total_cmp(&ring_bbox_area(&a[0])));
        polygons.truncate(16);
        let Some(bbox_wgs84) = polygons_bbox(&polygons) else { continue };
        out.push(AdminBoundaryFeature { name, short_name, full_name, code, bbox_wgs84, polygons });
    }
    Ok(out)
}
