//! VWorld Data API 2.0 request/pagination/envelope parser for `soil_vworld.rs`.

use std::cell::Cell as StdCell;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::collection::merge_feature_collections;
use crate::geojson::{declared_epsg, named_epsg};
use crate::river_prepare::KEY_REFUSED;
use crate::river_request::{REFERER, USER_AGENT};
use crate::soil_vworld_palette::SoilTopic;
use crate::tiled_fetch::{Outcome, Piece, Range};
use crate::transfer::{Download, Request, TransferFailure, NOT_REACHED, TOO_SLOW};

const SERVICE: &str = "https://api.vworld.kr/req/data";
pub(super) const PAGE_SIZE: usize = 1000;
pub(super) const MAX_PAGES: usize = 10;
const PIECE_BUDGET: Duration = Duration::from_secs(180);

pub(super) const RATE_LIMITED: &str = "VWorld 일일 요청 한도를 초과했습니다. 잠시 후 다시 시도해 주세요.";
pub(super) const NOT_SENT: &str = "VWorld 토양 주제도 서버가 올바른 응답을 보내지 못했습니다. 잠시 후 다시 시도하세요.";
pub(super) const TOO_MANY: &str = "토양 데이터가 한 번에 받을 수 있는 양을 넘었습니다. 범위를 좁혀 다시 내려받으세요.";
pub(super) const NOT_CARRIED: &str = "토양 좌표를 변환하지 못했습니다. 기존 지도는 유지됩니다.";

/// Builds one VWorld Data API 2.0 `GetFeature` URL (`EPSG:4326`). Key is never logged.
#[must_use]
pub fn page_url(topic: SoilTopic, range: &Range, page: usize, key: &str) -> String {
    format!(
        "{SERVICE}?service=data&version=2.0&request=GetFeature&format=json&data={}&size={PAGE_SIZE}&page={page}&crs=EPSG:4326&geometry=true&attribute=true&geomFilter=BOX({:.8},{:.8},{:.8},{:.8})&key={key}",
        topic.dataset_id(),
        range[0],
        range[1],
        range[2],
        range[3],
    )
}

