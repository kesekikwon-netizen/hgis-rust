//! Wave 6 regression tests for 4-level admin boundaries (`LT_C_ADRI_INFO`), merged
//! `전남광주통합특별시`, `시 구` preservation, Tier-0 PNU lookup, and Tier-1 `읍·면·리` verification.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use geo::{Contains, LineString, Point, Polygon};

use super::*;
use crate::vworld_client::{
    emd_code_prefix8, parse_admin_boundary_features, parse_admin_boundary_features_with_emd,
    ri_boundaries_url, sigungu_boundaries_url, terminal_emd_bjd10, AdminBoundaryLevel,
};

#[test]
fn ri_boundaries_url_and_parser_handle_eup_myeon_sejong_and_not_found() {
    assert_eq!(emd_code_prefix8("47170370"), Some("47170370"));
    assert_eq!(emd_code_prefix8("4717037000"), Some("47170370"));
    assert_eq!(emd_code_prefix8("47170"), None);

    assert_eq!(terminal_emd_bjd10("방촌동", "27140108"), Some("2714010800".to_owned()));
    assert_eq!(terminal_emd_bjd10("인사동", "1111013000"), Some("1111013000".to_owned()));
    assert_eq!(terminal_emd_bjd10("임하면", "47170370"), None);
    assert_eq!(terminal_emd_bjd10("풍산읍", "47170250"), None);

    let url_code = ri_boundaries_url("FAKE", "경북", "안동시", "임하면", Some("47170370"));
    assert!(url_code.contains("data=LT_C_ADRI_INFO"));
    assert!(url_code.contains("size=1000"));
    assert!(url_code.contains("li_cd%3Alike%3A47170370"), "url={url_code}");

    let url_sejong = ri_boundaries_url("FAKE", "세종", "세종시", "조치원읍", None);
    assert!(!url_sejong.contains("%EC%84%B8%EC%A2%85%EC%8B%9C"), "Sejong URL must omit 세종시: {url_sejong}");

    let sample = r#"{
        "response": {
            "status": "OK",
            "result": {
                "featureCollection": {
                    "features": [
                        {
                            "properties": { "li_kor_nm": "신덕리", "full_nm": "경상북도 안동시 임하면 신덕리", "li_cd": "4717037021" },
                            "geometry": { "type": "Polygon", "coordinates": [[[128.80,36.50],[128.85,36.50],[128.85,36.55],[128.80,36.55],[128.80,36.50]]] }
                        },
                        {
                            "properties": { "li_kor_nm": "중평리", "full_nm": "경상북도 안동시 임동면 중평리", "li_cd": "4717038021" },
                            "geometry": { "type": "Polygon", "coordinates": [[[128.90,36.50],[128.95,36.50],[128.95,36.55],[128.90,36.55],[128.90,36.50]]] }
                        }
                    ]
                }
            }
        }
    }"#.as_bytes();
    let ris = parse_admin_boundary_features_with_emd(
        sample,
        AdminBoundaryLevel::Ri,
        Some("경상북도"),
        Some("안동시"),
        Some("임하면"),
        Some("47170370"),
    )
    .expect("Ri features parse");
    assert_eq!(ris.len(), 1);
    assert_eq!(ris[0].name, "신덕리");
    assert_eq!(ris[0].code, "4717037021");

    let not_found = br#"{"response":{"status":"NOT_FOUND"}}"#;
    assert!(parse_admin_boundary_features_with_emd(
        not_found,
        AdminBoundaryLevel::Ri,
        Some("대구광역시"),
        Some("동구"),
        Some("방촌동"),
        None,
    )
    .expect("NOT_FOUND returns empty vec")
    .is_empty());
}

