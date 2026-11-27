//! DXF entity scanner for `topo_scan` (`TopographicCatalog.cpp:104-109, 181-209`).

use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::Path;

use super::topo_codebook::infer_code;
use super::topo_types::{Extent, Record};

/// DXF 도형 갈래 — C++ `TopographicCatalog.cpp:104-109` `geometryName` 표시 문자열.
fn geometry_family(entity: &str) -> Option<&'static str> {
    match entity {
        "LINE" | "LWPOLYLINE" | "POLYLINE" | "ARC" | "CIRCLE" | "SPLINE" | "ELLIPSE" | "MLINE"
        | "LEADER" | "DIMENSION" => Some("LineString"),
        "POINT" | "TEXT" | "MTEXT" | "INSERT" | "ATTRIB" => Some("Point"),
        "HATCH" | "SOLID" | "TRACE" | "3DFACE" => Some("Polygon"),
        _ => None,
    }
}

/// DXF 한 파일을 CAD 레이어·도형 갈래별로 나눈다 — C++ `TopographicCatalog.cpp:181-209`.
pub(super) fn read_dxf(path: &Path, crs_auth_id: &str, review_reason: Option<String>) -> Vec<Record> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut reader = std::io::BufReader::new(file);
    let mut code_line = String::new();
    let mut value_line = String::new();
    let mut entity = String::new();
    let mut layer = String::new();
    let mut pending_x: Option<f64> = None;
    let mut found: BTreeMap<(String, String), Option<Extent>> = BTreeMap::new();
    loop {
        code_line.clear();
        if reader.read_line(&mut code_line).unwrap_or(0) == 0 {
            break;
        }
        value_line.clear();
        if reader.read_line(&mut value_line).unwrap_or(0) == 0 {
            break;
        }
        let code = code_line.trim();
        let value = value_line.trim();
        match code {
            "0" => {
                entity = value.to_owned();
                layer.clear();
                pending_x = None;
            }
            "8" => layer = value.to_owned(),
            "10" | "20" => {
                let Ok(number) = value.parse::<f64>() else {
                    pending_x = None;
                    continue;
                };
                if !number.is_finite() {
                    pending_x = None;
                    continue;
                }
                let Some(family) = geometry_family(&entity) else {
                    continue;
                };
                let key = (layer.clone(), family.to_owned());
                let slot = found.entry(key).or_insert(None);
                if code == "10" {
                    pending_x = Some(number);
                    continue;
                }
                let Some(x) = pending_x.take() else {
                    continue;
                };
                let one = Extent { min_x: x, min_y: number, max_x: x, max_y: number };
                *slot = match *slot {
                    Some(mut merged) => {
                        merged.merge(one);
                        Some(merged)
                    }
                    None => Some(one),
                };
            }
            _ => pending_x = None,
        }
    }
    let source = path.to_string_lossy().into_owned();
    found
        .into_iter()
        .filter(|((layer, _), _)| !layer.is_empty())
        .map(|((layer, _family), extent)| {
            let (category, name) = infer_code(&layer);
            Record {
                source: source.clone(),
                layer_name: layer.clone(),
                cad_layer: layer.clone(),
                display_name: if name.is_empty() { format!("미분류 · {layer}") } else { name },
                crs_auth_id: crs_auth_id.to_owned(),
                extent,
                category,
                review_reason: review_reason.clone(),
                missing_prj: false,
            }
        })
        .collect()
}
