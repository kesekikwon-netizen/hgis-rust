//! DXF CAD drawing ingestion (`KaCadImport.cpp`, `KaCadImportNotice.cpp:40-68`).
//!
//! Converts drawing coordinates via `strata_engine::Transformer` (fail-closed on unknown CRS) and writes
//! deterministic GeoPackages into `<survey_folder>/가져온도면/` (falling back to temp dir when no survey
//! is open). The user's original DXF file is never modified.

use std::path::{Path, PathBuf};

use strata_engine::{read_dxf_features, write_new_table, Cell, ColumnKind, DxfFeatures, Row, ShapeKind, Shapes, TableLayout, Transformer};
use strata_storage::csv_control_points::{decode_korean_text, UTF8_BOM_BYTES};
use strata_types::crs::CrsCode;

use crate::app_state::user_files::{user_look, Added, Refused, USER_PREFIX};
use crate::app_state::StrataAppState;
use crate::cad_crs_stated::text::{bbox_valid_in_korea, rank_crs_candidates, robust_bbox_from_points};
use crate::cad_crs_stated::{crs_label, stated_auth_ids};
use crate::ref_vector::data::{LabelLook, LoadSpec, Look};
use crate::ref_vector::pdf::DXF_TEXT_LABEL;

#[cfg(test)]
#[path = "user_dxf_tests.rs"]
mod tests;

/// Refusal message for legacy proprietary DWG (never bundle GPL LibreDWG).
pub(crate) const DWG_REFUSED: &str = "DWG 도면은 아직 직접 열지 못합니다. CAD 프로그램에서 DXF로 저장해 불러오세요.";
/// Subfolder under the open survey folder that caches converted contractor DXF GeoPackages.
pub(crate) const IMPORTED_DXF_DIR: &str = "가져온도면";

/// How a DXF drawing's coordinates are interpreted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DxfCrsChoice { Auto, Epsg(u32), NoCoordinates }

pub(crate) fn is_dwg(path: &Path) -> bool { path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dwg")) }

pub(crate) fn parse_epsg_auth(auth_id: &str) -> Option<u32> {
    auth_id.trim().strip_prefix("EPSG:").or_else(|| auth_id.trim().strip_prefix("epsg:"))?.trim().parse::<u32>().ok().filter(|&c| c > 0)
}

fn cache_dir(survey_path: Option<&Path>) -> Result<PathBuf, Refused> {
    let dir = crate::survey_folder::survey_folder(survey_path).map_or_else(|| std::env::temp_dir().join("strata_user_imports"), |f| f.join(IMPORTED_DXF_DIR));
    std::fs::create_dir_all(&dir).map_err(|_| Refused::Unreadable)?;
    Ok(dir)
}

fn safe_stem(raw: &str) -> String {
    let cleaned: String = raw.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c }).take(48).collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    let upper = trimmed.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9");
    if trimmed.is_empty() || reserved { "dxf".to_owned() } else { trimmed.to_owned() }
}

/// Stable 64-bit FNV-1a tag for a DXF source path so re-imports replace only layers from that exact file.
fn dxf_source_tag(path: &Path) -> String {
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for b in key.to_string_lossy().to_ascii_lowercase().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3_u64);
    }
    format!("__{hash:016x}_")
}

fn contains_mif5(bytes: &[u8]) -> bool {
    bytes.windows(4).any(|w| w[0] == b'\\' && w[1].eq_ignore_ascii_case(&b'M') && w[2] == b'+' && w[3] == b'5')
}

/// Pre-expands `\M+5xxxx` CP949 hex escapes via `encoding_rs::EUC_KR` (covers Hangul + Hanja + symbols).
fn expand_mif5_cp949(raw: &str) -> String {
    let (bytes, mut out, mut i) = (raw.as_bytes(), String::with_capacity(raw.len()), 0);
    while i < bytes.len() {
        if i + 8 <= bytes.len() && bytes[i] == b'\\' && bytes[i + 1].eq_ignore_ascii_case(&b'M') && bytes[i + 2] == b'+' && bytes[i + 3] == b'5' && bytes[i + 4..i + 8].iter().all(u8::is_ascii_hexdigit) {
            if let (Ok(b0), Ok(b1)) = (u8::from_str_radix(&raw[i + 4..i + 6], 16), u8::from_str_radix(&raw[i + 6..i + 8], 16)) {
                let dec = decode_korean_text(&[b0, b1]);
                out.push_str(if !dec.is_empty() && !dec.contains('\u{FFFD}') { &dec } else { &raw[i..i + 8] });
                i += 8; continue;
            }
        }
        if let Some(ch) = raw[i..].chars().next() { out.push(ch); i += ch.len_utf8(); } else { break; }
    }
    out
}

