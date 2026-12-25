//! Bundled real South Korea Si·Do (17) and Si·Gun·Gu (250) administrative boundaries decoded once
//! from `data/korea_admin_boundaries.json` (Statistics Korea / SGIS 2018 census boundaries,
//! Korea Open Government License Type 1 / 공공누리 제1유형; see `THIRD_PARTY_NOTICES.md`).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;
use strata_net::vworld_client::AdminBoundaryFeature;

const KOREA_TOPO_JSON: &str = include_str!("../../../data/korea_admin_boundaries.json");

type RawArcPolys = Vec<Vec<Vec<i32>>>;
type RawProvFeature = (String, String, String, RawArcPolys);
type RawMuniFeature = (String, String, RawArcPolys);
type PolygonCoords = Vec<Vec<Vec<[f64; 2]>>>;

#[derive(Deserialize)]
struct RawTopo {
    b: [f64; 4],
    g: f64,
    pa: Vec<Vec<i32>>,
    pf: Vec<RawProvFeature>,
    ma: Vec<Vec<i32>>,
    mf: Vec<RawMuniFeature>,
}

struct BuiltinKoreaMaps {
    sido: Vec<AdminBoundaryFeature>,
    sigungu_by_sido: HashMap<String, Vec<AdminBoundaryFeature>>,
}

fn decode_arcs(raw_arcs: &[Vec<i32>], bounds: [f64; 4], grid: f64) -> Vec<Vec<[f64; 2]>> {
    let [min_x, min_y, max_x, max_y] = bounds;
    let span_x = max_x - min_x;
    let span_y = max_y - min_y;
    raw_arcs
        .iter()
        .map(|flat| {
            let mut pts = Vec::with_capacity(flat.len() / 2);
            if flat.len() < 2 {
                return pts;
            }
            let mut x = flat[0];
            let mut y = flat[1];
            pts.push([min_x + (f64::from(x) / grid) * span_x, min_y + (f64::from(y) / grid) * span_y]);
            for chunk in flat[2..].chunks_exact(2) {
                x += chunk[0];
                y += chunk[1];
                pts.push([min_x + (f64::from(x) / grid) * span_x, min_y + (f64::from(y) / grid) * span_y]);
            }
            pts
        })
        .collect()
}

fn decode_ring(arc_refs: &[i32], arcs: &[Vec<[f64; 2]>]) -> Vec<[f64; 2]> {
    let mut ring: Vec<[f64; 2]> = Vec::new();
    for &arc_ref in arc_refs {
        let rev = arc_ref < 0;
        let idx = if rev { (!arc_ref) as usize } else { arc_ref as usize };
        let Some(arc) = arcs.get(idx) else { continue };
        let push_pt = |out: &mut Vec<[f64; 2]>, pt: [f64; 2]| {
            if out.last().is_none_or(|prev| (prev[0] - pt[0]).abs() > 1e-9 || (prev[1] - pt[1]).abs() > 1e-9) {
                out.push(pt);
            }
        };
        if rev {
            for &pt in arc.iter().rev() {
                push_pt(&mut ring, pt);
            }
        } else {
            for &pt in arc {
                push_pt(&mut ring, pt);
            }
        }
    }
    if ring.len() >= 3 && ring.first() != ring.last() {
        ring.push(ring[0]);
    }
    ring
}

fn decode_polygons(
    raw_polys: &[Vec<Vec<i32>>],
    arcs: &[Vec<[f64; 2]>],
) -> Option<(PolygonCoords, [f64; 4])> {
    let mut polygons = Vec::with_capacity(raw_polys.len());
    let (mut w, mut s, mut e, mut n) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for raw_poly in raw_polys {
        let mut rings = Vec::with_capacity(raw_poly.len());
        for (ri, raw_ring) in raw_ring_iter(raw_poly) {
            let ring = decode_ring(raw_ring, arcs);
            if ri == 0 && ring.len() < 4 {
                rings.clear();
                break;
            }
            if ring.len() >= 4 {
                if ri == 0 {
                    for &[lon, lat] in &ring {
                        w = w.min(lon);
                        s = s.min(lat);
                        e = e.max(lon);
                        n = n.max(lat);
                    }
                }
                rings.push(ring);
            }
        }
        if !rings.is_empty() {
            polygons.push(rings);
        }
    }
    if polygons.is_empty() || !(w.is_finite() && s.is_finite() && e > w && n > s) {
        return None;
    }
    Some((polygons, [w, s, e, n]))
}

