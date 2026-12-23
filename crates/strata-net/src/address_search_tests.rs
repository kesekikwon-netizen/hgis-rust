//! `address_search` 시험 — VWorld 응답 해석·지번 질의·좌표 읽기.
//!
//! 원래 `address_search.rs` 안 `mod tests` 를 그대로 옮겼다.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use strata_types::error::StrataResult;

#[test]
fn vworld_address_search_parser_extracts_parcel_coords_and_sido_presets_exist(
) -> StrataResult<()> {
    assert!(!sido_presets().is_empty());
    let sample = r#"{
        "response": {
            "status": "OK",
            "result": {
                "items": [
                    {
                        "title": "경상북도 경주시 인왕동 76",
                        "address": { "parcel": "경상북도 경주시 인왕동 76" },
                        "point": { "x": "129.2247", "y": "35.8347" }
                    }
                ]
            }
        }
    }"#;
    let hits = parse_vworld_search_json(sample.as_bytes())?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "경상북도 경주시 인왕동 76");
    assert!((hits[0].lon - 129.2247).abs() < 1e-4);
    assert!((hits[0].lat - 35.8347).abs() < 1e-4);
    Ok(())
}

#[test]
fn test_region_locator_parsing_chungnam_buyeo_ssangbuk_123_extracts_admin_hierarchy_and_jibun()
{
    let parsed = parse_cadastral_query_ko("충남 부여군 부여읍 쌍북리 123")
        .expect("valid cadastral query should parse");
    assert_eq!(parsed.sido, "충남");
    assert_eq!(parsed.sigungu, "부여군");
    assert_eq!(parsed.eup_myeon_dong, "부여읍");
    assert_eq!(parsed.ri_or_detail, "쌍북리");
    assert_eq!(parsed.jibun, "123");
    assert!(format_geocode_error_ko(GeocodeError::NotFound)
        .contains("해당 지번을 찾을 수 없습니다."));
}

/// `read_json_coord` 는 VWorld 응답의 좌표를 숫자·문자열 모두 받아들인다.
/// clippy `question_mark` 정리(동작 불변) 뒤에도 같은 값을 내는지 고정한다.
#[test]
fn read_json_coord_accepts_numbers_and_strings_and_rejects_the_rest() {
    let num = serde_json::json!(129.2247);
    let int = serde_json::json!(35);
    let string_ok = serde_json::json!("123.5");
    let string_bad = serde_json::json!("not-a-number");
    let null = serde_json::Value::Null;
    let boolean = serde_json::json!(true);
    let array = serde_json::json!([1.0]);
    let non_finite_text = serde_json::Value::String("NaN".to_owned());
    let infinity_text = serde_json::Value::String("inf".to_owned());

    assert_eq!(read_json_coord(Some(&num)), Some(129.2247));
    assert_eq!(read_json_coord(Some(&int)), Some(35.0));
    assert_eq!(read_json_coord(Some(&string_ok)), Some(123.5));
    // 파싱 실패·비숫자 타입은 좌표 없음
    assert_eq!(read_json_coord(Some(&string_bad)), None);
    assert_eq!(read_json_coord(Some(&null)), None);
    assert_eq!(read_json_coord(Some(&boolean)), None);
    assert_eq!(read_json_coord(Some(&array)), None);
    // 무한·NaN 문자열은 파싱되더라도 유한하지 않으므로 버린다
    assert_eq!(read_json_coord(Some(&non_finite_text)), None);
    assert_eq!(read_json_coord(Some(&infinity_text)), None);
    // 값 자체가 없으면 좌표 없음
    assert_eq!(read_json_coord(None), None);
}

/// PERF-02: cancelled search stops early without launching external requests, and place search
/// does not double-call Nominatim when VWorld fails.
#[test]
fn execute_location_search_until_respects_cancel_and_avoids_double_nominatim() {
    // When already cancelled, zero curl launches occur.
    let (launches, _cmds) = crate::network::probe_dry_run(true, || {
        let res = execute_location_search_until("경주시청", false, "FAKE-KEY", &|| true);
        assert!(res.is_err());
    });
    assert_eq!(launches, 0, "cancelled search must not launch curl");

    // When VWorld place search fails (dry-run probe returns ConnectionRefused), Nominatim is tried at most once (total 2 launches: 1 VWorld + 1 Nominatim, not 3).
    let (launches, cmds) = crate::network::probe_dry_run(true, || {
        let res = execute_location_search_until("경주시청", false, "FAKE-KEY", &|| false);
        assert!(res.is_err());
    });
    assert_eq!(
        launches, 2,
        "expected 1 VWorld + 1 Nominatim attempt (no duplicate Nominatim fallback), got {launches}: {cmds:?}"
    );
}

