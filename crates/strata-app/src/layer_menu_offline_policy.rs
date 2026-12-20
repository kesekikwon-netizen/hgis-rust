//! BasemapPolicy offline rules ported verbatim from `target/cpp-ref/src/core/BasemapPolicy.h:22-125`.

/// Tile provider classification (`BasemapPolicy.h:22`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TileProvider {
    VWorld,
    NasaGibs,
    Google,
    OpenStreetMap,
    OpenTopoMap,
    Carto,
    Other,
}

/// Offline caching rule for a URL/source (`BasemapPolicy.h:97-101`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OfflineDecision {
    pub(crate) allowed: bool,
    pub(crate) ask_first: bool,
    pub(crate) message: String,
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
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

/// Extracts the lower-case hostname from an XYZ template, QGIS `type=xyz&url=…` source, or XML
/// (`BasemapPolicy.h:26-53`).
pub(crate) fn host_of(url_or_source: &str) -> String {
    let trimmed = url_or_source.trim();
    let url = if trimmed.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("http")) {
        trimmed.to_owned()
    } else {
        let mut found = None;
        for part in trimmed.split('&') {
            if part.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("url=")) {
                found = Some(percent_decode(&part[4..]));
                break;
            }
        }
        match found {
            Some(u) => u,
            None => {
                let Some(scheme) = trimmed.find("://") else {
                    return String::new();
                };
                let Some(start) = trimmed[..scheme].rfind('h') else {
                    return String::new();
                };
                trimmed[start..].to_owned()
            }
        }
    };
    let Some(scheme) = url.find("://") else {
        return String::new();
    };
    let rest = &url[scheme + 3..];
    let end = rest
        .find(|c: char| matches!(c, '/' | '?' | '&' | '<' | '"' | ':') || c.is_whitespace())
        .unwrap_or(rest.len());
    rest[..end].to_ascii_lowercase()
}

/// Matches `domain` or `*.domain` (`BasemapPolicy.h:56-60`).
pub(crate) fn host_is_domain(host: &str, domain: &str) -> bool {
    host == domain
        || (host.len() > domain.len()
            && host.ends_with(domain)
            && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
}

/// Classifies the provider for an XYZ/WMS URL or source (`BasemapPolicy.h:62-75`).
pub(crate) fn provider_for_url(url_or_source: &str) -> TileProvider {
    let host = host_of(url_or_source);
    if host.is_empty() {
        return TileProvider::Other;
    }
    if host_is_domain(&host, "vworld.kr") {
        return TileProvider::VWorld;
    }
    if host_is_domain(&host, "earthdata.nasa.gov") {
        return TileProvider::NasaGibs;
    }
    if host_is_domain(&host, "google.com")
        || host_is_domain(&host, "googleapis.com")
        || host_is_domain(&host, "google.co.kr")
    {
        return TileProvider::Google;
    }
    if host_is_domain(&host, "openstreetmap.org") {
        return TileProvider::OpenStreetMap;
    }
    if host_is_domain(&host, "opentopomap.org") {
        return TileProvider::OpenTopoMap;
    }
    if host_is_domain(&host, "cartocdn.com") {
        return TileProvider::Carto;
    }
    TileProvider::Other
}

/// Korean display name for a provider (`BasemapPolicy.h:81-91`).
pub(crate) fn provider_label(provider: TileProvider) -> &'static str {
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

/// Evaluates offline tile-pack policy verbatim from `BasemapPolicy.h:102-120`.
pub(crate) fn offline_caching_for_url(url_or_source: &str) -> OfflineDecision {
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

/// Referer header for a tile request (`BasemapPolicy.h:122-127`): only VWorld receives one.
pub(crate) fn referer_for_url(url_or_source: &str) -> &'static str {
    if provider_for_url(url_or_source) == TileProvider::VWorld {
        "https://localhost"
    } else {
        ""
    }
}

/// Formats estimated byte count matching `QLocale::formattedDataSize(..., 0, DataSizeTraditionalFormat)`.
pub(crate) fn format_data_size(bytes: i64) -> String {
    const KB: i64 = 1024;
    const MB: i64 = 1024 * 1024;
    const GB: i64 = 1024 * 1024 * 1024;
    let b = bytes.max(0);
    if b >= GB {
        format!("{} GB", (b + GB / 2) / GB)
    } else if b >= MB {
        format!("{} MB", (b + MB / 2) / MB)
    } else if b >= KB {
        format!("{} KB", (b + KB / 2) / KB)
    } else {
        format!("{b} B")
    }
}
