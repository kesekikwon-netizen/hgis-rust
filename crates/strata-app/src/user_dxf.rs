//! DXF CAD drawing ingestion (`KaCadImport.cpp`, `KaCadImportNotice.cpp:40-68`).
//!
//! Converts drawing coordinates from the chosen/guessed source CRS to the work CRS via
//! `strata_engine::Transformer` (never identity pass-through for an unknown CRS), or keeps raw
//! coordinates when the user explicitly selects 「좌표 없는 도면으로 보기」 (`kNoCrs`).
//! Derived GeoPackages are written under a temp folder, never beside the user's file.

use std::path::{Path, PathBuf};

use strata_engine::{read_dxf_features, write_new_table, Cell, ColumnKind, DxfFeatures, Row, ShapeKind, Shapes, TableLayout, Transformer};
use strata_storage::csv_control_points::decode_korean_text;
use strata_types::crs::CrsCode;

use crate::app_state::user_files::{user_look, Added, Refused, USER_PREFIX};
use crate::app_state::StrataAppState;
use crate::cad_crs_stated::{crs_label, stated_auth_ids};
use crate::ref_vector::data::LoadSpec;

#[cfg(test)]
#[path = "user_dxf_tests.rs"]
mod tests;

/// Refusal message for legacy proprietary DWG (never bundle GPL LibreDWG).
pub(crate) const DWG_REFUSED: &str = "DWG 도면은 아직 직접 열지 못합니다. CAD 프로그램에서 DXF로 저장해 불러오세요.";

/// How a DXF drawing's coordinates are interpreted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DxfCrsChoice {
    Auto,
    Epsg(u32),
    NoCoordinates,
}

pub(crate) fn is_dwg(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dwg"))
}

pub(crate) fn parse_epsg_auth(auth_id: &str) -> Option<u32> {
    let digits = auth_id.trim().strip_prefix("EPSG:").or_else(|| auth_id.trim().strip_prefix("epsg:"))?;
    digits.trim().parse::<u32>().ok().filter(|&c| c > 0)
}

fn temp_dir() -> Result<PathBuf, Refused> {
    let dir = std::env::temp_dir().join("strata_user_imports");
    std::fs::create_dir_all(&dir).map_err(|_| Refused::Unreadable)?;
    Ok(dir)
}

/// Stable 64-bit FNV-1a tag for a DXF source path so re-imports only replace layers from the
/// exact same drawing file, never unrelated user layers sharing a file stem.
fn dxf_source_tag(path: &Path) -> String {
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = key.to_string_lossy().to_ascii_lowercase();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for b in text.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3_u64);
    }
    format!("dxf_{hash:016x}_")
}

/// Decodes a CP949/non-UTF-8 DXF into a temporary UTF-8 DXF so GDAL reads Korean text without
/// depending on `iconv`. The user's original file is never modified.
fn read_dxf_utf8(path: &Path) -> Result<DxfFeatures, Refused> {
    let bytes = std::fs::read(path).map_err(|_| Refused::Unreadable)?;
    if std::str::from_utf8(&bytes).is_ok() {
        return read_dxf_features(path).map_err(|_| Refused::Unreadable);
    }
    let decoded = decode_korean_text(&bytes);
    let tmp = temp_dir()?.join(format!("dxf_utf8_{}.dxf", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, decoded.as_bytes()).map_err(|_| Refused::Unreadable)?;
    let res = read_dxf_features(&tmp).map_err(|_| Refused::Unreadable);
    let _ = std::fs::remove_file(&tmp);
    res
}

fn extend_bbox(bbox: &mut Option<[f64; 4]>, pt: [f64; 2]) {
    *bbox = Some(match *bbox {
        Some(b) => [b[0].min(pt[0]), b[1].min(pt[1]), b[2].max(pt[0]), b[3].max(pt[1])],
        None => [pt[0], pt[1], pt[0], pt[1]],
    });
}

fn carry_pts(pts: &[[f64; 2]], carry: Option<&Transformer>) -> Result<Vec<[f64; 2]>, Refused> {
    match carry {
        Some(t) => t.transform_all(pts).map_err(|_| Refused::Unreadable),
        None => Ok(pts.to_vec()),
    }
}

fn cleanup_files(files: &[PathBuf]) {
    for f in files {
        let _ = std::fs::remove_file(f);
    }
}

fn is_dxf_file_for(spec_file: &Path, tag: &str) -> bool {
    let dir = std::env::temp_dir().join("strata_user_imports");
    spec_file.parent() == Some(dir.as_path())
        && spec_file.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(tag))
}

