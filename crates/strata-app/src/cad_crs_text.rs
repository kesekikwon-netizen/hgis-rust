//! Text patterns in `CadCrsHints::fromText` (`CadCrsHints.cpp:59-78`).

pub(super) fn scan_epsg_words(text: &str, out: &mut Vec<String>) {
    // `EPSG\s*[:_-]?\s*(\d{4,5})(?!\d)` (`CadCrsHints.cpp:60-61`).
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        const EPSG: [char; 4] = ['E', 'P', 'S', 'G'];
        if !super::starts_ci(&chars[i..], &EPSG) {
            i += 1;
            continue;
        }
        let mut j = i + 4;
        while j < chars.len() && chars[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < chars.len() && matches!(chars[j], ':' | '_' | '-') {
            j += 1;
            while j < chars.len() && chars[j].is_ascii_whitespace() {
                j += 1;
            }
        }
        let start = j;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        let len = j - start;
        if (4..=5).contains(&len) {
            let digits: String = chars[start..j].iter().collect();
            super::add_auth(out, &format!("EPSG:{digits}"));
        }
        i = j.max(i + 1);
    }
}

pub(super) fn find_origin(text: &str) -> Option<usize> {
    let chars: Vec<char> = text.chars().collect();
    for i in 0..chars.len() {
        for (idx, (name, _, _)) in super::ORIGINS.iter().enumerate() {
            let name_chars: Vec<char> = name.chars().collect();
            if !chars[i..].starts_with(name_chars.as_slice()) {
                continue;
            }
            let mut j = i + name_chars.len();
            while j < chars.len() && chars[j].is_ascii_whitespace() {
                j += 1;
            }
            if chars[j..].starts_with(&['원', '점']) {
                return Some(idx);
            }
        }
    }
    None
}

pub(super) fn is_grs80(text: &str) -> bool {
    has_gap(text, "GRS", "80") || has_gap(text, "세계", "측지계") || has_token(text, "ITRF")
}

pub(super) fn is_bessel(text: &str) -> bool {
    has_token(text, "베셀")
        || has_token(text, "Bessel")
        || has_gap(text, "동경", "측지계")
        || has_gap(text, "지역", "측지계")
}