fn parse_u64_field(value: Option<&Value>) -> Option<u64> {
    match value {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

pub(super) fn collection_epsg(fc: &Map<String, Value>) -> Option<u32> {
    match fc.get("crs") {
        None | Some(Value::Null) => Some(4326),
        Some(Value::String(s)) => named_epsg(s),
        Some(_) => declared_epsg(fc),
    }
}

fn empty_fc_bytes(epsg: u32) -> Vec<u8> {
    serde_json::json!({
        "type": "FeatureCollection",
        "crs": { "type": "name", "properties": { "name": format!("EPSG:{epsg}") } },
        "features": []
    })
    .to_string()
    .into_bytes()
}

fn is_key_error_code(code: &str) -> bool {
    let up = code.trim().to_ascii_uppercase();
    matches!(
        up.as_str(),
        "INVALID_KEY" | "INCORRECT_KEY" | "UNREGISTERED_KEY" | "EXPIRED_KEY" | "KEY_ERROR" | "UNREGISTERED_DOMAIN"
    ) || up.contains("KEY")
}

/// Fetches all pages of one bounding box from VWorld Data API 2.0 and returns a normalized
/// GeoJSON `FeatureCollection` ready for `tiled_fetch::fetch` merging.
pub(super) fn fetch_piece(
    topic: SoilTopic,
    range: &Range,
    key: &str,
    download: Download<'_>,
    cancelled: &dyn Fn() -> bool,
    key_refused: &StdCell<bool>,
    shared_epsg: &StdCell<Option<u32>>,
) -> Piece {
    let fail = |outcome, msg: &str| Piece { outcome, body: Vec::new(), error: msg.to_owned() };
    let started = Instant::now();
    let mut page_bodies: Vec<Vec<u8>> = Vec::new();
    let mut piece_epsg: Option<u32> = None;
    let mut total_pages: usize = 1;

    for page in 1..=MAX_PAGES {
        if cancelled() {
            return fail(Outcome::Cancelled, "");
        }
        if page > 1 && started.elapsed() >= PIECE_BUDGET {
            return fail(Outcome::Slow, TOO_SLOW);
        }
        let req = Request::large(page_url(topic, range, page, key), USER_AGENT).with_referer(REFERER);
        let body = match download(&req) {
            Ok(b) => b,
            Err(TransferFailure::Cancelled) => return fail(Outcome::Cancelled, ""),
            Err(TransferFailure::Timeout) => return fail(Outcome::Slow, TOO_SLOW),
            Err(TransferFailure::ServiceUnavailable) => return fail(Outcome::Fatal, crate::transfer::SERVICE_UNAVAILABLE),
            Err(TransferFailure::Network) => return fail(Outcome::Transient, NOT_REACHED),
        };
        let Ok(root) = serde_json::from_slice::<Value>(&body) else {
            return fail(Outcome::Fatal, NOT_SENT);
        };
        let Some(resp) = root.get("response").and_then(Value::as_object) else {
            return fail(Outcome::Fatal, NOT_SENT);
        };
        let status = resp.get("status").and_then(Value::as_str).unwrap_or("");
        if status.eq_ignore_ascii_case("NOT_FOUND") {
            if page == 1 {
                return Piece { outcome: Outcome::Complete, body: empty_fc_bytes(shared_epsg.get().unwrap_or(4326)), error: String::new() };
            }
            return fail(Outcome::Fatal, NOT_SENT);
        }
        if !status.eq_ignore_ascii_case("OK") {
            let code = resp.get("error").and_then(|e| e.get("code")).and_then(Value::as_str).unwrap_or("");
            if is_key_error_code(code) {
                key_refused.set(true);
                return fail(Outcome::Fatal, KEY_REFUSED);
            }
            let up = code.trim().to_ascii_uppercase();
            if up.contains("OVER_REQUEST") || up.contains("OVER_LIMIT") {
                return fail(Outcome::Fatal, RATE_LIMITED);
            }
            return fail(Outcome::Fatal, NOT_SENT);
        }
        let Some(fc_obj) = resp.get("result").and_then(|r| r.get("featureCollection")).and_then(Value::as_object) else {
            return fail(Outcome::Fatal, NOT_SENT);
        };
        let Some(features) = fc_obj.get("features").and_then(Value::as_array) else {
            return fail(Outcome::Fatal, NOT_SENT);
        };
        if features.is_empty() && page == 1 {
            return Piece { outcome: Outcome::Complete, body: empty_fc_bytes(shared_epsg.get().unwrap_or(4326)), error: String::new() };
        }
        let Some(epsg) = collection_epsg(fc_obj) else {
            return fail(Outcome::Fatal, NOT_CARRIED);
        };
        if let Some(prev) = piece_epsg.or_else(|| shared_epsg.get()) {
            if prev != epsg {
                return fail(Outcome::Fatal, NOT_CARRIED);
            }
        }
        piece_epsg = Some(epsg);
        shared_epsg.set(Some(epsg));
        if page == 1 {
            let rec_total = parse_u64_field(resp.get("record").and_then(|r| r.get("total")));
            if rec_total.is_some_and(|n| n > (MAX_PAGES * PAGE_SIZE) as u64) {
                return fail(Outcome::TooLarge, TOO_MANY);
            }
            let Some(tp) = parse_u64_field(resp.get("page").and_then(|p| p.get("total"))).filter(|&n| n >= 1) else {
                return fail(Outcome::Fatal, NOT_SENT);
            };
            if tp > MAX_PAGES as u64 {
                return fail(Outcome::TooLarge, TOO_MANY);
            }
            #[allow(clippy::cast_possible_truncation)]
            {
                total_pages = tp as usize;
            }
        }
        let normalized = serde_json::json!({
            "type": "FeatureCollection",
            "crs": { "type": "name", "properties": { "name": format!("EPSG:{epsg}") } },
            "features": features,
        });
        page_bodies.push(normalized.to_string().into_bytes());
        if page >= total_pages {
            break;
        }
    }
    if page_bodies.is_empty() {
        return Piece { outcome: Outcome::Complete, body: empty_fc_bytes(piece_epsg.unwrap_or(4326)), error: String::new() };
    }
    match merge_feature_collections(&page_bodies) {
        Ok(merged) => Piece { outcome: Outcome::Complete, body: merged, error: String::new() },
        Err(e) => fail(Outcome::Fatal, &e),
    }
}