fn raw_ring_iter(raw_poly: &[Vec<i32>]) -> impl Iterator<Item = (usize, &[i32])> {
    raw_poly.iter().enumerate().map(|(i, r)| (i, r.as_slice()))
}

fn maps() -> &'static BuiltinKoreaMaps {
    static STORE: OnceLock<BuiltinKoreaMaps> = OnceLock::new();
    STORE.get_or_init(|| {
        let Ok(raw) = serde_json::from_str::<RawTopo>(KOREA_TOPO_JSON) else {
            return BuiltinKoreaMaps { sido: Vec::new(), sigungu_by_sido: HashMap::new() };
        };
        let prov_arcs = decode_arcs(&raw.pa, raw.b, raw.g);
        let muni_arcs = decode_arcs(&raw.ma, raw.b, raw.g);

        let mut code_to_sido: HashMap<String, String> = HashMap::new();
        let mut sido = Vec::with_capacity(raw.pf.len());
        for (code, name, short, raw_polys) in raw.pf {
            code_to_sido.insert(code, name.clone());
            let Some((polygons, bbox_wgs84)) = decode_polygons(&raw_polys, &prov_arcs) else { continue };
            // Leave `code` empty so VWorld requests never receive KOSTAT statistical codes.
            sido.push(AdminBoundaryFeature {
                full_name: name.clone(),
                name,
                short_name: short,
                code: String::new(),
                bbox_wgs84,
                polygons,
            });
        }

        let mut sigungu_by_sido: HashMap<String, Vec<AdminBoundaryFeature>> = HashMap::new();
        for (raw_code, name, raw_polys) in raw.mf {
            // Gunwi-gun (legacy Gyeongbuk code 37310) merged into Daegu (22) in 2023.
            let prov_code = if raw_code == "37310" || name == "군위군" {
                "22"
            } else {
                raw_code.get(..2).unwrap_or("")
            };
            let Some(sido_name) = code_to_sido.get(prov_code) else { continue };
            let Some((polygons, bbox_wgs84)) = decode_polygons(&raw_polys, &muni_arcs) else { continue };
            let short_name = name.split_once(' ').map_or_else(|| name.clone(), |(_, gu)| gu.to_owned());
            let full_name = format!("{sido_name} {name}");
            // Leave `code` empty so VWorld `emd_boundaries_url` queries by `full_nm:like:<sido> <city>`.
            sigungu_by_sido.entry(sido_name.clone()).or_default().push(AdminBoundaryFeature {
                name,
                short_name,
                full_name,
                code: String::new(),
                bbox_wgs84,
                polygons,
            });
        }

        BuiltinKoreaMaps { sido, sigungu_by_sido }
    })
}

/// Returns all 17 bundled real Korean provinces (EPSG:4326).
pub(crate) fn builtin_sido_features() -> Vec<AdminBoundaryFeature> {
    maps().sido.clone()
}

/// Returns bundled real Si·Gun·Gu polygons for `canon_sido` (EPSG:4326).
/// Merged `전남광주통합특별시` combines both `광주광역시` and `전라남도`.
pub(crate) fn builtin_sigungu_features(canon_sido: &str) -> Vec<AdminBoundaryFeature> {
    let m = maps();
    if canon_sido == "전남광주통합특별시" {
        let mut out = Vec::new();
        for legacy in ["광주광역시", "전라남도"] {
            if let Some(list) = m.sigungu_by_sido.get(legacy) {
                out.extend(list.iter().cloned());
            }
        }
        return out;
    }
    m.sigungu_by_sido.get(canon_sido).cloned().unwrap_or_default()
}
