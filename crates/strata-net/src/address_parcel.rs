//! 지번·도로명 주소 해석과 대조 (C++ `parseParcelAddress` / `sameParcel`).
//!
//! `address_search` 본문을 300줄 이하로 유지하기 위해 분리했다. 공개 경로는 그대로다.

use super::*;

/// Normalizes Unicode dashes and collapses whitespace around `-` (`산 12 - 3`, `12－3`, `123-0 번지`).
#[must_use]
pub fn normalize_parcel_input(text: &str) -> String {
    let unified = text.replace(
        ['\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2014}', '\u{2212}', '\u{FF0D}'],
        "-",
    );
    let mut out = String::with_capacity(unified.len());
    let chars: Vec<char> = unified.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_whitespace() {
            let prev_dash = out.ends_with('-');
            let next_dash = chars[idx + 1..].iter().find(|c| !c.is_whitespace()) == Some(&'-');
            if prev_dash || next_dash { continue; }
            if !out.is_empty() && !out.ends_with(' ') { out.push(' '); }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

/// Parses a lot-number token (`123`, `123-4`, `123-0`, `123-4번지`, `123-4대`) into `(main, sub)`.
pub(super) fn parse_lot_number_token(lot_raw: &str, strip_jimok: bool) -> Option<(u32, u32)> {
    let mut s = lot_raw.trim();
    if let Some(stripped) = s.strip_suffix("번지") { s = stripped.trim(); }
    if strip_jimok { s = s.trim_end_matches(|c: char| !c.is_ascii_digit()); }
    if let Some((m_str, s_str)) = s.split_once('-') {
        let (m, sub) = (m_str.trim().parse::<u32>().ok()?, s_str.trim().parse::<u32>().ok()?);
        (m > 0 && m <= 9999 && sub <= 9999).then_some((m, sub))
    } else {
        let m = s.trim().parse::<u32>().ok()?;
        (m > 0 && m <= 9999).then_some((m, 0))
    }
}

/// Extracts `(mountain, main, sub)` from the tail of a tokenized address, removing the consumed tokens.
fn pop_lot_tail(tokens: &mut Vec<String>) -> Option<(bool, u32, u32)> {
    let mut lot_str = tokens.pop()?;
    if lot_str == "번지" {
        lot_str = tokens.pop()?;
    } else if let Some(stripped) = lot_str.strip_suffix("번지") {
        lot_str = stripped.trim().to_owned();
    }
    let mut mountain = false;
    if let Some(stripped) = lot_str.strip_prefix('산') {
        mountain = true;
        lot_str = stripped.trim().to_owned();
    } else if tokens.last().map(String::as_str) == Some("산") {
        mountain = true;
        tokens.pop();
    }
    let (main, sub) = parse_lot_number_token(&lot_str, false)?;
    Some((mountain, main, sub))
}

/// Formats `(mountain, main, sub)` as compact VWorld parcel lot (`산12-3`, `123-4`, `76`).
#[must_use]
pub(super) fn format_parcel_lot(mountain: bool, main: u32, sub: u32) -> String {
    let pfx = if mountain { "산" } else { "" };
    if sub > 0 { format!("{pfx}{main}-{sub}") } else { format!("{pfx}{main}") }
}

/// Parses a bare lot string (`123`, `123-4`, `산 12-3`, `123-0 번지`) into `(mountain, main, sub)`.
#[must_use]
pub fn parse_lot_parts(lot_raw: &str) -> Option<(bool, u32, u32)> {
    let normalized = normalize_parcel_input(lot_raw);
    let mut tokens: Vec<String> = normalized.split_whitespace().map(ToOwned::to_owned).collect();
    let parts = pop_lot_tail(&mut tokens)?;
    tokens.is_empty().then_some(parts)
}

/// Extracts `(mountain, main, sub)` from the tail of a full or bare parcel query.
#[must_use]
pub fn extract_lot_tail(text: &str) -> Option<(bool, u32, u32)> {
    let normalized = normalize_parcel_input(text);
    let mut tokens: Vec<String> = normalized.split_whitespace().map(ToOwned::to_owned).collect();
    pop_lot_tail(&mut tokens)
}

/// Builds a standard 19-digit Korean PNU (`bjd10` + `'1'|'2'` + 4-digit main + 4-digit sub).
#[must_use]
pub fn build_pnu_19(bjd10: &str, mountain: bool, main: u32, sub: u32) -> Option<String> {
    let code = bjd10.trim();
    if code.len() != 10 || !code.chars().all(|c| c.is_ascii_digit()) || main == 0 || main > 9999 || sub > 9999 {
        return None;
    }
    let mtn = if mountain { '2' } else { '1' };
    Some(format!("{code}{mtn}{main:04}{sub:04}"))
}

/// True when `query` is a bare lot number with no region/dong prefix (`123`, `123-4`, `산 12-3`, `123-4번지`).
#[must_use]
pub fn is_bare_lot_only(query: &str) -> bool {
    parse_lot_parts(query).is_some()
}

/// C++ `kaIsRoadAddress` (`AddressQuery.h:7-19`) 1:1
#[must_use]
pub fn is_road_address(query: &str) -> bool {
    let normalized = normalize_parcel_input(query);
    let words: Vec<&str> = normalized.split_whitespace().collect();
    if words.len() < 2 {
        return false;
    }
    let last = words[words.len() - 1];
    let last_trimmed = last.strip_suffix('번').unwrap_or(last);
    let valid_bldg = if let Some((main, sub)) = last_trimmed.split_once('-') {
        !main.is_empty()
            && main.chars().all(|c| c.is_ascii_digit())
            && !sub.is_empty()
            && sub.chars().all(|c| c.is_ascii_digit())
    } else {
        !last_trimmed.is_empty() && last_trimmed.chars().all(|c| c.is_ascii_digit())
    };
    if !valid_bldg {
        return false;
    }
    for &word in &words[..words.len() - 1] {
        if word.ends_with("대로") || word.ends_with("길") {
            return true;
        }
        if word.ends_with('로') && word != "세종로" {
            return true;
        }
    }
    false
}

/// C++ `KaAppBar::looksLikeLot` (`KaAppBar.cpp:78-83`) + Unicode dash / spaced `산 12 - 3 번지` support.
#[must_use]
pub fn looks_like_lot(query: &str) -> bool {
    if is_road_address(query) {
        return false;
    }
    let normalized = normalize_parcel_input(query);
    let mut tokens: Vec<String> = normalized.split_whitespace().map(ToOwned::to_owned).collect();
    if tokens.len() < 2 {
        return false;
    }
    let Some((mountain, _, _)) = pop_lot_tail(&mut tokens) else {
        return false;
    };
    // Preserve C++ behavior: `산 12-3` has 2 tokens before popping and counts as a lot-like query.
    !tokens.is_empty() || mountain
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParcelAddress {
    pub(crate) area: Vec<String>,
    pub(crate) mountain: bool,
    pub(crate) main: u32,
    pub(crate) sub: u32,
}

/// Shorthand parcel query missing a sido/sigungu prefix (e.g. `방촌동 123-4`, `동구 방촌동 산 12-3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LooseParcelQuery {
    pub(crate) area_suffix: Vec<String>,
    pub(crate) mountain: bool,
    pub(crate) main: u32,
    pub(crate) sub: u32,
}

fn is_legal_locality(token: &str) -> bool {
    if token == "세종로" || token.ends_with('동') || token.ends_with('리') {
        return true;
    }
    if let Some(stem) = token.strip_suffix('가') {
        if let Some(idx) = stem.rfind('동') {
            let digits = &stem[idx + '동'.len_utf8()..];
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) { return true; }
        }
        if stem.chars().rev().take_while(|c| c.is_ascii_digit()).count() > 0 { return true; }
    }
    false
}

/// C++ `parseParcelAddress` (`LocationSearch.cpp:31-65`) with normalized dash/space/`-0` handling.
pub(super) fn parse_parcel_address(text: &str) -> Option<ParcelAddress> {
    let normalized = normalize_parcel_input(text);
    let mut tokens: Vec<String> = normalized.split_whitespace().map(ToOwned::to_owned).collect();
    if tokens.len() < 2 {
        return None;
    }
    let (mountain, main, sub) = pop_lot_tail(&mut tokens)?;
    if tokens.is_empty() {
        return None;
    }
    tokens[0] = KoreaRegionCatalog::canonical_sido(&tokens[0]);
    let sejong = tokens[0] == "세종특별자치시";
    if sejong && tokens.get(1).map(String::as_str) == Some("세종시") {
        tokens.remove(1);
    }
    let province_known = KoreaRegionCatalog::is_known_sido(&tokens[0]);
    if !province_known || tokens.len() < if sejong { 2 } else { 3 } {
        return None;
    }
    if !sejong && !tokens[1].ends_with('시') && !tokens[1].ends_with('군') && !tokens[1].ends_with('구') {
        return None;
    }
    let last_area = tokens.last()?;
    if !is_legal_locality(last_area) {
        return None;
    }
    Some(ParcelAddress { area: tokens, mountain, main, sub })
}

/// Parses a shorthand parcel query containing at least a legal dong/ri/ga + lot number (`방촌동 123-4`).
pub(super) fn parse_loose_parcel(text: &str) -> Option<LooseParcelQuery> {
    let normalized = normalize_parcel_input(text);
    let mut tokens: Vec<String> = normalized.split_whitespace().map(ToOwned::to_owned).collect();
    if tokens.len() < 2 {
        return None;
    }
    let (mountain, main, sub) = pop_lot_tail(&mut tokens)?;
    if tokens.is_empty() {
        return None;
    }
    if !is_legal_locality(tokens.last()?) {
        return None;
    }
    Some(LooseParcelQuery { area_suffix: tokens, mountain, main, sub })
}

/// True when `result` matches `requested` (exact or `시 구` expansion).
pub(super) fn same_parcel(requested: &ParcelAddress, result: &ParcelAddress) -> bool {
    if requested.mountain != result.mountain
        || requested.main != result.main
        || requested.sub != result.sub
    {
        return false;
    }
    let sido_ok = !requested.area.is_empty()
        && !result.area.is_empty()
        && KoreaRegionCatalog::sido_equivalent(&requested.area[0], &result.area[0]);
    if !sido_ok {
        return false;
    }
    if requested.area[1..] == result.area[1..] {
        return true;
    }
    let mut expanded = result.area[1..].to_vec();
    if expanded.len() == requested.area.len()
        && expanded.len() > 2
        && expanded[0].ends_with('시')
        && expanded[1].ends_with('구')
    {
        expanded.remove(1);
        return requested.area[1..] == expanded[..];
    }
    false
}

/// True when `result` matches a shorthand `LooseParcelQuery` (exact lot + matching area suffix tokens).
pub(super) fn matches_loose_parcel(query: &LooseParcelQuery, result: &ParcelAddress) -> bool {
    if query.mountain != result.mountain || query.main != result.main || query.sub != result.sub {
        return false;
    }
    let n = query.area_suffix.len();
    if result.area.len() < n {
        return false;
    }
    let tail = &result.area[result.area.len() - n..];
    tail.iter().zip(query.area_suffix.iter()).all(|(r, q)| {
        r == q || KoreaRegionCatalog::sido_equivalent(r, q)
    })
}

pub(super) fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(*b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