fn remove_dxf_rows_for(app: &mut StrataAppState, tag: &str) {
    let keys: Vec<String> = app
        .left_layers
        .entries
        .iter()
        .filter(|e| app.ref_vectors.spec_of(&e.layer_key).is_some_and(|spec| is_dxf_file_for(&spec.file, tag)))
        .map(|e| e.layer_key.clone())
        .collect();
    if !keys.is_empty() {
        app.remove_layers(&keys);
    }
}

struct BuiltTables {
    layers: Vec<(String, LoadSpec)>,
    total: u64,
    zoom_box: Option<[f64; 4]>,
}

fn build_dxf_tables(
    features: DxfFeatures,
    carry: Option<&Transformer>,
    work_epsg: u32,
    stem: &str,
    tag: &str,
) -> Result<BuiltTables, Refused> {
    let dir = temp_dir()?;
    let multi = usize::from(!features.lines.is_empty()) + usize::from(!features.points.is_empty()) + usize::from(!features.polygons.is_empty()) > 1;
    let mut built: Vec<(String, LoadSpec)> = Vec::new();
    let mut written: Vec<PathBuf> = Vec::new();
    let mut zoom_box: Option<[f64; 4]> = None;
    let mut total = 0_u64;

    let build_res = (|| -> Result<(), Refused> {
        if !features.lines.is_empty() {
            let mut rows = Vec::with_capacity(features.lines.len());
            for line in features.lines {
                if line.points.len() < 2 {
                    continue;
                }
                let pts = carry_pts(&line.points, carry)?;
                pts.iter().for_each(|p| extend_bbox(&mut zoom_box, *p));
                let elev = line.elevation.map_or(Cell::Null, Cell::Real);
                rows.push(Row { shapes: Shapes::Lines(vec![pts]), cells: vec![Cell::Text(line.layer), elev] });
            }
            if !rows.is_empty() {
                let file = dir.join(format!("{tag}ln_{}.gpkg", uuid::Uuid::new_v4()));
                let cols = [("Layer", ColumnKind::Text), ("elevation", ColumnKind::Real)];
                let layout = TableLayout { table: "lines", epsg: work_epsg, kind: ShapeKind::Lines, columns: &cols };
                total += write_new_table(&file, &layout, &mut rows.into_iter()).map_err(|_| Refused::Unreadable)?;
                written.push(file.clone());
                let title = if multi { format!("{stem} (선)") } else { stem.to_owned() };
                built.push((title, LoadSpec { file, table: "lines".to_owned(), work_epsg, look: user_look(ShapeKind::Lines), label: None }));
            }
        }
        if !features.points.is_empty() {
            let mut rows = Vec::with_capacity(features.points.len());
            for pt in features.points {
                let conv = carry_pts(&[pt.point], carry)?;
                extend_bbox(&mut zoom_box, conv[0]);
                let text = pt.text.map_or(Cell::Null, Cell::Text);
                rows.push(Row { shapes: Shapes::Points(conv), cells: vec![Cell::Text(pt.layer), text] });
            }
            let file = dir.join(format!("{tag}pt_{}.gpkg", uuid::Uuid::new_v4()));
            let cols = [("Layer", ColumnKind::Text), ("text", ColumnKind::Text)];
            let layout = TableLayout { table: "points", epsg: work_epsg, kind: ShapeKind::Points, columns: &cols };
            total += write_new_table(&file, &layout, &mut rows.into_iter()).map_err(|_| Refused::Unreadable)?;
            written.push(file.clone());
            let title = if multi { format!("{stem} (점)") } else { stem.to_owned() };
            built.push((title, LoadSpec { file, table: "points".to_owned(), work_epsg, look: user_look(ShapeKind::Points), label: None }));
        }
        if !features.polygons.is_empty() {
            let mut rows = Vec::with_capacity(features.polygons.len());
            for poly in features.polygons {
                let mut rings = Vec::with_capacity(poly.rings.len());
                for ring in poly.rings {
                    let conv = carry_pts(&ring, carry)?;
                    conv.iter().for_each(|p| extend_bbox(&mut zoom_box, *p));
                    rings.push(conv);
                }
                rows.push(Row { shapes: Shapes::Polygons(vec![rings]), cells: vec![Cell::Text(poly.layer)] });
            }
            let file = dir.join(format!("{tag}pg_{}.gpkg", uuid::Uuid::new_v4()));
            let cols = [("Layer", ColumnKind::Text)];
            let layout = TableLayout { table: "polygons", epsg: work_epsg, kind: ShapeKind::Polygons, columns: &cols };
            total += write_new_table(&file, &layout, &mut rows.into_iter()).map_err(|_| Refused::Unreadable)?;
            written.push(file.clone());
            let title = if multi { format!("{stem} (면)") } else { stem.to_owned() };
            built.push((title, LoadSpec { file, table: "polygons".to_owned(), work_epsg, look: user_look(ShapeKind::Polygons), label: None }));
        }
        Ok(())
    })();

    if let Err(err) = build_res {
        cleanup_files(&written);
        return Err(err);
    }
    if built.is_empty() {
        return Err(Refused::Unreadable);
    }
    Ok(BuiltTables { layers: built, total, zoom_box })
}

