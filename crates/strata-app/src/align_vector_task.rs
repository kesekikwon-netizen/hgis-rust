//! Vector/CAD alignment worker, atomic no-clobber GPKG staging, and session state.
//! C++ `KaAlignMapTool.cpp:133-175,280-390`, `KaAlignMapToolSave.cpp:46-81`, `GeorefService.cpp:352-498`.
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use strata_engine::{read_shapefile, read_table, shapefile_facts, table_facts, write_new_table, ColumnKind, Row, Shapes, TableLayout, Transformer};
use strata_geo::align_fit::AlignAffine;
use strata_types::crs::CrsCode;

use super::super::align_source_pane::VectorView;
use super::AlignPair;
use crate::app_state::user_files::USER_PREFIX;
use crate::app_state::StrataAppState;
use crate::ref_vector::data::{LoadSpec, Look, PolygonFill};
use crate::ref_vector::snap::GeometrySnapshot;

pub(crate) const SAVE_NOTICE_KO: &str = "맞춰 두었습니다. 이 도면은 참고용이니 제출할 구역은 그리기로 직접 그리세요.";

#[derive(Debug, Clone)]
pub(crate) struct VectorOriginal {
    pub key: String,
    pub label_ko: String,
    pub spec: LoadSpec,
    pub view_epsg: u32,
    pub visible: bool,
    pub opacity: f32,
}

#[derive(Debug)]
pub(crate) enum VectorPurpose {
    Apply { save: bool },
    Save,
}

#[derive(Debug)]
pub(crate) struct VectorOutput {
    pub file: PathBuf,
    pub table: String,
    pub bbox: [f64; 4],
    pub fit: AlignAffine,
}

#[derive(Debug)]
pub(crate) struct VectorTask {
    pub receive: Receiver<Result<VectorOutput, String>>,
    pub expected_file: PathBuf,
    pub work_epsg: u32,
    pub pairs: Vec<AlignPair>,
    pub purpose: VectorPurpose,
}

impl Drop for VectorTask {
    fn drop(&mut self) {
        if let Ok(Ok(out)) = self.receive.try_recv() { remove_gpkg_files(&out.file); }
    }
}
#[derive(Debug, Default)]
pub(crate) struct VectorTaskSlot(pub Option<VectorTask>);
impl Clone for VectorTaskSlot {
    fn clone(&self) -> Self { Self(None) }
}

#[derive(Debug, Clone)]
pub(crate) struct VectorSession {
    pub original: VectorOriginal,
    pub map_epsg: u32,
    pub preview: Option<PathBuf>,
    pub saved: bool,
    pub pending_save_dir: Option<PathBuf>,
    pub task: VectorTaskSlot,
    pub view: VectorView,
    pub source_rect: Option<eframe::egui::Rect>,
    pub map_rect: Option<eframe::egui::Rect>,
    pub selected: Option<usize>,
    pub drag: Option<(bool, usize)>,
    pub snap: super::super::align_snap::Resolver,
    pub target_cursor: Option<eframe::egui::Pos2>,
}

impl VectorSession {
    pub(crate) fn capture(app: &StrataAppState, target: &str) -> Option<Self> {
        let user_vec = |r: &&crate::left_layer_panel::LayerTreeEntry| r.layer_key.starts_with(USER_PREFIX) && !r.layer_key.starts_with("user:buffer_");
        let row = app.left_layers.entries.iter().find(|r| r.layer_key == target && user_vec(r)).or_else(|| app.left_layers.entries.iter().find(|r| r.label_ko == target && user_vec(r)))?;
        let spec = app.ref_vectors.spec_of(&row.layer_key)?.clone();
        if !matches!(spec.look, Look::Points { .. } | Look::Lines { .. } | Look::Polygons { .. }) {
            return None;
        }
        let (view_epsg, ready) = match app.ref_vectors.geometry_snapshot(&row.layer_key) {
            GeometrySnapshot::Ready(epsg, data) => (epsg, Some(data)),
            _ => (spec.work_epsg, None),
        };
        let view_spec = LoadSpec { work_epsg: view_epsg, ..spec.clone() };
        let visible = app.home_map.real_survey.is_layer_visible(&row.label_ko);
        Some(Self {
            original: VectorOriginal { key: row.layer_key.clone(), label_ko: row.label_ko.clone(), spec, view_epsg, visible, opacity: row.opacity },
            map_epsg: CrsCode::from(app.work_crs).epsg_number(),
            preview: None,
            saved: false,
            pending_save_dir: None,
            task: VectorTaskSlot::default(),
            view: VectorView::new(view_spec, ready),
            source_rect: None,
            map_rect: None,
            selected: None,
            drag: None,
            snap: Default::default(),
            target_cursor: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_unit_test() -> Self {
        let spec = LoadSpec { file: PathBuf::new(), table: String::new(), work_epsg: 5187, look: Look::Lines { stroke: [0, 0, 0, 255], width_mm: 0.2 }, label: None };
        Self { original: VectorOriginal { key: "user:cad".to_owned(), label_ko: "cad".to_owned(), spec, view_epsg: 5187, visible: true, opacity: 1.0 }, map_epsg: 5187, preview: None, saved: false, pending_save_dir: None, task: VectorTaskSlot::default(), view: VectorView::empty_for_test(), source_rect: None, map_rect: None, selected: None, drag: None, snap: Default::default(), target_cursor: None }
    }
}

pub(crate) fn validate_fit(fit: AlignAffine, work_epsg: u32) -> Result<(), String> {
    if !matches!(work_epsg, 5186 | 5187) {
        return Err("좌표계가 없습니다".to_owned());
    }
    let det = fit.a * fit.e - fit.b * fit.d;
    if [fit.a, fit.b, fit.c, fit.d, fit.e, fit.f, det].iter().any(|v| !v.is_finite()) || det.abs() < 1e-18 {
        return Err("점 배치로 변환을 만들 수 없습니다".to_owned());
    }
    Ok(())
}

fn has_prj_sidecar(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { return false };
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let want = format!("{}.prj", stem.to_ascii_lowercase());
    std::fs::read_dir(dir).ok().into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().to_ascii_lowercase() == want)
}

fn sanitize_stem(raw: &str) -> String {
    let cleaned: String = raw.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c }).collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    let upper = trimmed.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9");
    if trimmed.is_empty() || reserved { "aligned".to_owned() } else { trimmed.to_owned() }
}

