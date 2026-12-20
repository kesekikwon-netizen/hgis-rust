//! RFC 7946 GeoJSON (`.geojson` / `.json`) ingestion for user files.
//!
//! Parses using `serde_json`, converts lon/lat (`EPSG:4326`) — or an explicitly named CRS — to
//! the work CRS via `strata_engine::Transformer` (never identity pass-through for unknown CRS),
//! and writes derived GeoPackage tables under a temp folder (never beside the user's file).

use std::path::{Path, PathBuf};

use serde_json::Value;
use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer};
use strata_types::crs::CrsCode;

use crate::app_state::user_files::{user_look, Added, Refused, USER_PREFIX};
use crate::app_state::StrataAppState;
use crate::ref_vector::data::LoadSpec;

#[cfg(test)]
#[path = "user_geojson_tests.rs"]
mod tests;

#[derive(Default)]
struct Collected {
    points: Vec<[f64; 2]>,
    lines: Vec<Vec<[f64; 2]>>,
    polygons: Vec<Vec<Vec<[f64; 2]>>>,
}

impl Collected {
    fn is_empty(&self) -> bool {
        self.points.is_empty() && self.lines.is_empty() && self.polygons.is_empty()
    }

    fn kind_count(&self) -> usize {
        usize::from(!self.points.is_empty()) + usize::from(!self.lines.is_empty()) + usize::from(!self.polygons.is_empty())
    }
}

fn parse_crs_epsg(root: &serde_json::Map<String, Value>) -> Result<u32, Refused> {
    let Some(crs) = root.get("crs") else {
        return Ok(4326);
    };
    if crs.is_null() {
        return Ok(4326);
    }
    let name = crs
        .get("properties")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .ok_or(Refused::Unreadable)?
        .trim();
    if name.eq_ignore_ascii_case("urn:ogc:def:crs:OGC:1.3:CRS84") || name.eq_ignore_ascii_case("OGC:CRS84") {
        return Ok(4326);
    }
    if let Some(code) = name.strip_prefix("EPSG:").or_else(|| name.strip_prefix("epsg:")) {
        return code.trim().parse::<u32>().map_err(|_| Refused::Unreadable);
    }
    if let Some(rest) = name.rsplit(':').next() {
        if name.to_ascii_uppercase().contains(":EPSG:") {
            return rest.trim().parse::<u32>().map_err(|_| Refused::Unreadable);
        }
    }
    Err(Refused::Unreadable)
}

fn pos_of(val: &Value) -> Result<[f64; 2], Refused> {
    let arr = val.as_array().ok_or(Refused::Unreadable)?;
    if arr.len() < 2 {
        return Err(Refused::Unreadable);
    }
    let x = arr[0].as_f64().filter(|v| v.is_finite()).ok_or(Refused::Unreadable)?;
    let y = arr[1].as_f64().filter(|v| v.is_finite()).ok_or(Refused::Unreadable)?;
    Ok([x, y])
}

fn line_of(val: &Value, min_pts: usize) -> Result<Vec<[f64; 2]>, Refused> {
    let arr = val.as_array().ok_or(Refused::Unreadable)?;
    if arr.len() < min_pts {
        return Err(Refused::Unreadable);
    }
    arr.iter().map(pos_of).collect()
}

fn rings_of(val: &Value) -> Result<Vec<Vec<[f64; 2]>>, Refused> {
    let arr = val.as_array().ok_or(Refused::Unreadable)?;
    if arr.is_empty() {
        return Err(Refused::Unreadable);
    }
    let mut rings = Vec::with_capacity(arr.len());
    for ring_val in arr {
        let ring = line_of(ring_val, 4)?;
        let (first, last) = (ring[0], ring[ring.len() - 1]);
        if (first[0] - last[0]).abs() > 1e-9 || (first[1] - last[1]).abs() > 1e-9 {
            return Err(Refused::Unreadable);
        }
        rings.push(ring);
    }
    Ok(rings)
}