#[test]
fn parcel_parser_handles_unicode_dashes_spaces_zero_sub_and_loose_shorthand() {
    assert_eq!(normalize_parcel_input("대구 동구 방촌동 산 12 － 3 번지"), "대구 동구 방촌동 산 12-3 번지");
    assert!(looks_like_lot("방촌동 123 - 4 번지"));
    assert!(looks_like_lot("방촌동 산 12－3"));
    assert!(is_bare_lot_only("123-4"));
    assert!(is_bare_lot_only("산 12 - 3 번지"));
    assert!(!is_bare_lot_only("방촌동 123-4"));

    let p = address_parcel::parse_parcel_address("대구 동구 방촌동 123 - 0 번지").expect("explicit -0 parses");
    assert_eq!((p.mountain, p.main, p.sub), (false, 123, 0));
    assert_eq!(p.area, vec!["대구광역시", "동구", "방촌동"]);

    let m = address_parcel::parse_parcel_address("경북 경주시 인왕동 산 12－3").expect("unicode dash mountain parses");
    assert_eq!((m.mountain, m.main, m.sub), (true, 12, 3));

    let loose = address_parcel::parse_loose_parcel("방촌동 산 12-3").expect("shorthand dong+lot parses");
    assert_eq!(loose.area_suffix, vec!["방촌동"]);
    assert!(address_parcel::matches_loose_parcel(&loose, &address_parcel::ParcelAddress {
        area: vec!["대구광역시".to_owned(), "동구".to_owned(), "방촌동".to_owned()],
        mountain: true,
        main: 12,
        sub: 3,
    }));
}

#[test]
fn vworld_geocoder_parcel_verifies_exact_lot_rejects_centroid_fallback_and_synthesizes_pnu() {
    let expected = address_parcel::parse_parcel_address("경상북도 경주시 인왕동 76-2").expect("expected parcel");
    let exact_ok = r#"{
        "response": {
            "status": "OK",
            "refined": {
                "text": "경상북도 경주시 인왕동 76-2",
                "structure": { "level4LC": "4713010100", "level5": "76-2대" }
            },
            "result": { "point": { "x": "129.2247", "y": "35.8347" } }
        }
    }"#.as_bytes();
    let hit = address_vworld_parcel::parse_vworld_geocoder_parcel(exact_ok, &expected).expect("exact lot must match");
    assert_eq!(hit.pnu, "4713010100100760002");

    // Silent dong-centroid fallback with empty level5 / wrong lot must be rejected.
    let centroid_fallback = r#"{
        "response": {
            "status": "OK",
            "refined": {
                "text": "경상북도 경주시 인왕동",
                "structure": { "level4LC": "4713010100", "level5": "" }
            },
            "result": { "point": { "x": "129.2200", "y": "35.8300" } }
        }
    }"#.as_bytes();
    assert!(address_vworld_parcel::parse_vworld_geocoder_parcel(centroid_fallback, &expected).is_none());

    let poly_reply = r#"{
        "response": {
            "status": "OK",
            "result": {
                "featureCollection": {
                    "features": [{
                        "properties": { "pnu": "4713010100100760002" },
                        "geometry": {
                            "type": "Polygon",
                            "coordinates": [[[129.224,35.834],[129.225,35.834],[129.225,35.835],[129.224,35.835],[129.224,35.834]]]
                        }
                    }]
                }
            }
        }
    }"#.as_bytes();
    let (ring, bbox, pnu) = address_vworld_parcel::parse_parcel_polygon_reply(poly_reply).expect("parcel polygon parses");
    assert_eq!(ring.len(), 5);
    assert_eq!(pnu, "4713010100100760002");
    assert!((bbox[0] - 129.224).abs() < 1e-6 && (bbox[3] - 35.835).abs() < 1e-6);
}

#[test]
fn vworld_admin_map_parses_sido_sigungu_and_emd_boundaries() {
    use crate::vworld_client::{parse_admin_boundary_features, AdminBoundaryLevel};
    let sample = r#"{
        "response": {
            "status": "OK",
            "result": {
                "featureCollection": {
                    "features": [{
                        "properties": { "ctp_kor_nm": "대구광역시", "ctprvn_cd": "27" },
                        "geometry": {
                            "type": "Polygon",
                            "coordinates": [[[128.4,35.7],[128.8,35.7],[128.8,36.1],[128.4,36.1],[128.4,35.7]]]
                        }
                    }]
                }
            }
        }
    }"#.as_bytes();
    let list = parse_admin_boundary_features(sample, AdminBoundaryLevel::Sido, None, None).expect("sido parses");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].short_name, "대구");
    assert_eq!(list[0].code, "27");

    // Sejong EMD URL and parser must not require a spurious `"세종시"` token.
    let sejong_url = crate::vworld_client::emd_boundaries_url("FAKE", "세종", "세종시", None);
    assert!(sejong_url.contains("36110"), "Sejong EMD URL must query 36110: {sejong_url}");
    let sejong_emd = r#"{
        "response": {
            "status": "OK",
            "result": {
                "featureCollection": {
                    "features": [{
                        "properties": { "emd_kor_nm": "조치원읍", "full_nm": "세종특별자치시 조치원읍", "emd_cd": "36110250" },
                        "geometry": {
                            "type": "Polygon",
                            "coordinates": [[[127.28,36.59],[127.31,36.59],[127.31,36.62],[127.28,36.62],[127.28,36.59]]]
                        }
                    }]
                }
            }
        }
    }"#.as_bytes();
    let emds = parse_admin_boundary_features(sejong_emd, AdminBoundaryLevel::Emd, Some("세종특별자치시"), Some("세종시"))
        .expect("Sejong EMD parses");
    assert_eq!(emds.len(), 1);
    assert_eq!(emds[0].name, "조치원읍");
}