#[test]
fn merged_jeonnam_gwangju_sido_and_pohang_gu_names_work_end_to_end() {
    assert_eq!(KoreaRegionCatalog::canonical_sido("전남·광주"), "전남광주통합특별시");
    assert!(KoreaRegionCatalog::is_known_sido("전남광주통합특별시"));
    assert!(KoreaRegionCatalog::sido_equivalent("전남광주통합특별시", "전라남도"));
    assert!(KoreaRegionCatalog::sido_equivalent("광주광역시", "전남광주통합특별시"));
    assert!(!KoreaRegionCatalog::sido_equivalent("전남광주통합특별시", "경상북도"));
    assert_eq!(KoreaRegionCatalog::legacy_sido_for_city("전남광주통합특별시", "나주시"), Some("전라남도"));
    assert_eq!(KoreaRegionCatalog::legacy_sido_for_city("전남광주통합특별시", "광산구"), Some("광주광역시"));
    assert!(KoreaRegionCatalog::overview_bounds("전남광주통합특별시").is_some());
    assert!(KoreaRegionCatalog::cities_of("전남광주통합특별시").iter().any(|c| c == "나주시"));
    assert!(KoreaRegionCatalog::cities_of("전남광주통합특별시").iter().any(|c| c == "광산구"));

    // Code "12" must use geomFilter=BOX(...) so legacy 29xxx/46xxx districts are not dropped.
    let url = sigungu_boundaries_url("FAKE", [125.0, 34.0, 127.9, 35.5], Some("12"));
    assert!(url.contains("geomFilter=BOX("), "merged sido must use BOX filter: {url}");
    assert!(!url.contains("sig_cd%3Alike%3A12"), "must not use LIKE 12: {url}");

    // Sido parser abbreviates 전남광주통합특별시 -> 전남·광주, and Sigungu preserves `포항시 남구`.
    let sido_json = r#"{
        "response": { "status": "OK", "result": { "featureCollection": { "features": [{
            "properties": { "ctp_kor_nm": "전남광주통합특별시", "ctprvn_cd": "12" },
            "geometry": { "type": "Polygon", "coordinates": [[[126.0,34.2],[127.8,34.2],[127.8,35.4],[126.0,35.4],[126.0,34.2]]] }
        }]}}}
    }"#.as_bytes();
    let sidos = parse_admin_boundary_features(sido_json, AdminBoundaryLevel::Sido, None, None).unwrap();
    assert_eq!(sidos[0].short_name, "전남·광주");

    let sig_json = r#"{
        "response": { "status": "OK", "result": { "featureCollection": { "features": [{
            "properties": { "sig_kor_nm": "남구", "full_nm": "경상북도 포항시 남구", "sig_cd": "47111" },
            "geometry": { "type": "Polygon", "coordinates": [[[129.3,35.9],[129.5,35.9],[129.5,36.1],[129.3,36.1],[129.3,35.9]]] }
        }]}}}
    }"#.as_bytes();
    let sigs = parse_admin_boundary_features(sig_json, AdminBoundaryLevel::Sigungu, Some("경상북도"), None).unwrap();
    assert_eq!(sigs[0].name, "포항시 남구");
    assert!(!KoreaRegionCatalog::dongs_of("경상북도", "포항시 남구").is_empty());

    // Parcel parser accepts 전남광주통합특별시 and matches legacy 전라남도 replies.
    let req = address_parcel::parse_parcel_address("전남광주통합특별시 나주시 반남면 신촌리 123-4").unwrap();
    let rep = address_parcel::parse_parcel_address("전라남도 나주시 반남면 신촌리 123-4").unwrap();
    assert!(address_parcel::same_parcel(&req, &rep));
}

#[test]
fn tier0_parcel_polygon_uses_interior_point_on_concave_l_shape_and_largest_area() {
    // Concave L-shape around Gyeongju: bbox midpoint (129.225, 35.835) falls OUTSIDE the L-shape,
    // whereas `geo::InteriorPoint` MUST land strictly inside the polygon.
    let l_ring: Vec<[f64; 2]> = vec![
        [129.220, 35.830],
        [129.230, 35.830],
        [129.230, 35.832],
        [129.222, 35.832],
        [129.222, 35.840],
        [129.220, 35.840],
        [129.220, 35.830],
    ];
    let body = serde_json::json!({
        "response": {
            "status": "OK",
            "result": {
                "featureCollection": {
                    "features": [{
                        "properties": {
                            "pnu": "4713010100100760002",
                            "addr": "경상북도 경주시 인왕동",
                            "jibun": "76-2대"
                        },
                        "geometry": {
                            "type": "MultiPolygon",
                            "coordinates": [
                                [[[129.229, 35.839], [129.2295, 35.839], [129.2295, 35.8395], [129.229, 35.8395], [129.229, 35.839]]],
                                [l_ring]
                            ]
                        }
                    }]
                }
            }
        }
    });
    let bytes = serde_json::to_vec(&body).unwrap();
    let reply = address_vworld_pnu::parse_parcel_polygon_full(&bytes).expect("L-shape polygon parses");
    assert_eq!(reply.ring.len(), 7, "must pick larger L-shape polygon over tiny sliver");
    assert_eq!(reply.pnu, "4713010100100760002");
    let poly = Polygon::new(
        LineString::from(reply.ring.iter().map(|&[x, y]| (x, y)).collect::<Vec<_>>()),
        vec![],
    );
    assert!(
        poly.contains(&Point::new(reply.interior_lon_lat[0], reply.interior_lon_lat[1])),
        "interior point {:?} must lie inside concave L-shape polygon",
        reply.interior_lon_lat
    );
    assert!(!poly.contains(&Point::new(129.226, 35.836)), "control check: bbox interior gap is outside");
}

