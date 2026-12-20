//! 배경지도 종류와 고지도·주제도 레이어 명세 (C++ `BasemapOps.cpp`, `HistoricalMapOps`).
//!
//! `tile_fetcher` 본문을 300줄 이하로 유지하기 위해 분리했다. 공개 경로는 그대로다.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasemapSource {
    VworldSatellite,
    VworldBase,
    VworldCadastralWms,
    Daedongyeojido,
    History1919,
}

impl BasemapSource {
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::VworldSatellite,
            Self::VworldBase,
            Self::VworldCadastralWms,
            Self::Daedongyeojido,
            Self::History1919,
        ]
    }

    #[must_use]
    pub const fn label_ko(self) -> &'static str {
        match self {
            Self::VworldSatellite => "VWorld 영상지도(위성)",
            Self::VworldBase => "VWorld 기본도",
            Self::VworldCadastralWms => "연속지적도 (VWorld WMS)",
            Self::Daedongyeojido => "대동여지도 (1861)",
            Self::History1919 => "1919 근대 오만분지일 지형도",
        }
    }
}

/// 1919 조선지형도 TMS URL 템플릿 (C++ `HGIS_CHOSUN1919_TMS_URL`)
pub const HGIS_CHOSUN1919_TMS_URL: &str =
    "type=xyz&url=http://hgis.local/tiles/1919/{z}/{x}/{-y}.png";

/// 대동여지도 TMS URL 템플릿 (C++ `HGIS_DAEDONG_TMS_URL`)
pub const HGIS_DAEDONG_TMS_URL: &str =
    "type=xyz&url=http://hgis.local/tiles/daedong/{z}/{x}/{-y}.png";

/// WMS 최대 연결 대기 시간 (5,000 ms, C++ `HGIS_WMS_TIMEOUT_MS`)
pub const HGIS_WMS_TIMEOUT_MS: u64 = 5000;

/// C++ `HistoricalMapType` 고지도 종류 1:1 대응
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoricalMapType {
    Chosun1919_1to50000,
    Daedongyeojido,
    Kwangbok1945,
    Cadastral1910Original,
}

/// C++ `ThematicLayerType` 주제도(토양·지질·수계) 종류 1:1 대응
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThematicLayerType {
    SoilDrainage,
    Geology1to50k,
    HydroNetworkWaterway,
}

/// C++ `HistoricalMapOps::loadHistoricalTileMap` 및 `SoilGeologyHydroLayerOps::loadWmsThematicLayer` 반환 레이어 명세
#[derive(Debug, Clone, PartialEq)]
pub struct RasterThematicLayerSpec {
    pub provider_type: &'static str,
    pub layer_title_ko: &'static str,
    pub source_url: String,
    pub opacity: f64,
}

/// 고지도 TMS 레이어 명세 생성 (C++ `HistoricalMapOps::loadHistoricalTileMap` 1:1 대응)
#[must_use]
pub fn build_historical_tms_layer_spec(
    map_type: HistoricalMapType,
    opacity: f64,
) -> RasterThematicLayerSpec {
    let clamped_opacity = if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        0.8
    };
    let (title, url) = match map_type {
        HistoricalMapType::Chosun1919_1to50000 => {
            ("1919 조선지형도 (1:50,000)", HGIS_CHOSUN1919_TMS_URL)
        }
        HistoricalMapType::Daedongyeojido => ("대동여지도 (1861 목판본)", HGIS_DAEDONG_TMS_URL),
        HistoricalMapType::Kwangbok1945 => (
            "1945 해방 직후 지형도",
            "type=xyz&url=http://hgis.local/tiles/1945/{z}/{x}/{-y}.png",
        ),
        HistoricalMapType::Cadastral1910Original => (
            "1910년대 토지조사사업 지적원도",
            "type=xyz&url=http://hgis.local/tiles/1910_cad/{z}/{x}/{-y}.png",
        ),
    };
    RasterThematicLayerSpec {
        provider_type: "wms",
        layer_title_ko: title,
        source_url: url.to_owned(),
        opacity: clamped_opacity,
    }
}

