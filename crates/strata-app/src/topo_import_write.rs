//! Synchronous SHP/DXF/GPKG record transform and Windows-safe atomic GPKG writer
//! (`target/cpp-ref/src/app/KaTopographicImportDialog.cpp:148-220, 524-610`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use strata_engine::{
    read_dxf_lines, read_shapefile, read_table, shapefile_facts, table_facts, write_new_table,
    Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout, Transformer,
};
use strata_net::topographic_catalog::{Category, Record};

use crate::ref_vector::data::{Look, PolygonFill};

pub(crate) const TOPO_KEY_PREFIX: &str = "topo:";
const CANCELED_ERR: &str = "수치지형도 추가를 취소했습니다.";

static TOPO_TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn sanitize_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-') { c } else { '_' })
        .collect();
    if s.is_empty() { "topo".to_owned() } else { s }
}

pub(crate) fn look_for_topo(category: Category, kind: ShapeKind) -> Look {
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

fn collect_transformed(
    tr: Option<&Transformer>,
    cancel: &AtomicBool,
    read_fn: impl FnOnce(&mut dyn FnMut(Row) -> bool) -> Result<(), strata_engine::EngineError>,
) -> Result<Vec<Row>, String> {
    let mut out = Vec::new();
    let mut tr_err: Option<String> = None;
    read_fn(&mut |row| {
        if cancel.load(Ordering::Acquire) {
            tr_err = Some(CANCELED_ERR.to_owned());
            return false;
        }
        match transform_shapes(row.shapes, tr) {
            Ok(Some(shapes)) => {
                out.push(Row { shapes, cells: Vec::new() });
                true
            }
            Ok(None) => true,
            Err(err) => {
                tr_err = Some(err);
                false
            }
        }
    })
    .map_err(|e| e.0)?;
    if let Some(err) = tr_err {
        return Err(err);
    }
    Ok(out)
}

/// Stable output `.gpkg` stem keyed by record identity + `src_epsg` + `work_epsg` (no row index).
pub(crate) fn topo_output_gpkg_path(
    out_dir: &Path,
    record: &Record,
    src_epsg: u32,
    work_epsg: u32,
) -> PathBuf {
    let source = Path::new(&record.source);
    let src_stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let digest = fnv1a_hex(&crate::modal_topo_rows::topo_record_key(record));
    let stem = sanitize_stem(&format!("{src_stem}_{}_{}_{}", record.layer_name, record.cad_layer, &digest[..8]));
    out_dir.join(format!("{stem}_s{src_epsg}_w{work_epsg}.gpkg"))
}

fn commit_temp_gpkg(temp_gpkg: &Path, out_gpkg: &Path, seq: u64) -> Result<PathBuf, String> {
    match std::fs::rename(temp_gpkg, out_gpkg) {
        Ok(()) => Ok(out_gpkg.to_path_buf()),
        Err(_) if out_gpkg.exists() => {
            // Target may be held open by a concurrent reader on Windows; fall back to a unique revision sibling.
            let stem = out_gpkg.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "topo".to_owned());
            let alt = out_gpkg.with_file_name(format!("{stem}_r{seq}.gpkg"));
            std::fs::rename(temp_gpkg, &alt).map_err(|e| {
                let _ = std::fs::remove_file(temp_gpkg);
                format!("수치지형도 GeoPackage 저장 실패: {e}")
            })?;
            Ok(alt)
        }
        Err(e) => {
            let _ = std::fs::remove_file(temp_gpkg);
            Err(format!("수치지형도 GeoPackage 저장 실패: {e}"))
        }
    }
}

/// Reads, transforms, and atomically writes one topographic record into `out_dir`.
pub(crate) fn load_and_write_record(
    record: &Record,
    src_epsg: u32,
    work_epsg: u32,
    out_dir: &Path,
    cancel: &AtomicBool,
) -> Result<(PathBuf, String, ShapeKind), String> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELED_ERR.to_owned());
    }
    let source = Path::new(&record.source);
    let ext = source.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let tr = if src_epsg == work_epsg {
        None
    } else {
        Some(Transformer::new(src_epsg, work_epsg).map_err(|e| e.0)?)
    };
    let (kind, rows): (ShapeKind, Vec<Row>) = match ext.as_str() {
        "shp" => {
            let enc = strata_refmap::heritage::shapefile_encoding(source);
            let facts = shapefile_facts(source, &enc).map_err(|e| e.0)?;
            let out = collect_transformed(tr.as_ref(), cancel, |cb| read_shapefile(source, &enc, &[], cb).map(|_| ()))?;
            (facts.kind, out)
        }
        "dxf" => {
            let mut out = Vec::new();
            let mut tr_err: Option<String> = None;
            let wanted = record.cad_layer.as_str();
            read_dxf_lines(source, &mut |line| {
                if cancel.load(Ordering::Acquire) {
                    tr_err = Some(CANCELED_ERR.to_owned());
                    return false;
                }
                if wanted.is_empty() || line.layer.eq_ignore_ascii_case(wanted) {
                    match transform_points(&line.points, tr.as_ref()) {
                        Ok(pts) if pts.len() >= 2 => out.push(Row { shapes: Shapes::Lines(vec![pts]), cells: Vec::new() }),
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
            let out = collect_transformed(tr.as_ref(), cancel, |cb| read_table(source, table, &[], cb).map(|_| ()))?;
            (facts.kind, out)
        }
        "ngi" => {
            return Err("NGI 형식(.ngi)은 지원하지 않습니다. 국토지리정보원에서 DXF 또는 SHP 형식으로 내려받거나 변환해 사용하세요.".to_owned());
        }
        other => return Err(format!("지원하지 않는 수치지형도 형식(.{other})입니다.")),
    };
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELED_ERR.to_owned());
    }
    if rows.is_empty() {
        return Err(format!("「{}」에서 변환할 도형을 찾지 못했습니다.", record.label_ko()));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("출력 폴더 생성 실패: {e}"))?;
    let out_gpkg = topo_output_gpkg_path(out_dir, record, src_epsg, work_epsg);
    let seq = TOPO_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_gpkg = out_dir.join(format!(".ka-topo-{}-{seq}.gpkg", std::process::id()));
    let table_name = "topo_layer";
    let cols: [(&str, ColumnKind); 1] = [("label", ColumnKind::Text)];
    let tagged_rows: Vec<Row> = rows
        .into_iter()
        .map(|mut r| {
            r.cells = vec![Cell::Text(record.label_ko().to_owned())];
            r
        })
        .collect();
    let layout = TableLayout { table: table_name, epsg: work_epsg, kind, columns: &cols };
    if let Err(e) = write_new_table(&temp_gpkg, &layout, &mut tagged_rows.into_iter()) {
        let _ = std::fs::remove_file(&temp_gpkg);
        let _ = std::fs::remove_file(temp_gpkg.with_extension("gpkg-journal"));
        return Err(e.0);
    }
    if cancel.load(Ordering::Acquire) {
        let _ = std::fs::remove_file(&temp_gpkg);
        return Err(CANCELED_ERR.to_owned());
    }
    let final_path = commit_temp_gpkg(&temp_gpkg, &out_gpkg, seq)?;
    Ok((final_path, table_name.to_owned(), kind))
}
