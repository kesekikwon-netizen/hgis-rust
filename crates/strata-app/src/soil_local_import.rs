//! Local soil map import (SHP / GPKG) mounted as `ref_soil` (`토양도(흙토람)`).
//!
//! C++ `MainWindowRibbon.cpp:450-452` -> `MainWindow::importSoilShapefile` (`MainWindow.cpp:2643`).
//! User files are never modified; raw local SHP or non-`soil_map` GPKG inputs are validated as NAAS
//! 분포지형 (`soil_type_geo`), converted off the UI thread when picked interactively, and written into a
//! derived `토양도_흙토람.gpkg` (`soil_map` with `ka_color` and `ka_label` in EPSG:5186 via PROJ).

use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

use strata_engine::{
    list_gpkg_layers_fast, polygons_area, read_shapefile, read_table, shapefile_facts, table_facts,
    write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer,
};
use strata_refmap::geology_colour::hex;
use strata_refmap::heritage::shapefile_encoding;
use strata_refmap::soil_local::resolve_cpg_encoding;
use strata_refmap::soil_prepare::{COLOUR_COLUMN, FILE_NAME, LABEL_COLUMN, LABEL_MIN_AREA, STORED_EPSG, TABLE};
use strata_refmap::soil_request::TERRAIN_FIELD;
use strata_refmap::soil_terrain::{cell_terrain_code, label_text, pick_landform_column, terrain_colour};
use strata_types::crs::CrsCode;

use crate::app_state::{MainTab, StrataAppState};
use crate::ref_vector::map::run::soil::LocalSoilImportDone;
use crate::ref_vector::map::SOIL;

const NO_LANDFORM_COL: &str = "분포지형(soil_type_geo) 항목이 없는 파일입니다. 흙토람 분포지형 SHP·GPKG 파일을 선택하세요.";
const NO_VALID_LANDFORM_CODES: &str = "분포지형 코드(01~10, 99 또는 지형명)가 확인되지 않아 불러오지 않았습니다.";

fn extend_bbox(bbox: &mut Option<[f64; 4]>, pt: [f64; 2]) {
    *bbox = Some(match *bbox {
        Some(b) => [b[0].min(pt[0]), b[1].min(pt[1]), b[2].max(pt[0]), b[3].max(pt[1])],
        None => [pt[0], pt[1], pt[0], pt[1]],
    });
}