pub(super) fn has_utmk(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    for i in 0..chars.len() {
        if !super::starts_ci(&chars[i..], &['U', 'T', 'M']) {
            continue;
        }
        let mut j = i + 3;
        while j < chars.len() && chars[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < chars.len() && chars[j] == '-' {
            j += 1;
        }
        while j < chars.len() && chars[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < chars.len() && chars[j].eq_ignore_ascii_case(&'K') {
            return true;
        }
    }
    false
}

pub(super) fn has_katec(text: &str) -> bool {
    has_token(text, "KATEC")
}

/// Valid Korea bounding box in `EPSG:4326` (`[west_lon, south_lat, east_lon, north_lat]`).
pub(crate) const KOREA_WGS84_BOUNDS: [f64; 4] = [124.0, 32.0, 132.0, 39.5];

/// Ranked CRS candidate with its stated and PROJ Korea-validity flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RankedCrs {
    pub(crate) auth_id: &'static str,
    pub(crate) epsg: u32,
    pub(crate) stated: bool,
    pub(crate) in_korea: bool,
}

/// Robust 5th–95th percentile extent (`CadDrawingReader.cpp:122-135`) so stray outlier points
/// do not poison CRS detection. Falls back to exact min/max when fewer than 10 points exist.
#[must_use]
pub(crate) fn robust_bbox_from_points(pts: &[[f64; 2]]) -> Option<[f64; 4]> {
    let mut xs: Vec<f64> = pts.iter().filter(|p| p[0].is_finite() && p[1].is_finite()).map(|p| p[0]).collect();
    let mut ys: Vec<f64> = pts.iter().filter(|p| p[0].is_finite() && p[1].is_finite()).map(|p| p[1]).collect();
    if xs.is_empty() {
        return None;
    }
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    let last = xs.len() - 1;
    let trim = if xs.len() >= 10 { last / 20 } else { 0 };
    Some([xs[trim], ys[trim], xs[last - trim], ys[last - trim]])
}

/// Whether `bbox` interpreted in `epsg` transforms into Korea (`[124..132 E, 32..39.5 N]` in
/// `EPSG:4326`) via PROJ (`strata_engine::Transformer::new(epsg, 4326)` — never hand-written).
#[must_use]
pub(crate) fn bbox_valid_in_korea(epsg: u32, bbox: [f64; 4]) -> bool {
    if !bbox.iter().all(|v| v.is_finite()) || bbox[2] < bbox[0] || bbox[3] < bbox[1] {
        return false;
    }
    let centre = [(bbox[0] + bbox[2]) * 0.5, (bbox[1] + bbox[3]) * 0.5];
    let side = (bbox[2] - bbox[0]).max(bbox[3] - bbox[1]);
    if epsg == 4326 {
        if side > 10.0 {
            return false;
        }
    } else if (centre[0].abs() < 50_000.0 && centre[1].abs() < 50_000.0) || side > 1_500_000.0 {
        // Near-origin local drawing (`CadCrsGuess.cpp:25`, 50 km) or unscaled non-metre coords.
        return false;
    }
    let Ok(to_wgs84) = strata_engine::Transformer::new(epsg, 4326) else {
        return false;
    };
    let Ok(lon_lat) = to_wgs84.transform(centre) else {
        return false;
    };
    let in_korea = lon_lat[0].is_finite()
        && lon_lat[1].is_finite()
        && (KOREA_WGS84_BOUNDS[0]..=KOREA_WGS84_BOUNDS[2]).contains(&lon_lat[0])
        && (KOREA_WGS84_BOUNDS[1]..=KOREA_WGS84_BOUNDS[3]).contains(&lon_lat[1]);
    if !in_korea {
        return false;
    }
    [[bbox[0], bbox[1]], [bbox[2], bbox[3]]].into_iter().all(|pt| {
        to_wgs84.transform(pt).is_ok_and(|ll| {
            ll[0].is_finite()
                && ll[1].is_finite()
                && (120.0..=136.0).contains(&ll[0])
                && (28.0..=43.0).contains(&ll[1])
        })
    })
}

type CrsRankKey = (u8, u8, usize, usize, u8, usize);

/// Deterministically ranks all candidate CRSs by:
/// stated text -> PROJ Korea bbox validity -> recent -> `work_epsg` -> default candidate order.
#[must_use]
pub(crate) fn rank_crs_candidates(
    stated: &[String],
    bbox: Option<[f64; 4]>,
    recent: &[String],
    work_epsg: u32,
) -> Vec<RankedCrs> {
    let mut scored: Vec<(CrsRankKey, RankedCrs)> = super::CANDIDATE_AUTH_IDS
        .iter()
        .enumerate()
        .filter_map(|(default_idx, &auth_id)| {
            let epsg = auth_id.strip_prefix("EPSG:")?.parse::<u32>().ok()?;
            let stated_pos = stated.iter().position(|s| s == auth_id);
            let recent_pos = recent.iter().position(|r| r == auth_id);
            let in_korea = bbox.is_some_and(|b| bbox_valid_in_korea(epsg, b));
            let key = (
                u8::from(stated_pos.is_none()),
                if bbox.is_some() { u8::from(!in_korea) } else { 0 },
                stated_pos.unwrap_or(usize::MAX),
                recent_pos.unwrap_or(usize::MAX),
                u8::from(epsg != work_epsg),
                default_idx,
            );
            Some((
                key,
                RankedCrs { auth_id, epsg, stated: stated_pos.is_some(), in_korea },
            ))
        })
        .collect();
    scored.sort_by_key(|(key, _)| *key);
    scored.into_iter().map(|(_, item)| item).collect()
}

/// Picks the top-ranked EPSG code when it is explicitly stated or projects inside Korea via PROJ.
/// Returns `None` for unstated local-origin coordinates outside Korea (`NoCoordinates`).
#[must_use]
pub(crate) fn pick_best_crs(
    stated: &[String],
    bbox: Option<[f64; 4]>,
    recent: &[String],
    work_epsg: u32,
) -> Option<u32> {
    rank_crs_candidates(stated, bbox, recent, work_epsg)
        .into_iter()
        .next()
        .filter(|top| top.stated || top.in_korea)
        .map(|top| top.epsg)
}

fn has_token(text: &str, token: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let needle: Vec<char> = token.chars().collect();
    if needle.is_empty() || chars.len() < needle.len() {
        return false;
    }
    chars
        .windows(needle.len())
        .any(|window| super::starts_ci(window, &needle))
}

fn has_gap(text: &str, left: &str, right: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    for i in 0..chars.len() {
        if !super::starts_ci(&chars[i..], &left_chars) {
            continue;
        }
        let mut j = i + left_chars.len();
        while j < chars.len() && chars[j].is_ascii_whitespace() {
            j += 1;
        }
        if super::starts_ci(&chars[j..], &right_chars) {
            return true;
        }
    }
    false
}