fn collect_geometry(geom: &Value, out: &mut Collected) -> Result<(), Refused> {
    if geom.is_null() {
        return Ok(());
    }
    let obj = geom.as_object().ok_or(Refused::Unreadable)?;
    let ty = obj.get("type").and_then(Value::as_str).ok_or(Refused::Unreadable)?;
    if ty == "GeometryCollection" {
        let list = obj.get("geometries").and_then(Value::as_array).ok_or(Refused::Unreadable)?;
        for item in list {
            collect_geometry(item, out)?;
        }
        return Ok(());
    }
    let coords = obj.get("coordinates").ok_or(Refused::Unreadable)?;
    match ty {
        "Point" => out.points.push(pos_of(coords)?),
        "MultiPoint" => {
            for item in coords.as_array().ok_or(Refused::Unreadable)? {
                out.points.push(pos_of(item)?);
            }
        }
        "LineString" => out.lines.push(line_of(coords, 2)?),
        "MultiLineString" => {
            for item in coords.as_array().ok_or(Refused::Unreadable)? {
                out.lines.push(line_of(item, 2)?);
            }
        }
        "Polygon" => out.polygons.push(rings_of(coords)?),
        "MultiPolygon" => {
            for item in coords.as_array().ok_or(Refused::Unreadable)? {
                out.polygons.push(rings_of(item)?);
            }
        }
        _ => return Err(Refused::Unreadable),
    }
    Ok(())
}

fn collect_root(root: &Value, out: &mut Collected) -> Result<u32, Refused> {
    let obj = root.as_object().ok_or(Refused::Unreadable)?;
    let src_epsg = parse_crs_epsg(obj)?;
    match obj.get("type").and_then(Value::as_str) {
        Some("FeatureCollection") => {
            let features = obj.get("features").and_then(Value::as_array).ok_or(Refused::Unreadable)?;
            for feat in features {
                let fobj = feat.as_object().ok_or(Refused::Unreadable)?;
                if fobj.get("type").and_then(Value::as_str) != Some("Feature") {
                    return Err(Refused::Unreadable);
                }
                if let Some(geom) = fobj.get("geometry") {
                    collect_geometry(geom, out)?;
                }
            }
        }
        Some("Feature") => {
            if let Some(geom) = obj.get("geometry") {
                collect_geometry(geom, out)?;
            }
        }
        Some(_) => collect_geometry(root, out)?,
        None => return Err(Refused::Unreadable),
    }
    Ok(src_epsg)
}

fn temp_gpkg_path(tag: &str) -> Result<PathBuf, Refused> {
    let dir = std::env::temp_dir().join("strata_user_imports");
    std::fs::create_dir_all(&dir).map_err(|_| Refused::Unreadable)?;
    Ok(dir.join(format!("{tag}_{}.gpkg", uuid::Uuid::new_v4())))
}

fn extend_bbox(bbox: &mut Option<[f64; 4]>, pt: [f64; 2]) {
    *bbox = Some(match *bbox {
        Some(b) => [b[0].min(pt[0]), b[1].min(pt[1]), b[2].max(pt[0]), b[3].max(pt[1])],
        None => [pt[0], pt[1], pt[0], pt[1]],
    });
}

fn cleanup_files(files: &[PathBuf]) {
    for f in files {
        let _ = std::fs::remove_file(f);
    }
}

struct BuiltTables {
    layers: Vec<(String, LoadSpec)>,
    total_rows: u64,
    zoom_box: Option<[f64; 4]>,
}

