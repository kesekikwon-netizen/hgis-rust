//! Feature extraction, encoding fallback, polygon clipping, and cross-sheet deduplication for local
//! NAAS 분포지형 (`soil_type_geo`) SHP and GPKG files (companion to `soil_local.rs`).

use std::path::Path;

use strata_engine::{
    list_gpkg_layers_fast, polygons_area, read_shapefile_within, read_table_within, shapefile_extent,
    shapefile_facts, table_facts, Cell, PolygonRings, Row, Scope, ScopeTest, ShapeKind, Shapes,
    Transformer,
};

use super::scan;
use crate::geology_colour::hex;
use crate::heritage::shapefile_encoding;
use crate::soil_prepare::{LABEL_MIN_AREA, STORED_EPSG, TABLE};
use crate::soil_terrain::{cell_terrain_code, label_text, pick_landform_column, terrain_colour};
use crate::transfer::{Stopped, CANCELLED};

/// Quantized geometry signature in `EPSG:5186` for O(1) cross-sheet duplicate suppression.
/// Uses the lexicographically minimum vertex so it is invariant to CW/CCW winding and start rotation.
pub(super) type PolySig = (String, i64, i64, i64, i64, i64, usize, i64, i64);

enum ShpProbe {
    SkipPermanently,
    RetryEncoding,
    Matched(Vec<(Row, PolySig)>),
}