/// 토양·지질·수계 OGC WMS 1.3.0 레이어 명세 생성 (C++ `SoilGeologyHydroLayerOps::loadWmsThematicLayer` 1:1 대응)
#[must_use]
pub fn build_wms_thematic_layer_spec(
    layer_type: ThematicLayerType,
    crs_auth_id: &str,
) -> RasterThematicLayerSpec {
    let crs = if crs_auth_id.trim().is_empty() {
        "EPSG:5186"
    } else {
        crs_auth_id.trim()
    };
    let (title, layer_id) = match layer_type {
        ThematicLayerType::SoilDrainage => ("토양도 (배수등급)", "soil_drainage"),
        ThematicLayerType::Geology1to50k => ("수치지질도 (1:50,000)", "kigam_geology_50k"),
        ThematicLayerType::HydroNetworkWaterway => ("국가하천·수계망", "wamis_hydro_network"),
    };
    RasterThematicLayerSpec {
        provider_type: "wms",
        layer_title_ko: title,
        source_url: format!(
            "contextualWMSLegend=0&crs={crs}&format=image/png&layers={layer_id}&styles=default&transparent=true&version=1.3.0"
        ),
        opacity: 0.75,
    }
}

/// Tile provider classification (`target/cpp-ref/src/core/BasemapPolicy.h:15-122`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileProvider {
    VWorld,
    NasaGibs,
    Google,
    OpenStreetMap,
    OpenTopoMap,
    Carto,
    Other,
}

/// Bulk offline caching policy decision (`BasemapPolicy.h:97-122`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineDecision { pub allowed: bool, pub ask_first: bool, pub message: String }

/// Verbatim Google satellite positional notice (`target/cpp-ref/src/core/BasemapPolicy.h:143-146`).
pub const GOOGLE_POSITION_NOTICE: &str =
    "Google 위성을 올렸습니다. Google 사진은 국내 정사영상이 아니라서 지적선과 곳에 따라 수 m~15 m 넘게 어긋날 수 있습니다. 지적·조사구역 위치 확인과 제출 도면에는 VWorld 위성을 쓰세요.";

/// Verbatim Google drawing notice (`target/cpp-ref/src/core/BasemapPolicy.h:136-139`).
pub const GOOGLE_DRAWING_NOTICE: &str =
    "Google 지도는 제출 도면에 넣기 전에 Google 이용조건과 출처 표기를 확인하세요. 제출용 배경은 VWorld 위성을 권장합니다.";

/// Honest identifying User-Agent with no `Mozilla/5.0` browser masquerade (`docs/NETWORK_ACCESS.md` A1/A2).
pub const HONEST_TILE_USER_AGENT: &str =
    concat!("ka-hgis/", env!("CARGO_PKG_VERSION"), " (Korean archaeology HGIS; contact: local)");

