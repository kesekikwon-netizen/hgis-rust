//! `tile_fetcher` 시험 — 캐시·타일 인덱스·배경지도·고지도 레이어 명세.
//!
//! 원래 `tile_fetcher.rs` 안 `mod tests` 를 그대로 옮겼다.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn tile_dispatcher_synthesizes_backdrop_and_builds_heritage_webview_plan() {
    let rgba = AsyncTileDispatcher::synthesize_basemap_backdrop_rgba(
        BasemapSource::VworldSatellite,
        128,
        128,
    );
    assert_eq!(rgba.len(), 128 * 128 * 4);

    let plan = AsyncTileDispatcher::build_heritage_webview_plan(
        "archaeo_user",
        "secret_pw",
        "경상북도",
        "경주시",
    );
    assert_eq!(plan.portal_url, "https://intranet.gis-heritage.go.kr/");
    assert!(plan.injected_scripts.len() >= 3);
}

#[test]
fn test_tile_cache_lru_eviction_capacity_5_evicts_1_to_5_and_retains_6_to_10() {
    let mut cache = TileLruCache::new(5);
    for idx in 1..=10 {
        cache.insert(format!("tile_{idx}"), vec![idx as u8]);
    }
    assert_eq!(cache.len(), 5);
    assert_eq!(
        cache.keys(),
        vec!["tile_6", "tile_7", "tile_8", "tile_9", "tile_10"]
    );
    assert!(cache.get("tile_1").is_none());
    assert_eq!(cache.get("tile_6"), Some(vec![6]));
}

#[test]
fn test_gyeongju_cheomseongdae_tile_index_28145_12886_and_exponential_backoff_1000_2000_4000() {
    let (tx, ty) = lon_lat_to_tile_index(129.2190, 35.8347, 15);
    assert_eq!((tx, ty), (28145, 12886));

    assert_eq!(compute_tile_exponential_backoff_ms(0), Some(1000));
    assert_eq!(compute_tile_exponential_backoff_ms(1), Some(2000));
    assert_eq!(compute_tile_exponential_backoff_ms(2), Some(4000));
    assert_eq!(compute_tile_exponential_backoff_ms(3), None);
}

#[test]
fn test_reject_html_response_as_tile_and_prune_512mb_to_400mb() {
    let html_err = b"<HTML><HEAD><TITLE>Service Error</TITLE></HEAD><BODY></BODY></HTML>";
    assert!(!verify_tile_image_magic(html_err));
    let mut valid_png = Vec::from(HGIS_PNG_MAGIC_BYTES);
    valid_png.extend_from_slice(&[0, 0, 0, 13, b'I', b'H', b'D', b'R']);
    assert!(verify_tile_image_magic(&valid_png));
    assert_eq!(
        generate_tile_cache_key("vworld_base", 15, 28145, 12886),
        "vworld_base/15/28145/12886.png"
    );

    let chunk = 100 * 1_048_576_u64; // 100 MB each
    let mut disk_entries = vec![
        ("t1.png".to_owned(), chunk, 10),
        ("t2.png".to_owned(), chunk, 20),
        ("t3.png".to_owned(), chunk, 30),
        ("t4.png".to_owned(), chunk, 40),
        ("t5.png".to_owned(), chunk, 50),
        ("t6.png".to_owned(), chunk, 60),
    ]; // 600 MB > 512 MB
    let removed = prune_disk_cache_entries_lru(
        &mut disk_entries,
        HGIS_MAX_DISK_CACHE_BYTES,
        HGIS_PRUNE_TARGET_BYTES,
    );
    assert_eq!(removed, 2);
    let remaining_bytes: u64 = disk_entries.iter().map(|(_, sz, _)| *sz).sum();
    assert!(remaining_bytes <= HGIS_PRUNE_TARGET_BYTES);
}

#[test]
fn test_chosun_1919_tms_layer_url_building_and_thematic_wms() {
    // TestHistoricalMapOps::testChosun1919TmsLayerUrlBuilding
    let spec = build_historical_tms_layer_spec(HistoricalMapType::Chosun1919_1to50000, 0.75);
    assert_eq!(spec.provider_type, "wms");
    assert!((spec.opacity - 0.75).abs() < 1e-6);
    assert_eq!(spec.layer_title_ko, "1919 조선지형도 (1:50,000)");
    assert_eq!(spec.source_url, HGIS_CHOSUN1919_TMS_URL);

    let daedong = build_historical_tms_layer_spec(HistoricalMapType::Daedongyeojido, 0.80);
    assert_eq!(daedong.layer_title_ko, "대동여지도 (1861 목판본)");
    assert_eq!(daedong.source_url, HGIS_DAEDONG_TMS_URL);

    let soil = build_wms_thematic_layer_spec(ThematicLayerType::SoilDrainage, "EPSG:5187");
    assert_eq!(soil.layer_title_ko, "토양도 (배수등급)");
    assert!(soil.source_url.contains("crs=EPSG:5187"));
}