#[test]
fn tier1_geocoder_verifies_rural_eup_myeon_ri_and_guards_bogus_00_pnu() {
    let expected = address_parcel::parse_parcel_address("경상북도 안동시 임하면 신덕리 산 12-3").unwrap();
    let ok_rural = r#"{
        "response": {
            "status": "OK",
            "refined": {
                "text": "경상북도 안동시 임하면 신덕리 산 12-3임",
                "structure": {
                    "level1": "경상북도",
                    "level2": "안동시",
                    "level4L": "임하면",
                    "level4LC": "4717037000",
                    "level5": "신덕리 산 12-3임"
                }
            },
            "result": { "point": { "x": "128.8212", "y": "36.5321" } }
        }
    }"#.as_bytes();
    let hit = address_vworld_parcel::parse_vworld_geocoder_parcel(ok_rural, &expected)
        .expect("rural eup/myeon/ri reply must verify");
    assert!(hit.pnu.is_empty(), "bogus 00-ending level4LC for a ri must not synthesize PNU: {}", hit.pnu);

    // Wrong ri with same lot number MUST be rejected.
    let wrong_ri = r#"{
        "response": {
            "status": "OK",
            "refined": {
                "text": "경상북도 안동시 임하면 금소리 산 12-3임",
                "structure": {
                    "level1": "경상북도",
                    "level2": "안동시",
                    "level4L": "임하면",
                    "level5": "금소리 산 12-3임"
                }
            },
            "result": { "point": { "x": "128.8212", "y": "36.5321" } }
        }
    }"#.as_bytes();
    assert!(address_vworld_parcel::parse_vworld_geocoder_parcel(wrong_ri, &expected).is_none());

    // Wrong parent myeon with same ri name MUST be rejected.
    let wrong_myeon = r#"{
        "response": {
            "status": "OK",
            "refined": {
                "text": "임동면 신덕리 산 12-3",
                "structure": {
                    "level1": "경상북도",
                    "level2": "안동시",
                    "level4L": "임동면",
                    "level5": "신덕리 산 12-3"
                }
            },
            "result": { "point": { "x": "128.8912", "y": "36.5421" } }
        }
    }"#.as_bytes();
    assert!(address_vworld_parcel::parse_vworld_geocoder_parcel(wrong_myeon, &expected).is_none());
}

#[test]
fn pnu_builder_lot_helpers_and_cancelled_bjd_search_behave_safely() {
    assert_eq!(parse_lot_parts("산 12 - 3 번지"), Some((true, 12, 3)));
    assert_eq!(extract_lot_tail("경북 안동시 임하면 신덕리 산 12-3"), Some((true, 12, 3)));
    assert_eq!(build_pnu_19("4717037021", true, 12, 3), Some("4717037021200120003".to_owned()));
    assert_eq!(build_pnu_19("47170370", false, 12, 0), None);
    assert_eq!(build_pnu_19("4717037021", false, 0, 1), None);

    let (launches, _) = crate::network::probe_dry_run(true, || {
        let res = execute_location_search_with_bjd_until(
            "경상북도 안동시 임하면 신덕리 산 12-3",
            true,
            Some("4717037021"),
            "FAKE-KEY",
            &|| true,
        );
        assert!(res.is_err());
    });
    assert_eq!(launches, 0, "cancelled bjd search must perform zero network launches");
}