fn sanitize_columns(raw: &[(String, ColumnKind)]) -> Vec<(String, ColumnKind)> {
    let mut seen: HashSet<String> = ["fid", "geom"].into_iter().map(str::to_owned).collect();
    raw.iter().filter(|(name, _)| seen.insert(name.to_ascii_lowercase())).cloned().collect()
}

pub(crate) fn aligned_look(original: &Look) -> Look {
    // target/cpp-ref/src/app/KaAlignMapTool.cpp:283 — blue 0.9 mm aligned preview stroke.
    let blue = [30, 103, 198, 255];
    match original {
        Look::Points { .. } => Look::Points { fill: blue, stroke: blue, size_mm: 2.5 },
        Look::Lines { .. } => Look::Lines { stroke: blue, width_mm: 0.9 },
        Look::Polygons { .. } => Look::Polygons { stroke: blue, width_mm: 0.9, fill: PolygonFill::None },
        other => other.clone(),
    }
}

fn gpkg_sidecars(path: &Path) -> [PathBuf; 4] {
    ["", "-wal", "-shm", "-journal"].map(|s| { let mut os = path.as_os_str().to_os_string(); os.push(s); PathBuf::from(os) })
}
pub(crate) fn remove_gpkg_files(path: &Path) {
    for p in gpkg_sidecars(path) { let _ = std::fs::remove_file(p); }
}
pub(crate) fn gpkg_any_exists(path: &Path) -> bool {
    gpkg_sidecars(path).into_iter().any(|p| p.exists())
}

fn transform_pts(pts: &[[f64; 2]], carry: Option<&Transformer>, fit: AlignAffine, bbox: &mut Option<[f64; 4]>) -> Result<Vec<[f64; 2]>, String> {
    let carried = match carry {
        Some(t) => t.transform_all(pts).map_err(|e| e.0)?,
        None => pts.to_vec(),
    };
    let mut out = Vec::with_capacity(carried.len());
    for pt in carried {
        let q = fit.apply(pt);
        if !q[0].is_finite() || !q[1].is_finite() {
            return Err("도형 변환 실패".to_owned());
        }
        *bbox = Some(match *bbox {
            Some(b) => [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])],
            None => [q[0], q[1], q[0], q[1]],
        });
        out.push(q);
    }
    Ok(out)
}

