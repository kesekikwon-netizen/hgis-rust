//! Local soil map import (SHP / GPKG) mounted as `ref_soil` (`토양도(흙토람)`).
//!
//! C++ `MainWindowRibbon.cpp:450-452` -> `MainWindow::importSoilShapefile` (`MainWindow.cpp:2643`).
//! User files are never modified; raw local SHP or non-`soil_map` GPKG inputs are converted into a
//! derived `토양도_흙토람.gpkg` (`soil_map` with `ka_color` and `ka_label` in EPSG:5186 via PROJ)
//! so both `ref_vector_data::load` and `survey_map_list` round-trip cleanly.

use std::path::{Path, PathBuf};

use strata_engine::{
    list_gpkg_layers, polygons_area, read_shapefile, read_table, shapefile_facts, table_facts,
    write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer,
};
use strata_refmap::geology_colour::hex;
use strata_refmap::soil_prepare::{COLOUR_COLUMN, FILE_NAME, LABEL_COLUMN, STORED_EPSG, TABLE};
use strata_refmap::soil_request::TERRAIN_FIELD;
use strata_refmap::soil_terrain::{label_text, terrain_colour};
use strata_types::crs::CrsCode;

use crate::app_state::{MainTab, StrataAppState};
use crate::ref_vector::map::SOIL;

const LABEL_MIN_AREA_M2: f64 = 40_000.0;

fn pick_terrain_column(columns: &[(String, ColumnKind)]) -> Option<String> {
    if let Some((name, _)) = columns.iter().find(|(n, _)| n.eq_ignore_ascii_case(TERRAIN_FIELD)) {
        return Some(name.clone());
    }
    columns
        .iter()
        .find(|(n, _)| {
            let low = n.to_ascii_lowercase();
            low.contains("tpgrp")
                || low.contains("soil")
                || low.contains("sltp")
                || low.contains("topo")
                || low.contains("dist")
                || n.contains("분포")
                || n.contains("지형")
                || n.contains("토양")
        })
        .map(|(n, _)| n.clone())
}