impl StrataAppState {
    pub(crate) fn has_dxf_layer_for(&self, path: &Path) -> bool {
        let tag = dxf_source_tag(path);
        self.left_layers
            .entries
            .iter()
            .any(|e| self.ref_vectors.spec_of(&e.layer_key).is_some_and(|spec| is_dxf_file_for(&spec.file, &tag)))
    }

    pub(crate) fn add_user_dxf(&mut self, path: &Path, choice: DxfCrsChoice) -> Result<Added, Refused> {
        if is_dwg(path) {
            return Err(Refused::NotYet(DWG_REFUSED.to_owned()));
        }
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let src_epsg = match choice {
            DxfCrsChoice::NoCoordinates => None,
            DxfCrsChoice::Epsg(code) => Some(code),
            DxfCrsChoice::Auto => Some(work_epsg),
        };
        // Validate CRS before reading heavy geometry; unknown CRS is always an error.
        if let Some(code) = src_epsg {
            if Transformer::new(code, work_epsg).is_err() {
                return Err(Refused::NotYet(format!("지원하지 않는 좌표계입니다: EPSG:{code}")));
            }
        } else if Transformer::new(work_epsg, work_epsg).is_err() {
            return Err(Refused::Unreadable);
        }
        let features = read_dxf_utf8(path)?;
        if features.lines.is_empty() && features.points.is_empty() && features.polygons.is_empty() {
            return Err(Refused::Unreadable);
        }
        let chosen_epsg = match choice {
            DxfCrsChoice::NoCoordinates => None,
            DxfCrsChoice::Epsg(code) => Some(code),
            DxfCrsChoice::Auto => {
                let texts: Vec<String> = features.points.iter().filter_map(|p| p.text.clone()).collect();
                let guessed = stated_auth_ids(path, &texts).into_iter().find_map(|id| parse_epsg_auth(&id));
                Some(guessed.unwrap_or(work_epsg))
            }
        };
        let carry = match chosen_epsg {
            Some(code) => {
                let t = Transformer::new(code, work_epsg).map_err(|_| Refused::NotYet(format!("지원하지 않는 좌표계입니다: EPSG:{code}")))?;
                (code != work_epsg).then_some(t)
            }
            None => None,
        };

        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let tag = dxf_source_tag(path);
        let BuiltTables { layers: built, total, zoom_box } = build_dxf_tables(features, carry.as_ref(), work_epsg, &stem, &tag)?;

        // Replace only prior DXF layers loaded from this exact source path.
        remove_dxf_rows_for(self, &tag);
        let mut first_title = String::new();
        for (base, spec) in built {
            let title = self.free_layer_title(&base, USER_PREFIX);
            let key = format!("{USER_PREFIX}{title}");
            self.show_user_vector_layer(&key, &title, spec);
            self.ref_vectors.set_raw_local(&key, chosen_epsg.is_none());
            if first_title.is_empty() {
                first_title = title;
            }
        }
        if chosen_epsg.is_some() {
            if let Some(b) = zoom_box.filter(|b| self.sits_on_work_map(*b)) {
                self.home_map.set_view_extent(b);
            }
        }
        // `KaCadImport.cpp:237-240`.
        let used = match chosen_epsg {
            Some(code) => {
                let id = format!("EPSG:{code}");
                format!("{}({id})", crs_label(&id))
            }
            None => "좌표 없음".to_owned(),
        };
        let words = format!("도면 「{stem}」 올림 · 도형 {total}개 · {used}");
        Ok(Added { title: first_title, words })
    }
}