#[test]
fn basemap_policy_restricts_vworld_referer_and_sets_honest_ua() {
    // target/cpp-ref/src/core/BasemapPolicy.h:102-148
    let osm = osm_tile_url(16, 55883, 25378);
    assert_eq!(osm, "https://tile.openstreetmap.org/16/55883/25378.png");
    let google = google_satellite_tile_url(16, 55883, 25378);
    assert_eq!(google, "https://mt1.google.com/vt/lyrs=s&x=55883&y=25378&z=16");
    let vworld_wmts = "https://api.vworld.kr/req/wmts/1.0.0/FAKE/Satellite/16/25378/55883.jpeg";
    let vworld_xd = "https://xdworld.vworld.kr/2d/Base/service/16/55883/25378.png";

    assert_eq!(provider_for_url(&osm), TileProvider::OpenStreetMap);
    assert_eq!(provider_for_url(&google), TileProvider::Google);
    assert_eq!(provider_for_url(vworld_wmts), TileProvider::VWorld);
    assert_eq!(provider_for_url(vworld_xd), TileProvider::VWorld);
    assert_eq!(provider_for_url("https://notvworld.kr/evil"), TileProvider::Other);

    // Referer strictly restricted to *.vworld.kr
    assert_eq!(referer_for_url(vworld_wmts), Some("https://localhost"));
    assert_eq!(referer_for_url(vworld_xd), Some("https://localhost"));
    assert_eq!(referer_for_url(&osm), None);
    assert_eq!(referer_for_url(&google), None);
    assert_eq!(referer_for_url("https://notvworld.kr/evil"), None);

    // Honest ka-hgis UA, never Mozilla/5.0 masquerading.
    let osm_headers = tile_headers_for_url(&osm);
    assert!(
        osm_headers.iter().any(|(k, v)| *k == "User-Agent" && v.contains("ka-hgis") && !v.contains("Mozilla")),
        "{osm_headers:?}"
    );
    assert!(osm_headers.iter().all(|(k, _)| !k.eq_ignore_ascii_case("Referer")), "{osm_headers:?}");

    let vw_headers = tile_headers_for_url(vworld_wmts);
    assert!(vw_headers.iter().any(|(k, v)| *k == "Referer" && *v == "https://localhost"));

    // Bulk offline caching policy (BasemapPolicy.h:104-121).
    assert!(offline_caching_for_url(vworld_wmts).allowed);
    assert!(!offline_caching_for_url(&osm).allowed);
    assert!(!offline_caching_for_url(&google).allowed);

    // Verbatim C++ Google position notice (BasemapPolicy.h:143-146).
    assert_eq!(
        GOOGLE_POSITION_NOTICE,
        "Google 위성을 올렸습니다. Google 사진은 국내 정사영상이 아니라서 지적선과 곳에 따라 수 m~15 m 넘게 어긋날 수 있습니다. 지적·조사구역 위치 확인과 제출 도면에는 VWorld 위성을 쓰세요."
    );
}

#[test]
fn basemap_policy_blocks_query_param_spoofing_and_matches_cpp_labels() {
    // Adversarial query param must NOT fool host parser into sending VWorld Referer.
    let evil = "https://evil.example/t?next_url=https://api.vworld.kr/x";
    assert_eq!(provider_for_url(evil), TileProvider::Other);
    assert_eq!(referer_for_url(evil), None);
    assert!(tile_headers_for_url(evil).iter().all(|(k, _)| !k.eq_ignore_ascii_case("Referer")));

    // Non-URL string without scheme returns Other / no Referer.
    assert_eq!(provider_for_url("api.vworld.kr/no-scheme"), TileProvider::Other);
    assert_eq!(referer_for_url("api.vworld.kr/no-scheme"), None);

    // Percent-encoded QGIS datasource `url=` parameter decodes properly.
    let qgis_vw = "type=xyz&url=https%3A%2F%2Fapi.vworld.kr%2Freq%2Fwmts%2F1.0.0%2FKEY%2FBase%2F%7Bz%7D%2F%7By%7D%2F%7Bx%7D.png&IgnoreGetMapUrl=1";
    assert_eq!(provider_for_url(qgis_vw), TileProvider::VWorld);
    assert_eq!(referer_for_url(qgis_vw), Some("https://localhost"));

    // google.co.kr recognized and uses verbatim C++ label "Google 지도".
    let kr_google = "https://maps.google.co.kr/vt?x=1&y=2&z=3";
    assert_eq!(provider_for_url(kr_google), TileProvider::Google);
    assert_eq!(referer_for_url(kr_google), None);
    let google_dec = offline_caching_for_url(kr_google);
    assert!(!google_dec.allowed);
    assert!(google_dec.message.starts_with("Google 지도 타일은"), "{}", google_dec.message);
}

#[test]
fn basemap_policy_handles_korean_utf8_strings_without_panic() {
    assert_eq!(provider_for_url("경주.gpkg"), TileProvider::Other);
    assert_eq!(referer_for_url("경주.gpkg"), None);
    let korean_param = "지적도=1&url=https://api.vworld.kr/req/wmts/1.0.0/key/Base/1/2/3.png";
    assert_eq!(provider_for_url(korean_param), TileProvider::VWorld);
    assert_eq!(referer_for_url(korean_param), Some("https://localhost"));
}