/// Percent-decodes UTF-8 bytes in a QGIS `url=` parameter (`BasemapPolicy.h:33`).
fn percent_decode(input: &str) -> String {
    let (bytes, mut out, mut i) = (input.as_bytes(), Vec::with_capacity(input.len()), 0);
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Host of a plain URL, QGIS `type=xyz&url=…` / WMS source, or GDAL_WMS XML (`BasemapPolicy.h:26-54`).
fn url_host(url_or_source: &str) -> String {
    let trimmed = url_or_source.trim();
    let lower_trim = trimmed.to_ascii_lowercase();
    let url = if lower_trim.starts_with("http://") || lower_trim.starts_with("https://") {
        trimmed.to_owned()
    } else if let Some(found) = trimmed.split('&').find_map(|part| {
        part.as_bytes().get(..4).is_some_and(|b| b.eq_ignore_ascii_case(b"url=")).then(|| percent_decode(&part[4..]))
    }) {
        found
    } else {
        let Some(scheme) = trimmed.find("://") else { return String::new() };
        let Some(start) = trimmed[..scheme].rfind(['h', 'H']) else { return String::new() };
        trimmed[start..].to_owned()
    };
    let Some(scheme) = url.find("://") else { return String::new() };
    let authority = url[scheme + 3..]
        .split(|c: char| matches!(c, '/' | '?' | '&' | '<' | '"') || c.is_whitespace())
        .next()
        .unwrap_or("");
    authority.rsplit('@').next().unwrap_or(authority).split(':').next().unwrap_or("").to_ascii_lowercase()
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// Classifies a tile URL or QGIS datasource string (`BasemapPolicy.h:61-75`).
#[must_use]
pub fn provider_for_url(url_or_source: &str) -> TileProvider {
    let host = url_host(url_or_source);
    if host.is_empty() { return TileProvider::Other; }
    if host_matches(&host, "vworld.kr") { TileProvider::VWorld }
    else if host_matches(&host, "earthdata.nasa.gov") { TileProvider::NasaGibs }
    else if host_matches(&host, "google.com") || host_matches(&host, "googleapis.com") || host_matches(&host, "google.co.kr") { TileProvider::Google }
    else if host_matches(&host, "openstreetmap.org") { TileProvider::OpenStreetMap }
    else if host_matches(&host, "opentopomap.org") { TileProvider::OpenTopoMap }
    else if host_matches(&host, "cartocdn.com") { TileProvider::Carto }
    else { TileProvider::Other }
}

fn provider_label(provider: TileProvider) -> &'static str {
    match provider {
        TileProvider::VWorld => "VWorld",
        TileProvider::NasaGibs => "NASA GIBS",
        TileProvider::Google => "Google 지도",
        TileProvider::OpenStreetMap => "OpenStreetMap",
        TileProvider::OpenTopoMap => "OpenTopoMap",
        TileProvider::Carto => "Carto",
        TileProvider::Other => "이 제공처",
    }
}

/// Referer header strictly restricted to `*.vworld.kr` (`BasemapPolicy.h:126-129`).
#[must_use]
pub fn referer_for_url(url_or_source: &str) -> Option<&'static str> {
    (provider_for_url(url_or_source) == TileProvider::VWorld).then_some("https://localhost")
}

/// Bulk offline caching rule (`BasemapPolicy.h:102-122`).
#[must_use]
pub fn offline_caching_for_url(url_or_source: &str) -> OfflineDecision {
    let provider = provider_for_url(url_or_source);
    match provider {
        TileProvider::VWorld | TileProvider::NasaGibs => OfflineDecision {
            allowed: true,
            ask_first: false,
            message: String::new(),
        },
        TileProvider::Google
        | TileProvider::OpenStreetMap
        | TileProvider::OpenTopoMap
        | TileProvider::Carto => OfflineDecision {
            allowed: false,
            ask_first: false,
            message: format!(
                "{} 타일은 이용조건상 한꺼번에 받아 두는 것이 허용되지 않아 오프라인 저장을 하지 않습니다. VWorld 위성·지적을 올린 뒤 그 레이어를 저장하세요.",
                provider_label(provider)
            ),
        },
        TileProvider::Other => OfflineDecision {
            allowed: true,
            ask_first: true,
            message: "이 배경지도의 제공처가 타일을 한꺼번에 받아 두는 것을 허용하는지 앱이 확인할 수 없습니다. 제공처의 이용조건을 확인한 경우에만 계속하세요.".to_owned(),
        },
    }
}

/// Genuine OpenStreetMap XYZ tile URL (`BasemapOps.cpp:979-1010`, `docs/NETWORK_ACCESS.md` §5).
#[must_use]
pub fn osm_tile_url(z: u8, x: u32, y: u32) -> String {
    format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png")
}

/// Genuine Google Satellite tile URL builder (`BasemapOps.cpp:2394-2398`).
/// Note: direct keyless scraping is restricted under `docs/NETWORK_ACCESS.md` §10; callers must
/// NOT fetch this URL without compliant Google licensing/session authorization.
#[must_use]
pub fn google_satellite_tile_url(z: u8, x: u32, y: u32) -> String {
    format!("https://mt1.google.com/vt/lyrs=s&x={x}&y={y}&z={z}")
}

/// HTTP headers for a tile URL: always an honest `ka-hgis` User-Agent, and `Referer` strictly
/// only for `*.vworld.kr` (`BasemapPolicy.h:126-129`, `docs/NETWORK_ACCESS.md` A1/A2).
#[must_use]
pub fn tile_headers_for_url(url_or_source: &str) -> Vec<(&'static str, &'static str)> {
    let mut headers = vec![("User-Agent", HONEST_TILE_USER_AGENT)];
    if let Some(referer) = referer_for_url(url_or_source) {
        headers.push(("Referer", referer));
    }
    headers
}