/// Decodes CP949 / UTF-8-BOM / `\M+5` DXFs into a temporary UTF-8 DXF before GDAL reads it.
fn read_dxf_utf8(path: &Path) -> Result<DxfFeatures, Refused> {
    let bytes = std::fs::read(path).map_err(|_| Refused::Unreadable)?;
    let (has_bom, has_mif5) = (bytes.starts_with(&UTF8_BOM_BYTES), contains_mif5(&bytes));
    if !has_bom && !has_mif5 && std::str::from_utf8(&bytes).is_ok() {
        return read_dxf_features(path).map_err(|_| Refused::Unreadable);
    }
    let decoded = decode_korean_text(&bytes);
    let text = if has_mif5 { expand_mif5_cp949(&decoded) } else { decoded };
    let tmp = cache_dir(None)?.join(format!("dxf_utf8_{}.dxf", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, text.as_bytes()).map_err(|_| Refused::Unreadable)?;
    let res = read_dxf_features(&tmp).map_err(|_| Refused::Unreadable);
    let _ = std::fs::remove_file(&tmp);
    res
}

fn extend_bbox(bbox: &mut Option<[f64; 4]>, pt: [f64; 2]) {
    *bbox = Some(match *bbox { Some(b) => [b[0].min(pt[0]), b[1].min(pt[1]), b[2].max(pt[0]), b[3].max(pt[1])], None => [pt[0], pt[1], pt[0], pt[1]] });
}

fn features_robust_bbox(f: &DxfFeatures) -> Option<[f64; 4]> {
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for l in &f.lines { pts.extend(l.points.iter().copied()); }
    for g in &f.polygons { for r in &g.rings { pts.extend(r.iter().copied()); } }
    for p in f.points.iter().filter(|p| p.text.is_none()) { pts.push(p.point); }
    if pts.is_empty() { pts.extend(f.points.iter().map(|p| p.point)); }
    robust_bbox_from_points(&pts)
}

fn scale_bbox(b: [f64; 4], k: f64) -> [f64; 4] { [b[0] * k, b[1] * k, b[2] * k, b[3] * k] }

fn resolve_crs_and_scale(path: &Path, features: &mut DxfFeatures, choice: &DxfCrsChoice, work_epsg: u32) -> Result<Option<u32>, Refused> {
    let unit_scaled = (features.unit_scale - 1.0).abs() > 1e-12;
    let inv = if unit_scaled { 1.0 / features.unit_scale } else { 1.0 };
    match choice {
        DxfCrsChoice::NoCoordinates => Ok(None),
        DxfCrsChoice::Epsg(code) => {
            if Transformer::new(*code, work_epsg).is_err() { return Err(Refused::NotYet(format!("지원하지 않는 좌표계입니다: EPSG:{code}"))); }
            if unit_scaled {
                if let Some(b) = features_robust_bbox(features) {
                    if !bbox_valid_in_korea(*code, b) && bbox_valid_in_korea(*code, scale_bbox(b, inv)) { features.scale_coords(inv); }
                }
            }
            Ok(Some(*code))
        }
        DxfCrsChoice::Auto => {
            let texts: Vec<String> = features.points.iter().filter_map(|p| p.text.clone()).collect();
            let (stated, bbox) = (stated_auth_ids(path, &texts), features_robust_bbox(features));
            let ranked = rank_crs_candidates(&stated, bbox, &[], work_epsg);
            if unit_scaled && ranked.first().is_none_or(|top| !top.in_korea) {
                let raw_ranked = rank_crs_candidates(&stated, bbox.map(|b| scale_bbox(b, inv)), &[], work_epsg);
                if let Some(top) = raw_ranked.first().filter(|top| top.in_korea) { features.scale_coords(inv); return Ok(Some(top.epsg)); }
            }
            Ok(ranked.first().filter(|top| top.stated || top.in_korea).map(|top| top.epsg))
        }
    }
}

fn carry_pts(pts: &[[f64; 2]], carry: Option<&Transformer>) -> Result<Vec<[f64; 2]>, Refused> {
    match carry { Some(t) => t.transform_all(pts).map_err(|_| Refused::Unreadable), None => Ok(pts.to_vec()) }
}

fn remove_gpkg_file(path: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut os = path.as_os_str().to_os_string();
        os.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(os));
    }
}

fn is_dxf_file_for(spec_file: &Path, tag: &str, survey_path: Option<&Path>) -> bool {
    let temp = std::env::temp_dir().join("strata_user_imports");
    let survey = crate::survey_folder::survey_folder(survey_path).map(|f| f.join(IMPORTED_DXF_DIR));
    let in_cache = spec_file.parent().is_some_and(|p| p == temp.as_path() || survey.as_deref() == Some(p));
    in_cache && spec_file.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains(tag))
}

