//! Real SHP/DXF/GPKG topographic sheet CRS transformation and reference layer loading
//! (`target/cpp-ref/src/app/KaTopographicImportDialog.cpp:148-220, 524-610`).

use std::path::{Path, PathBuf};

use strata_engine::{
    read_dxf_lines, read_shapefile, read_table, shapefile_facts, table_facts, write_new_table,
    Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer,
};
use strata_net::topographic_catalog::{Category, Record};
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::ref_vector::data::{LoadSpec, Look, PolygonFill};

const TOPO_KEY_PREFIX: &str = "topo:";

fn sanitize_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-') { c } else { '_' })
        .collect();
    if s.is_empty() { "topo".to_owned() } else { s }
}

fn look_for_topo(category: Category, kind: ShapeKind) -> Look {
    let color = match category {
        Category::Road => [120, 95, 70, 220],
        Category::Building => [100, 100, 108, 210],
        Category::Water => [59, 130, 200, 220],
        Category::Contour => [145, 110, 75, 185],
        Category::Boundary => [130, 70, 150, 210],
        _ => [70, 72, 76, 210],
    };
    match kind {
        ShapeKind::Points => Look::Points { fill: color, stroke: color, size_mm: 1.8 },
        ShapeKind::Lines => Look::Lines { stroke: color, width_mm: 0.25 },
        ShapeKind::Polygons => Look::Polygons {
            stroke: color,
            width_mm: 0.25,
            fill: PolygonFill::None,
        },
    }
}