fn build_tables(
    collected: Collected,
    src_epsg: u32,
    work_epsg: u32,
    carry: &Transformer,
    stem: &str,
) -> Result<BuiltTables, Refused> {
    let multi = collected.kind_count() > 1;
    let columns: &[(&str, ColumnKind)] = &[];
    let mut built: Vec<(String, LoadSpec)> = Vec::new();
    let mut written: Vec<PathBuf> = Vec::new();
    let mut zoom_box: Option<[f64; 4]> = None;
    let mut total_rows = 0_u64;

    let mut push = |tag: &str, table: &str, kind: ShapeKind, suffix: &str, rows: Vec<Row>| -> Result<(), Refused> {
        let file = temp_gpkg_path(tag)?;
        let layout = TableLayout { table, epsg: work_epsg, kind, columns };
        let n = write_new_table(&file, &layout, &mut rows.into_iter()).map_err(|_| Refused::Unreadable)?;
        written.push(file.clone());
        let title = if multi { format!("{stem} {suffix}") } else { stem.to_owned() };
        built.push((title, LoadSpec { file, table: table.to_owned(), work_epsg, look: user_look(kind), label: None }));
        total_rows += n;
        Ok(())
    };

    let build_res = (|| -> Result<(), Refused> {
        if !collected.points.is_empty() {
            let pts = if src_epsg == work_epsg { collected.points } else { carry.transform_all(&collected.points).map_err(|_| Refused::Unreadable)? };
            let rows = pts
                .into_iter()
                .map(|p| {
                    extend_bbox(&mut zoom_box, p);
                    Row { shapes: Shapes::Points(vec![p]), cells: Vec::<Cell>::new() }
                })
                .collect();
            push("geojson_pt", "points", ShapeKind::Points, "(점)", rows)?;
        }
        if !collected.lines.is_empty() {
            let mut rows = Vec::with_capacity(collected.lines.len());
            for line in collected.lines {
                let pts = if src_epsg == work_epsg { line } else { carry.transform_all(&line).map_err(|_| Refused::Unreadable)? };
                pts.iter().for_each(|p| extend_bbox(&mut zoom_box, *p));
                rows.push(Row { shapes: Shapes::Lines(vec![pts]), cells: Vec::new() });
            }
            push("geojson_ln", "lines", ShapeKind::Lines, "(선)", rows)?;
        }
        if !collected.polygons.is_empty() {
            let mut rows = Vec::with_capacity(collected.polygons.len());
            for poly in collected.polygons {
                let mut rings = Vec::with_capacity(poly.len());
                for ring in poly {
                    let pts = if src_epsg == work_epsg { ring } else { carry.transform_all(&ring).map_err(|_| Refused::Unreadable)? };
                    pts.iter().for_each(|p| extend_bbox(&mut zoom_box, *p));
                    rings.push(pts);
                }
                rows.push(Row { shapes: Shapes::Polygons(vec![rings]), cells: Vec::new() });
            }
            push("geojson_pg", "polygons", ShapeKind::Polygons, "(면)", rows)?;
        }
        Ok(())
    })();

    if let Err(err) = build_res {
        cleanup_files(&written);
        return Err(err);
    }
    Ok(BuiltTables { layers: built, total_rows, zoom_box })
}

impl StrataAppState {
    pub(super) fn add_user_geojson(&mut self, path: &Path) -> Result<Added, Refused> {
        let bytes = std::fs::read(path).map_err(|_| Refused::Unreadable)?;
        let root: Value = serde_json::from_slice(&bytes).map_err(|_| Refused::Unreadable)?;
        let mut collected = Collected::default();
        let src_epsg = collect_root(&root, &mut collected)?;
        if collected.is_empty() {
            return Err(Refused::Unreadable);
        }
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let carry = Transformer::new(src_epsg, work_epsg).map_err(|_| Refused::Unreadable)?;
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let BuiltTables { layers: built, total_rows, zoom_box } = build_tables(collected, src_epsg, work_epsg, &carry, &stem)?;

        let added_layers = built.len();
        let mut first_title = String::new();
        for (base, spec) in built {
            let title = self.free_layer_title(&base, USER_PREFIX);
            self.show_user_vector_layer(&format!("{USER_PREFIX}{title}"), &title, spec);
            if first_title.is_empty() {
                first_title = title;
            }
        }
        if let Some(b) = zoom_box.filter(|b| self.sits_on_work_map(*b)) {
            self.home_map.set_view_extent(b);
        }
        let words = format!("레이어 {added_layers}개 추가 · 도형 {total_rows}개 · 화면 {}", self.work_crs.auth_id());
        Ok(Added { title: first_title, words })
    }
}