fn remove_dxf_rows_for(app: &mut StrataAppState, tag: &str) {
    let survey = app.survey_path.as_deref();
    let keys: Vec<String> = app.left_layers.entries.iter().filter(|e| app.ref_vectors.spec_of(&e.layer_key).is_some_and(|s| is_dxf_file_for(&s.file, tag, survey))).map(|e| e.layer_key.clone()).collect();
    if !keys.is_empty() { app.remove_layers(&keys); }
}

struct StagedPart { title: String, staged: PathBuf, kind_tag: &'static str, table: &'static str, look: Look, label: Option<LabelLook> }
struct StagedTables { parts: Vec<StagedPart>, total: u64, zoom_box: Option<[f64; 4]> }

fn stage_dxf_tables(features: DxfFeatures, carry: Option<&Transformer>, work_epsg: u32, stem: &str, safe: &str, tag: &str, dir: &Path) -> Result<StagedTables, Refused> {
    let multi = usize::from(!features.lines.is_empty()) + usize::from(!features.points.is_empty()) + usize::from(!features.polygons.is_empty()) > 1;
    let (mut parts, mut zoom_box, mut total) = (Vec::new(), None, 0_u64);
    let mut stage = |kind_tag: &'static str, table: &'static str, kind: ShapeKind, suffix: &str, cols: &[(&str, ColumnKind)], label: Option<LabelLook>, rows: Vec<Row>| -> Result<(), Refused> {
        if rows.is_empty() { return Ok(()); }
        let staged = dir.join(format!(".{safe}{tag}{kind_tag}.{}.part.gpkg", uuid::Uuid::new_v4()));
        let layout = TableLayout { table, epsg: work_epsg, kind, columns: cols };
        total += write_new_table(&staged, &layout, &mut rows.into_iter()).map_err(|_| Refused::Unreadable)?;
        let title = if multi { format!("{stem} {suffix}") } else { stem.to_owned() };
        parts.push(StagedPart { title, staged, kind_tag, table, look: user_look(kind), label });
        Ok(())
    };
    let res = (|| -> Result<(), Refused> {
        let mut lrows = Vec::with_capacity(features.lines.len());
        for line in features.lines {
            if line.points.len() < 2 { continue; }
            let pts = carry_pts(&line.points, carry)?;
            pts.iter().for_each(|p| extend_bbox(&mut zoom_box, *p));
            lrows.push(Row { shapes: Shapes::Lines(vec![pts]), cells: vec![Cell::Text(line.layer), line.elevation.map_or(Cell::Null, Cell::Real)] });
        }
        stage("ln", "lines", ShapeKind::Lines, "(선)", &[("Layer", ColumnKind::Text), ("elevation", ColumnKind::Real)], None, lrows)?;
        let has_text = features.points.iter().any(|p| p.text.as_deref().is_some_and(|t| !t.trim().is_empty()));
        let mut prows = Vec::with_capacity(features.points.len());
        for pt in features.points {
            let conv = carry_pts(&[pt.point], carry)?;
            extend_bbox(&mut zoom_box, conv[0]);
            prows.push(Row { shapes: Shapes::Points(conv), cells: vec![Cell::Text(pt.layer), pt.text.map_or(Cell::Null, Cell::Text)] });
        }
        stage("pt", "points", ShapeKind::Points, "(점)", &[("Layer", ColumnKind::Text), ("text", ColumnKind::Text)], has_text.then_some(DXF_TEXT_LABEL), prows)?;
        let mut grows = Vec::with_capacity(features.polygons.len());
        for poly in features.polygons {
            let mut rings = Vec::with_capacity(poly.rings.len());
            for ring in poly.rings {
                let conv = carry_pts(&ring, carry)?;
                conv.iter().for_each(|p| extend_bbox(&mut zoom_box, *p));
                rings.push(conv);
            }
            grows.push(Row { shapes: Shapes::Polygons(vec![rings]), cells: vec![Cell::Text(poly.layer)] });
        }
        stage("pg", "polygons", ShapeKind::Polygons, "(면)", &[("Layer", ColumnKind::Text)], None, grows)
    })();
    if let Err(err) = res {
        for p in &parts { remove_gpkg_file(&p.staged); }
        return Err(err);
    }
    if parts.is_empty() { return Err(Refused::Unreadable); }
    Ok(StagedTables { parts, total, zoom_box })
}