fn cell_code(cell: Option<&Cell>) -> String {
    match cell {
        Some(Cell::Text(s)) => s.trim().to_owned(),
        Some(Cell::Integer(n)) if *n >= 0 => format!("{n:02}"),
        _ => String::new(),
    }
}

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
    terrain_col: Option<&str>,
    survey_path: Option<&Path>,
) -> Result<(PathBuf, Option<[f64; 4]>), String> {
    let checked = Transformer::new(src_epsg, STORED_EPSG)
        .map_err(|_| "토양도 파일의 좌표계를 변환할 수 없습니다.".to_owned())?;
    let carry = (src_epsg != STORED_EPSG).then_some(checked);
    let col_refs: Vec<&str> = terrain_col.into_iter().collect();
    let mut rows: Vec<Row> = Vec::new();
    let mut bbox: Option<[f64; 4]> = None;
    let mut fail: Option<String> = None;
    let mut each = |row: Row| -> bool {
        let Shapes::Polygons(polys) = row.shapes else {
            return true;
        };
        let mut out_polys = Vec::with_capacity(polys.len());
        for rings in polys {
            let mut carried_rings = Vec::with_capacity(rings.len());
            for ring in rings {
                let moved = match &carry {
                    Some(tr) => match tr.transform_all(&ring) {
                        Ok(pts) => pts,
                        Err(_) => {
                            fail = Some("토양도 좌표를 변환하지 못했습니다.".to_owned());
                            return false;
                        }
                    },
                    None => ring,
                };
                if moved.iter().flatten().any(|v| !v.is_finite()) {
                    continue;
                }
                for pt in &moved {
                    extend_bbox(&mut bbox, *pt);
                }
                if moved.len() >= 4 {
                    carried_rings.push(moved);
                }
            }
            if !carried_rings.is_empty() {
                out_polys.push(carried_rings);
            }
        }
        if out_polys.is_empty() {
            return true;
        }
        let code = cell_code(row.cells.first());
        let label = if polygons_area(&out_polys).unwrap_or(0.0) < LABEL_MIN_AREA_M2 {
            String::new()
        } else {
            label_text(&code).to_owned()
        };
        let color = hex(terrain_colour(&code));
        rows.push(Row {
            shapes: Shapes::Polygons(out_polys),
            cells: vec![Cell::Text(code), Cell::Text(color), Cell::Text(label)],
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
    let base = crate::survey_folder::survey_folder(survey_path)
        .unwrap_or_else(|| std::env::temp_dir().join("strata_local_soil"));
    let dir = base.join(format!("ka-hgis-soil-local-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(|_| "토양도 저장 폴더를 만들지 못했습니다.".to_owned())?;
    let out = dir.join(FILE_NAME);
    let layout = TableLayout {
        table: TABLE,
        epsg: STORED_EPSG,
        kind: ShapeKind::Polygons,
        columns: &[
            (TERRAIN_FIELD, ColumnKind::Text),
            (COLOUR_COLUMN, ColumnKind::Text),
            (LABEL_COLUMN, ColumnKind::Text),
        ],
    };
    if write_new_table(&out, &layout, &mut rows.into_iter()).is_err() {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("토양도 파일을 준비하지 못했습니다.".to_owned());
    }
    Ok((out, bbox))
}

impl StrataAppState {
    pub(super) fn pick_local_soil_file(&mut self) {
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
            self.load_local_soil_file(&path);
        }
    }

    pub(crate) fn load_local_soil_file(&mut self, path: &Path) -> bool {
        self.active_tab = MainTab::Map;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        let loaded: Result<(PathBuf, Option<[f64; 4]>, u32), String> = match ext.as_str() {
            "gpkg" => (|| {
                let layers = list_gpkg_layers(path).map_err(|_| format!("토양도 파일을 열지 못했습니다: {file_name}"))?;
                let chosen = layers
                    .iter()
                    .find(|l| l.name == TABLE && l.kind == ShapeKind::Polygons)
                    .or_else(|| layers.iter().find(|l| l.kind == ShapeKind::Polygons))
                    .ok_or_else(|| "토양도 파일에 면(폴리곤) 레이어가 없습니다.".to_owned())?;
                let facts = table_facts(path, &chosen.name)
                    .map_err(|_| format!("토양도 파일을 열지 못했습니다: {file_name}"))?;
                let src_epsg = facts
                    .epsg
                    .ok_or_else(|| "토양도 파일의 좌표계 정보가 없어 불러올 수 없습니다.".to_owned())?;
                Transformer::new(src_epsg, work_epsg)
                    .map_err(|_| "토양도 파일의 좌표계를 변환할 수 없습니다.".to_owned())?;
                let has_color = facts.columns.iter().any(|(c, _)| c == COLOUR_COLUMN);
                let has_label = facts.columns.iter().any(|(c, _)| c == LABEL_COLUMN);
                if chosen.name == TABLE && has_color && has_label {
                    return Ok((path.to_path_buf(), chosen.extent, src_epsg));
                }
                let terrain_col = pick_terrain_column(&facts.columns);
                let (out, bbox) = materialize_soil_gpkg(
                    path,
                    None,
                    Some(&chosen.name),
                    src_epsg,
                    terrain_col.as_deref(),
                    self.survey_path.as_deref(),
                )?;
                Ok((out, bbox, STORED_EPSG))
            })(),
            "shp" => (|| {
                let encoding = strata_refmap::heritage::shapefile_encoding(path);
                let facts = shapefile_facts(path, &encoding)
                    .map_err(|_| format!("토양도 파일을 열지 못했습니다: {file_name}"))?;
                if facts.kind != ShapeKind::Polygons {
                    return Err("토양도 파일은 면(폴리곤) 도형만 불러올 수 있습니다.".to_owned());
                }
                let src_epsg = facts
                    .epsg
                    .ok_or_else(|| "토양도 파일의 좌표계(.prj) 정보가 없어 불러올 수 없습니다.".to_owned())?;
                Transformer::new(src_epsg, work_epsg)
                    .map_err(|_| "토양도 파일의 좌표계를 변환할 수 없습니다.".to_owned())?;
                let terrain_col = pick_terrain_column(&facts.columns);
                let (out, bbox) = materialize_soil_gpkg(
                    path,
                    Some(&encoding),
                    None,
                    src_epsg,
                    terrain_col.as_deref(),
                    self.survey_path.as_deref(),
                )?;
                Ok((out, bbox, STORED_EPSG))
            })(),
            _ => Err("토양도 파일은 SHP 또는 GPKG 형식만 불러올 수 있습니다.".to_owned()),
        };

        match loaded {
            Ok((gpkg_path, extent, extent_epsg)) => {
                let spec = self.load_spec(&SOIL, gpkg_path);
                self.show_reference_vector_layer(SOIL.key, SOIL.title, spec);
                if let Some(raw_box) = extent {
                    let work_box = if extent_epsg == work_epsg {
                        Some(raw_box)
                    } else {
                        Transformer::new(extent_epsg, work_epsg)
                            .ok()
                            .and_then(|tr| tr.transform_box(raw_box).ok())
                    };
                    if let Some(found) = work_box.filter(|b| self.sits_on_work_map(*b)) {
                        self.home_map.set_view_extent(found);
                    }
                }
                self.show_status_message(format!("토양도 파일을 불러왔습니다: {file_name}"));
                true
            }
            Err(why) => {
                self.show_status_message(why);
                false
            }
        }
    }
}