fn polygon_signature(code: &str, polygons: &[PolygonRings], area_m2: f64) -> PolySig {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let mut verts = 0usize;
    let mut min_v = (i64::MAX, i64::MAX);
    #[allow(clippy::cast_possible_truncation)]
    let cm = |v: f64| (v * 100.0).round() as i64;
    for rings in polygons {
        for ring in rings {
            verts += ring.len();
            for p in ring {
                b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
                let q = (cm(p[0]), cm(p[1]));
                if q < min_v {
                    min_v = q;
                }
            }
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    let area_d1 = (area_m2 * 10.0).round() as i64;
    (code.to_owned(), cm(b[0]), cm(b[1]), cm(b[2]), cm(b[3]), area_d1, verts, min_v.0, min_v.1)
}

/// Resolves an explicit sibling `.cpg` file to a GDAL encoding token, stripping UTF-8 BOM and mapping
/// common Korean/Windows aliases (`ANSI`, `SYSTEM`, `MS949`, `EUC_KR`, `Windows-949`, `65001`).
#[must_use]
pub fn resolve_cpg_encoding(shp: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(shp.with_extension("cpg")).ok()?;
    let clean = raw.trim_start_matches('\u{feff}').trim();
    if clean.is_empty() {
        return None;
    }
    let low = clean.to_ascii_lowercase();
    if matches!(low.as_str(), "utf-8" | "utf_8" | "utf8" | "65001") {
        Some("UTF-8".to_owned())
    } else if matches!(
        low.as_str(),
        "cp949" | "ms949" | "euc-kr" | "euc_kr" | "euckr" | "windows-949" | "ks_c_5601-1987" | "949" | "ansi" | "system"
    ) {
        Some("CP949".to_owned())
    } else {
        Some(clean.to_owned())
    }
}

fn clip_and_style_row(
    row: Row,
    carry: Option<&Transformer>,
    clipper: &ScopeTest<'_>,
) -> Option<(Row, bool, PolySig)> {
    let Shapes::Polygons(polys) = row.shapes else {
        return None;
    };
    let mut clipped = Vec::new();
    for rings in polys {
        let mut carried = Vec::with_capacity(rings.len());
        let mut bad_exterior = false;
        for (ring_idx, ring) in rings.into_iter().enumerate() {
            let pts = match carry {
                Some(tr) => match tr.transform_all(&ring) {
                    Ok(v) => v,
                    Err(_) => {
                        if ring_idx == 0 {
                            bad_exterior = true;
                            break;
                        }
                        continue;
                    }
                },
                None => ring,
            };
            let invalid = pts.len() < 4 || pts.iter().flatten().any(|v| !v.is_finite());
            if invalid {
                if ring_idx == 0 {
                    bad_exterior = true;
                    break;
                }
                continue;
            }
            carried.push(pts);
        }
        if bad_exterior || carried.is_empty() {
            continue;
        }
        if let Ok(parts) = clipper.cut_polygon(&carried) {
            clipped.extend(parts);
        }
    }
    if clipped.is_empty() {
        return None;
    }
    let normalized = cell_terrain_code(row.cells.first());
    let code = normalized.unwrap_or("");
    let area = polygons_area(&clipped).unwrap_or(0.0);
    let label = if area < LABEL_MIN_AREA { "" } else { label_text(code) };
    let sig = polygon_signature(code, &clipped, area);
    let styled = Row {
        shapes: Shapes::Polygons(clipped),
        cells: vec![
            Cell::Text(code.to_owned()),
            Cell::Text(hex(terrain_colour(code))),
            Cell::Text(label.to_owned()),
        ],
    };
    Some((styled, normalized.is_some(), sig))
}

fn read_shp_with_encoding(
    path: &Path,
    encoding: &str,
    scope: &Scope,
    clipper: &ScopeTest<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<ShpProbe, Stopped> {
    let Ok(facts) = shapefile_facts(path, encoding) else { return Ok(ShpProbe::SkipPermanently) };
    if facts.kind != ShapeKind::Polygons || facts.rows == 0 {
        return Ok(ShpProbe::SkipPermanently);
    }
    let Some(src_epsg) = facts.epsg else { return Ok(ShpProbe::SkipPermanently) };
    let Ok(queries) = scan::component_query_boxes(scope, src_epsg) else {
        return Ok(ShpProbe::SkipPermanently);
    };
    let extent = shapefile_extent(path, encoding).ok();
    if !scan::extent_overlaps_any(extent, facts.rows, &queries) {
        return Ok(ShpProbe::SkipPermanently);
    }
    let Some(col) = pick_landform_column(&facts.columns) else {
        return Ok(ShpProbe::RetryEncoding);
    };
    let carry = if src_epsg == STORED_EPSG {
        None
    } else {
        let Ok(tr) = Transformer::new(src_epsg, STORED_EPSG) else {
            return Ok(ShpProbe::SkipPermanently);
        };
        Some(tr)
    };
    let mut out = Vec::new();
    let mut valid_codes = 0usize;
    let mut aborted = false;
    for q in &queries {
        if cancelled() {
            return Err(Stopped::Cancelled(CANCELLED.to_owned()));
        }
        let res = read_shapefile_within(path, encoding, &[col.as_str()], *q, &mut |row| {
            if cancelled() {
                aborted = true;
                return false;
            }
            if let Some((styled, is_valid, sig)) = clip_and_style_row(row, carry.as_ref(), clipper) {
                if is_valid {
                    valid_codes += 1;
                }
                out.push((styled, sig));
            }
            true
        });
        if aborted {
            return Err(Stopped::Cancelled(CANCELLED.to_owned()));
        }
        if res.is_err() {
            return Ok(ShpProbe::SkipPermanently);
        }
    }
    if valid_codes > 0 {
        Ok(ShpProbe::Matched(out))
    } else if out.is_empty() {
        Ok(ShpProbe::SkipPermanently)
    } else {
        Ok(ShpProbe::RetryEncoding)
    }
}

pub(super) fn extract_shapefile(
    path: &Path,
    scope: &Scope,
    clipper: &ScopeTest<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(Row, PolySig)>, Stopped> {
    let explicit_cpg = resolve_cpg_encoding(path);
    let primary = explicit_cpg.clone().unwrap_or_else(|| shapefile_encoding(path).to_owned());
    match read_shp_with_encoding(path, &primary, scope, clipper, cancelled)? {
        ShpProbe::Matched(rows) => return Ok(rows),
        ShpProbe::SkipPermanently => return Ok(Vec::new()),
        ShpProbe::RetryEncoding => {}
    }
    // Only retry opposite encoding when .cpg is absent AND the file actually overlapped our scope.
    if explicit_cpg.is_none() {
        let alt = if primary.eq_ignore_ascii_case("UTF-8") { "CP949" } else { "UTF-8" };
        if let ShpProbe::Matched(rows) = read_shp_with_encoding(path, alt, scope, clipper, cancelled)? {
            return Ok(rows);
        }
    }
    Ok(Vec::new())
}

pub(super) fn extract_gpkg(
    path: &Path,
    scope: &Scope,
    clipper: &ScopeTest<'_>,
    require_valid_code: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(Row, PolySig)>, Stopped> {
    let Ok(mut layers) = list_gpkg_layers_fast(path) else { return Ok(Vec::new()) };
    layers.retain(|l| l.kind == ShapeKind::Polygons && l.rows > 0);
    layers.sort_by_key(|l| (l.name != TABLE, l.name.clone()));

    let mut collected = Vec::new();
    for info in layers {
        if cancelled() {
            return Err(Stopped::Cancelled(CANCELLED.to_owned()));
        }
        let Some(src_epsg) = info.epsg else { continue };
        let Ok(queries) = scan::component_query_boxes(scope, src_epsg) else { continue };
        if !scan::extent_overlaps_any(info.extent, info.rows, &queries) {
            continue;
        }
        let Ok(facts) = table_facts(path, &info.name) else { continue };
        let Some(col) = pick_landform_column(&facts.columns) else { continue };
        let carry = if src_epsg == STORED_EPSG {
            None
        } else {
            let Ok(tr) = Transformer::new(src_epsg, STORED_EPSG) else { continue };
            Some(tr)
        };
        let mut table_rows = Vec::new();
        let mut valid_codes = 0usize;
        let mut aborted = false;
        let mut read_err = false;
        for q in &queries {
            if cancelled() {
                return Err(Stopped::Cancelled(CANCELLED.to_owned()));
            }
            let res = read_table_within(path, &info.name, &[col.as_str()], *q, &mut |row| {
                if cancelled() {
                    aborted = true;
                    return false;
                }
                if let Some((styled, is_valid, sig)) = clip_and_style_row(row, carry.as_ref(), clipper) {
                    if is_valid {
                        valid_codes += 1;
                    }
                    table_rows.push((styled, sig));
                }
                true
            });
            if aborted {
                return Err(Stopped::Cancelled(CANCELLED.to_owned()));
            }
            if res.is_err() {
                read_err = true;
                break;
            }
        }
        if !read_err && (!require_valid_code || valid_codes > 0) {
            collected.extend(table_rows);
        }
    }
    Ok(collected)
}