fn commit_staged(dir: &Path, staged: &Path, safe: &str, tag: &str, kind_tag: &str) -> Result<PathBuf, Refused> {
    let target = dir.join(format!("{safe}{tag}{kind_tag}.gpkg"));
    remove_gpkg_file(&target);
    if std::fs::rename(staged, &target).is_ok() { return Ok(target); }
    for n in 1..=99_u32 {
        let alt = dir.join(format!("{safe}{tag}{kind_tag}_r{n}.gpkg"));
        if !alt.exists() && std::fs::rename(staged, &alt).is_ok() { return Ok(alt); }
    }
    remove_gpkg_file(staged);
    Err(Refused::Unreadable)
}

impl StrataAppState {
    /// Returns the preferred alignable DXF layer key for `path` (`(선)` -> `(면)` -> `(점)`).
    pub(crate) fn dxf_align_key_for(&self, path: &Path) -> Option<String> {
        let (tag, survey) = (dxf_source_tag(path), self.survey_path.as_deref());
        let mut best: Option<(u8, String)> = None;
        for entry in &self.left_layers.entries {
            let Some(spec) = self.ref_vectors.spec_of(&entry.layer_key) else { continue };
            if !is_dxf_file_for(&spec.file, &tag, survey) { continue; }
            let prio = match spec.look { Look::Lines { .. } => 0, Look::Polygons { .. } => 1, Look::Points { .. } => 2, _ => continue };
            if best.as_ref().is_none_or(|(p, _)| prio < *p) { best = Some((prio, entry.layer_key.clone())); }
        }
        best.map(|(_, k)| k)
    }

    pub(crate) fn add_user_dxf(&mut self, path: &Path, choice: DxfCrsChoice) -> Result<Added, Refused> {
        if is_dwg(path) { return Err(Refused::NotYet(DWG_REFUSED.to_owned())); }
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        if let DxfCrsChoice::Epsg(code) = choice {
            if Transformer::new(code, work_epsg).is_err() {
                return Err(Refused::NotYet(format!("지원하지 않는 좌표계입니다: EPSG:{code}")));
            }
        } else if Transformer::new(work_epsg, work_epsg).is_err() { return Err(Refused::Unreadable); }
        let mut features = read_dxf_utf8(path)?;
        if features.lines.is_empty() && features.points.is_empty() && features.polygons.is_empty() { return Err(Refused::Unreadable); }
        let chosen_epsg = resolve_crs_and_scale(path, &mut features, &choice, work_epsg)?;
        let carry = match chosen_epsg {
            Some(code) => { let t = Transformer::new(code, work_epsg).map_err(|_| Refused::NotYet(format!("지원하지 않는 좌표계입니다: EPSG:{code}")))?; (code != work_epsg).then_some(t) }
            None => None,
        };
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (safe, tag, dir) = (safe_stem(&stem), dxf_source_tag(path), cache_dir(self.survey_path.as_deref())?);
        let StagedTables { parts, total, zoom_box } = stage_dxf_tables(features, carry.as_ref(), work_epsg, &stem, &safe, &tag, &dir)?;
        remove_dxf_rows_for(self, &tag);
        let mut committed = Vec::with_capacity(parts.len());
        let mut kept_files = Vec::with_capacity(parts.len());
        for (i, part) in parts.iter().enumerate() {
            let Ok(file) = commit_staged(&dir, &part.staged, &safe, &tag, part.kind_tag) else {
                for rest in &parts[i + 1..] { remove_gpkg_file(&rest.staged); }
                return Err(Refused::Unreadable);
            };
            kept_files.push(file.clone());
            committed.push((part.title.clone(), LoadSpec { file, table: part.table.to_owned(), work_epsg, look: part.look.clone(), label: part.label }));
        }
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains(&tag) && n.ends_with(".gpkg")) && !kept_files.contains(&p) { remove_gpkg_file(&p); }
            }
        }
        let mut first_title = String::new();
        for (base, spec) in committed {
            let title = self.free_layer_title(&base, USER_PREFIX);
            let key = format!("{USER_PREFIX}{title}");
            self.show_user_vector_layer(&key, &title, spec);
            self.ref_vectors.set_raw_local(&key, chosen_epsg.is_none());
            if first_title.is_empty() { first_title = title; }
        }
        if chosen_epsg.is_some() {
            if let Some(b) = zoom_box.filter(|b| self.sits_on_work_map(*b)) { self.home_map.set_view_extent(b); }
        }
        let used = match chosen_epsg { Some(code) => { let id = format!("EPSG:{code}"); format!("{}({id})", crs_label(&id)) } None => "좌표 없음".to_owned() };
        Ok(Added { title: first_title, words: format!("도면 「{stem}」 올림 · 도형 {total}개 · {used}") })
    }
}