fn materialize_soil_gpkg(
    path: &Path,
    shapefile_encoding: Option<&str>,
    gpkg_table: Option<&str>,
    src_epsg: u32,
    terrain_col: &str,
    survey_path: Option<&Path>,
) -> Result<(PathBuf, Option<[f64; 4]>), String> {
    let checked = Transformer::new(src_epsg, STORED_EPSG)
        .map_err(|_| "토양도 파일의 좌표계를 변환할 수 없습니다.".to_owned())?;
    let carry = (src_epsg != STORED_EPSG).then_some(checked);
    let col_refs = [terrain_col];
    let mut rows: Vec<Row> = Vec::new();
    let mut valid_codes = 0usize;
    let mut bbox: Option<[f64; 4]> = None;
    let mut fail: Option<String> = None;
    let mut each = |row: Row| -> bool {
        let Shapes::Polygons(polys) = row.shapes else {
            return true;
        };
        let mut out_polys = Vec::with_capacity(polys.len());
        for rings in polys {
            let mut carried_rings = Vec::with_capacity(rings.len());
            let mut bad_exterior = false;
            for (ring_idx, ring) in rings.into_iter().enumerate() {
                let mut moved = match &carry {
                    Some(tr) => match tr.transform_all(&ring) {
                        Ok(pts) => pts,
                        Err(_) => {
                            fail = Some("토양도 좌표를 변환하지 못했습니다.".to_owned());
                            return false;
                        }
                    },
                    None => ring,
                };
                if moved.len() == 3 && moved.first() != moved.last() {
                    moved.push(moved[0]);
                }
                let invalid = moved.len() < 4 || moved.iter().flatten().any(|v| !v.is_finite());
                if invalid {
                    if ring_idx == 0 {
                        bad_exterior = true;
                        break;
                    }
                    continue;
                }
                carried_rings.push(moved);
            }
            if !bad_exterior && !carried_rings.is_empty() {
                for ring in &carried_rings {
                    for pt in ring {
                        extend_bbox(&mut bbox, *pt);
                    }
                }
                out_polys.push(carried_rings);
            }
        }
        if out_polys.is_empty() {
            return true;
        }
        let norm = cell_terrain_code(row.cells.first());
        if norm.is_some() {
            valid_codes += 1;
        }
        let code = norm.unwrap_or("");
        let label = if polygons_area(&out_polys).unwrap_or(0.0) < LABEL_MIN_AREA { "" } else { label_text(code) };
        rows.push(Row {
            shapes: Shapes::Polygons(out_polys),
            cells: vec![Cell::Text(code.to_owned()), Cell::Text(hex(terrain_colour(code))), Cell::Text(label.to_owned())],
        });
        true
    };
    let read_res = match (shapefile_encoding, gpkg_table) {
        (Some(enc), _) => read_shapefile(path, enc, &col_refs, &mut each),
        (_, Some(tbl)) => read_table(path, tbl, &col_refs, &mut each),
        _ => return Err("토양도 파일을 읽지 못했습니다.".to_owned()),
    };
    read_res.map_err(|_| "토양도 파일을 열지 못했습니다.".to_owned())?;
    if let Some(why) = fail {
        return Err(why);
    }
    if rows.is_empty() {
        return Err("토양도 파일에 표시할 면 도형이 없습니다.".to_owned());
    }
    if valid_codes == 0 {
        return Err(NO_VALID_LANDFORM_CODES.to_owned());
    }
    let survey_dir = crate::survey_folder::survey_folder(survey_path);
    let is_temp = survey_dir.is_none();
    let base = survey_dir.unwrap_or_else(|| std::env::temp_dir().join("strata_local_soil"));
    let dir = base.join(format!("ka-hgis-soil-local-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(|_| "토양도 저장 폴더를 만들지 못했습니다.".to_owned())?;
    if is_temp {
        crate::shutdown_hub::ShutdownHub::global().register_scratch_dir(dir.clone());
    }
    let out = dir.join(FILE_NAME);
    let layout = TableLayout {
        table: TABLE,
        epsg: STORED_EPSG,
        kind: ShapeKind::Polygons,
        columns: &[(TERRAIN_FIELD, ColumnKind::Text), (COLOUR_COLUMN, ColumnKind::Text), (LABEL_COLUMN, ColumnKind::Text)],
    };
    if write_new_table(&out, &layout, &mut rows.into_iter()).is_err() {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("토양도 파일을 준비하지 못했습니다.".to_owned());
    }
    Ok((out, bbox))
}

fn prepare_single_soil_file(
    path: &Path,
    work_epsg: u32,
    survey_path: Option<&Path>,
) -> Result<(PathBuf, Option<[f64; 4]>, u32), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match ext.as_str() {
        "gpkg" => {
            let mut layers = list_gpkg_layers_fast(path)
                .map_err(|_| format!("토양도 파일을 열지 못했습니다: {file_name}"))?;
            layers.retain(|l| l.kind == ShapeKind::Polygons && l.rows > 0);
            if layers.is_empty() {
                return Err("토양도 파일에 면(폴리곤) 레이어가 없습니다.".to_owned());
            }
            layers.sort_by_key(|l| (l.name != TABLE, l.name.clone()));
            let mut picked = None;
            for lyr in &layers {
                if let Ok(facts) = table_facts(path, &lyr.name) {
                    if let Some(col) = pick_landform_column(&facts.columns) {
                        picked = Some((lyr, facts, col));
                        break;
                    }
                }
            }
            let (chosen, facts, terrain_col) = picked.ok_or_else(|| NO_LANDFORM_COL.to_owned())?;
            let src_epsg = facts.epsg.ok_or_else(|| "토양도 파일의 좌표계 정보가 없어 불러올 수 없습니다.".to_owned())?;
            Transformer::new(src_epsg, work_epsg).map_err(|_| "토양도 파일의 좌표계를 변환할 수 없습니다.".to_owned())?;
            let has_color = facts.columns.iter().any(|(c, _)| c == COLOUR_COLUMN);
            let has_label = facts.columns.iter().any(|(c, _)| c == LABEL_COLUMN);
            if chosen.name == TABLE && terrain_col == TERRAIN_FIELD && has_color && has_label {
                return Ok((path.to_path_buf(), chosen.extent, src_epsg));
            }
            let (out, bbox) = materialize_soil_gpkg(path, None, Some(&chosen.name), src_epsg, &terrain_col, survey_path)?;
            Ok((out, bbox, STORED_EPSG))
        }
        "shp" => {
            let explicit_cpg = resolve_cpg_encoding(path);
            let primary = explicit_cpg.clone().unwrap_or_else(|| shapefile_encoding(path).to_owned());
            let mut candidates = vec![primary.clone()];
            if explicit_cpg.is_none() {
                candidates.push(if primary.eq_ignore_ascii_case("UTF-8") { "CP949" } else { "UTF-8" }.to_owned());
            }
            let mut last_err = NO_LANDFORM_COL.to_owned();
            for enc in candidates {
                let facts = shapefile_facts(path, &enc)
                    .map_err(|_| format!("토양도 파일을 열지 못했습니다: {file_name}"))?;
                if facts.kind != ShapeKind::Polygons {
                    return Err("토양도 파일은 면(폴리곤) 도형만 불러올 수 있습니다.".to_owned());
                }
                let src_epsg = facts.epsg.ok_or_else(|| "토양도 파일의 좌표계(.prj) 정보가 없어 불러올 수 없습니다.".to_owned())?;
                Transformer::new(src_epsg, work_epsg).map_err(|_| "토양도 파일의 좌표계를 변환할 수 없습니다.".to_owned())?;
                let Some(col) = pick_landform_column(&facts.columns) else {
                    last_err = NO_LANDFORM_COL.to_owned();
                    continue;
                };
                match materialize_soil_gpkg(path, Some(&enc), None, src_epsg, &col, survey_path) {
                    Ok((out, bbox)) => return Ok((out, bbox, STORED_EPSG)),
                    Err(e) if e == NO_VALID_LANDFORM_CODES => last_err = e,
                    Err(e) => return Err(e),
                }
            }
            Err(last_err)
        }
        _ => Err("토양도 파일은 SHP 또는 GPKG 형식만 불러올 수 있습니다.".to_owned()),
    }
}

impl StrataAppState {
    pub(crate) fn pick_local_soil_file(&mut self) {
        if cfg!(test) {
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title("토양도 파일 불러오기(SHP·GPKG)")
            .add_filter("토양도 파일", &["shp", "gpkg"])
            .add_filter("Shapefile", &["shp"])
            .add_filter("GeoPackage", &["gpkg"])
            .pick_file();
        if let Some(path) = picked {
            self.start_local_soil_file_import(path);
        }
    }

    fn start_local_soil_file_import(&mut self, path: PathBuf) {
        self.active_tab = MainTab::Map;
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let survey_path = self.survey_path.clone();
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.show_status_message(format!("토양도 파일을 불러오는 중입니다: {file_name}"));
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let result = prepare_single_soil_file(&path, work_epsg, survey_path.as_deref());
            let _ = tx.send(LocalSoilImportDone { file_name, result });
        });
        self.ref_maps.local_soil_import = Some(rx);
    }

    pub(crate) fn apply_local_soil_import(&mut self, done: LocalSoilImportDone) -> bool {
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        match done.result {
            Ok((gpkg_path, extent, extent_epsg)) => {
                let spec = self.load_spec(&SOIL, gpkg_path);
                self.show_reference_vector_layer(SOIL.key, SOIL.title, spec);
                if let Some(raw_box) = extent {
                    let work_box = if extent_epsg == work_epsg {
                        Some(raw_box)
                    } else {
                        Transformer::new(extent_epsg, work_epsg).ok().and_then(|tr| tr.transform_box(raw_box).ok())
                    };
                    if let Some(found) = work_box.filter(|b| self.sits_on_work_map(*b)) {
                        self.home_map.set_view_extent(found);
                    }
                }
                self.show_status_message(format!("토양도 파일을 불러왔습니다: {}", done.file_name));
                true
            }
            Err(why) => {
                self.show_status_message(why);
                false
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn load_local_soil_file(&mut self, path: &Path) -> bool {
        self.active_tab = MainTab::Map;
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let result = prepare_single_soil_file(path, work_epsg, self.survey_path.as_deref());
        self.apply_local_soil_import(LocalSoilImportDone { file_name, result })
    }
}