fn fnv1a_hex(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn transform_points(pts: &[[f64; 2]], tr: Option<&Transformer>) -> Result<Vec<[f64; 2]>, String> {
    match tr {
        None => Ok(pts.to_vec()),
        Some(t) => pts
            .iter()
            .map(|&p| t.transform(p).map_err(|e| format!("좌표 변환 실패: {}", e.0)))
            .collect(),
    }
}

fn transform_shapes(shapes: Shapes, tr: Option<&Transformer>) -> Result<Option<Shapes>, String> {
    match shapes {
        Shapes::Points(pts) => {
            let out = transform_points(&pts, tr)?;
            Ok((!out.is_empty()).then_some(Shapes::Points(out)))
        }
        Shapes::Lines(lines) => {
            let mut out = Vec::with_capacity(lines.len());
            for line in lines {
                let pts = transform_points(&line, tr)?;
                if pts.len() >= 2 {
                    out.push(pts);
                }
            }
            Ok((!out.is_empty()).then_some(Shapes::Lines(out)))
        }
        Shapes::Polygons(polys) => {
            let mut out = Vec::with_capacity(polys.len());
            for rings in polys {
                let mut new_rings = Vec::with_capacity(rings.len());
                for ring in rings {
                    let pts = transform_points(&ring, tr)?;
                    if pts.len() >= 3 {
                        new_rings.push(pts);
                    }
                }
                if !new_rings.is_empty() {
                    out.push(new_rings);
                }
            }
            Ok((!out.is_empty()).then_some(Shapes::Polygons(out)))
        }
    }
}

fn output_dir_for_topo(app: &StrataAppState) -> PathBuf {
    if let Some(survey_dir) = app.survey_path.as_deref().and_then(Path::parent) {
        survey_dir.join("지형도").join("수동추가")
    } else {
        std::env::temp_dir().join("strata-topo-import")
    }
}

fn collect_transformed(
    tr: Option<&Transformer>,
    read_fn: impl FnOnce(&mut dyn FnMut(Row) -> bool) -> Result<(), strata_engine::EngineError>,
) -> Result<Vec<Row>, String> {
    let mut out = Vec::new();
    let mut tr_err: Option<String> = None;
    read_fn(&mut |row| match transform_shapes(row.shapes, tr) {
        Ok(Some(shapes)) => {
            out.push(Row { shapes, cells: Vec::new() });
            true
        }
        Ok(None) => true,
        Err(err) => {
            tr_err = Some(err);
            false
        }
    })
    .map_err(|e| e.0)?;
    if let Some(err) = tr_err {
        return Err(err);
    }
    Ok(out)
}

fn load_and_write_record(
    record: &Record,
    src_epsg: u32,
    work_epsg: u32,
    out_dir: &Path,
    idx: usize,
) -> Result<(PathBuf, String, ShapeKind), String> {
    let source = Path::new(&record.source);
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let tr = if src_epsg == work_epsg {
        None
    } else {
        Some(Transformer::new(src_epsg, work_epsg).map_err(|e| e.0)?)
    };
    let (kind, rows): (ShapeKind, Vec<Row>) = match ext.as_str() {
        "shp" => {
            let enc = strata_refmap::heritage::shapefile_encoding(source);
            let facts = shapefile_facts(source, &enc).map_err(|e| e.0)?;
            let out = collect_transformed(tr.as_ref(), |cb| read_shapefile(source, &enc, &[], cb).map(|_| ()))?;
            (facts.kind, out)
        }
        "dxf" => {
            let mut out = Vec::new();
            let mut tr_err: Option<String> = None;
            let wanted = record.cad_layer.as_str();
            read_dxf_lines(source, &mut |line| {
                if wanted.is_empty() || line.layer.eq_ignore_ascii_case(wanted) {
                    match transform_points(&line.points, tr.as_ref()) {
                        Ok(pts) if pts.len() >= 2 => {
                            out.push(Row { shapes: Shapes::Lines(vec![pts]), cells: Vec::new() });
                        }
                        Ok(_) => {}
                        Err(err) => {
                            tr_err = Some(err);
                            return false;
                        }
                    }
                }
                true
            })
            .map_err(|e| e.0)?;
            if let Some(err) = tr_err {
                return Err(err);
            }
            (ShapeKind::Lines, out)
        }
        "gpkg" => {
            let table = record.layer_name.trim();
            if table.is_empty() {
                return Err("GeoPackage 레이어 이름이 비어 있어 불러올 수 없습니다.".to_owned());
            }
            let facts = table_facts(source, table).map_err(|e| e.0)?;
            let out = collect_transformed(tr.as_ref(), |cb| read_table(source, table, &[], cb).map(|_| ()))?;
            (facts.kind, out)
        }
        "ngi" => {
            return Err("NGI 형식(.ngi)은 지원하지 않습니다. 국토지리정보원에서 DXF 또는 SHP 형식으로 내려받거나 변환해 사용하세요.".to_owned());
        }
        other => {
            return Err(format!("지원하지 않는 수치지형도 형식(.{other})입니다."));
        }
    };
    if rows.is_empty() {
        return Err(format!("「{}」에서 변환할 도형을 찾지 못했습니다.", record.label_ko()));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("출력 폴더 생성 실패: {e}"))?;
    let src_stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let digest = fnv1a_hex(&crate::modal_topo_rows::topo_record_key(record));
    let stem = sanitize_stem(&format!("{src_stem}_{}_{}_{}", record.layer_name, record.cad_layer, &digest[..8]));
    let out_gpkg = out_dir.join(format!("{stem}_{idx}_epsg{work_epsg}.gpkg"));
    let table_name = "topo_layer";
    let cols: [(&str, ColumnKind); 1] = [("label", ColumnKind::Text)];
    let tagged_rows: Vec<Row> = rows
        .into_iter()
        .map(|mut r| {
            r.cells = vec![Cell::Text(record.label_ko().to_owned())];
            r
        })
        .collect();
    let layout = TableLayout {
        table: table_name,
        epsg: work_epsg,
        kind,
        columns: &cols,
    };
    write_new_table(&out_gpkg, &layout, &mut tagged_rows.into_iter()).map_err(|e| e.0)?;
    Ok((out_gpkg, table_name.to_owned(), kind))
}

/// Transforms and loads all checked topographic records into the current dynamic `work_crs`.
pub(crate) fn import_selected_topo_records(app: &mut StrataAppState) {
    if let Some(reason) = app.modals.topo_blocking_message() {
        app.modals.topo_status_text = reason.to_owned();
        return;
    }
    let picked = app.modals.topo_checked_rows();
    if picked.is_empty() {
        app.modals.topo_status_text = "추가할 항목에 체크하세요.".to_owned();
        return;
    }
    let work_epsg = CrsCode::from(app.work_crs).epsg_number();
    let work_auth = app.work_crs.auth_id().to_owned();
    let out_dir = output_dir_for_topo(app);
    let rows_snapshot = app.modals.cached_topo_table_rows().to_vec();

    let mut loaded = 0usize;
    let mut errors: Vec<String> = Vec::new();
    for row_idx in picked {
        let Some(record) = app.modals.topo_records.get(row_idx).cloned() else {
            continue;
        };
        let crs_idx = app.modals.topo_row_crs_idx.get(row_idx).copied().unwrap_or(0);
        let Some(src_epsg) = rows_snapshot.get(row_idx).and_then(|r| r.choice_epsg(crs_idx)) else {
            errors.push(format!("{}: 좌표계 미선택", record.label_ko()));
            continue;
        };
        match load_and_write_record(&record, src_epsg, work_epsg, &out_dir, row_idx) {
            Ok((out_gpkg, table, kind)) => {
                let title = record.label_ko().to_owned();
                let key = format!("{TOPO_KEY_PREFIX}{}", crate::modal_topo_rows::topo_record_key(&record));
                let spec = LoadSpec {
                    file: out_gpkg,
                    table,
                    work_epsg,
                    look: look_for_topo(record.category, kind),
                    label: None,
                };
                app.show_reference_vector_layer(&key, &title, spec);
                if let Some(slot) = app.modals.topo_row_already_loaded.get_mut(row_idx) {
                    *slot = true;
                }
                loaded += 1;
            }
            Err(err) => errors.push(err),
        }
    }

    app.modals.topo_imported_count = loaded;
    if loaded > 0 {
        app.modals.topo_maps_enabled = true;
        let suffix = if errors.is_empty() {
            String::new()
        } else {
            format!(" (실패 {}건)", errors.len())
        };
        app.modals.topo_status_text = format!(
            "수치지형도 레이어 {loaded}개를 작업 좌표계({work_auth})로 정합 변환하여 지도에 추가했습니다 ([이미 있음] 표시).{suffix}"
        );
        app.home_map.draw_guide_message = Some(app.modals.topo_status_text.clone());
        app.show_status_message(app.modals.topo_status_text.clone());
    } else {
        app.modals.topo_status_text = errors
            .into_iter()
            .next()
            .unwrap_or_else(|| "수치지형도를 지도에 추가하지 못했습니다.".to_owned());
    }
}

#[cfg(test)]
#[path = "topo_import_tests.rs"]
mod tests;