pub(crate) fn write_aligned_vector_gpkg(spec: &LoadSpec, view_epsg: u32, fit: AlignAffine, work_epsg: u32, dest_dir: &Path, final_stem: Option<&str>) -> Result<VectorOutput, String> {
    validate_fit(fit, work_epsg)?;
    Transformer::new(work_epsg, work_epsg).map_err(|_| "좌표계가 없습니다".to_owned())?;
    let is_shp = spec.file.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp"));
    let encoding = is_shp.then(|| strata_refmap::heritage::shapefile_encoding(&spec.file));
    let facts = match &encoding {
        Some(enc) => shapefile_facts(&spec.file, enc),
        None => table_facts(&spec.file, &spec.table),
    }
    .map_err(|e| e.0)?;
    let src_epsg = facts.epsg.or_else(|| (is_shp && !has_prj_sidecar(&spec.file)).then_some(view_epsg)).ok_or("좌표계 정보가 없거나 지원하지 않는 파일입니다")?;
    let checked = Transformer::new(src_epsg, view_epsg).map_err(|e| e.0)?;
    let carry = (src_epsg != view_epsg).then_some(checked);

    let cols = sanitize_columns(&facts.columns);
    let col_names: Vec<&str> = cols.iter().map(|(n, _)| n.as_str()).collect();
    let (mut rows, mut bbox, mut fail) = (Vec::new(), None, None);
    let mut each = |row: Row| -> bool {
        let mapped = match row.shapes {
            Shapes::Points(pts) => transform_pts(&pts, carry.as_ref(), fit, &mut bbox).map(Shapes::Points),
            Shapes::Lines(lines) => lines.iter().map(|l| transform_pts(l, carry.as_ref(), fit, &mut bbox)).collect::<Result<Vec<_>, _>>().map(Shapes::Lines),
            Shapes::Polygons(polys) => polys.iter().map(|rings| rings.iter().map(|r| transform_pts(r, carry.as_ref(), fit, &mut bbox)).collect::<Result<Vec<_>, _>>()).collect::<Result<Vec<_>, _>>().map(Shapes::Polygons),
        };
        match mapped {
            Ok(shapes) => { rows.push(Row { shapes, cells: row.cells }); true }
            Err(why) => { fail = Some(why); false }
        }
    };
    match &encoding {
        Some(enc) => read_shapefile(&spec.file, enc, &col_names, &mut each),
        None => read_table(&spec.file, &spec.table, &col_names, &mut each),
    }
    .map_err(|e| e.0)?;
    if let Some(why) = fail {
        return Err(why);
    }
    let b = bbox.filter(|_| !rows.is_empty()).ok_or("도면에 도형이 없습니다")?;
    std::fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let staged = dest_dir.join(format!(".strata_align_stage_{}.gpkg", uuid::Uuid::new_v4()));
    let table = if spec.table.trim().is_empty() { "aligned".to_owned() } else { spec.table.clone() };
    let layout_cols: Vec<(&str, ColumnKind)> = cols.iter().map(|(n, k)| (n.as_str(), *k)).collect();
    let layout = TableLayout { table: &table, epsg: work_epsg, kind: facts.kind, columns: &layout_cols };
    let written = write_new_table(&staged, &layout, &mut rows.into_iter()).map_err(|e| { remove_gpkg_files(&staged); e.0 })?;
    if !matches!(table_facts(&staged, &table), Ok(ref f) if f.epsg == Some(work_epsg) && f.kind == facts.kind && f.rows == written) {
        remove_gpkg_files(&staged);
        return Err("맞춘 GPKG 검증에 실패했습니다".to_owned());
    }
    let dx = if b[2] - b[0] < 1e-3 { 5.0 } else { 0.0 };
    let dy = if b[3] - b[1] < 1e-3 { 5.0 } else { 0.0 };
    match install_staged(&staged, dest_dir, final_stem) {
        Ok(file) => Ok(VectorOutput { file, table, bbox: [b[0] - dx, b[1] - dy, b[2] + dx, b[3] + dy], fit }),
        Err(why) => { remove_gpkg_files(&staged); Err(why) }
    }
}

/// Atomic no-clobber installation on Windows & Unix: `hard_link` refuses to overwrite existing files,
/// falling back to `create_new(true)` copy on filesystems without hard-link support.
pub(crate) fn install_no_clobber(staged: &Path, target: &Path) -> std::io::Result<()> {
    match std::fs::hard_link(staged, target) {
        Ok(()) => { remove_gpkg_files(staged); Ok(()) }
        Err(e) if e.kind() != ErrorKind::AlreadyExists => {
            let mut dst = OpenOptions::new().write(true).create_new(true).open(target)?;
            let res = File::open(staged).and_then(|mut src| {
                std::io::copy(&mut src, &mut dst)?;
                dst.sync_all()
            });
            drop(dst);
            if let Err(err) = res {
                let _ = std::fs::remove_file(target);
                return Err(err);
            }
            remove_gpkg_files(staged);
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn install_staged(staged: &Path, dest_dir: &Path, final_stem: Option<&str>) -> Result<PathBuf, String> {
    let Some(stem) = final_stem else {
        let target = dest_dir.join(format!("preview_{}.gpkg", uuid::Uuid::new_v4()));
        install_no_clobber(staged, &target).map_err(|e| e.to_string())?;
        return Ok(target);
    };
    let safe = sanitize_stem(stem);
    for idx in 1..=10_000_u32 {
        let name = if idx == 1 { format!("{safe}_aligned.gpkg") } else { format!("{safe}_aligned_{idx}.gpkg") };
        let target = dest_dir.join(name);
        match install_no_clobber(staged, &target) {
            Ok(()) => return Ok(target),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("저장할 파일 이름을 만들지 못했습니다".to_owned())
}
