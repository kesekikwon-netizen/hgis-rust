//! Heritage layer reading and field resolution for nearby Excel export
//! (`target/cpp-ref/src/core/NearbyHeritageFields.cpp:17-66`, `NearbyHeritageCollect.cpp:65-79,194-229`).

use std::path::Path;

use strata_check_export::nearby_collect::{NearbyCandidate, NearbyShape};
use strata_engine::{read_table, table_facts, Cell, ColumnKind, Shapes, Transformer};
use strata_refmap::heritage::{CODE_COLUMN, DATASETS, NAME_COLUMN};

use crate::heritage_run::dataset_of_key;

pub(super) fn detect_heritage_dataset(
    layer_key: &str,
    label: &str,
) -> Option<(&'static str, &'static str)> {
    if let Some(ds) = dataset_of_key(layer_key) {
        return Some((ds.key, ds.name));
    }
    let name = label.trim();
    for ds in &DATASETS {
        if name == ds.name || name.starts_with(ds.name) {
            return Some((ds.key, ds.name));
        }
    }
    if name.contains("지정유산") || name.contains("등록문화유산") || name.contains("보호구역") {
        return Some((DATASETS[0].key, DATASETS[0].name));
    }
    None
}

fn find_text_col<'a>(columns: &'a [(String, ColumnKind)], names: &[&str]) -> Option<&'a str> {
    let text_cols = || {
        columns
            .iter()
            .filter(|(_, k)| *k == ColumnKind::Text)
            .map(|(n, _)| n.as_str())
    };
    for &want in names {
        if let Some(found) = text_cols().find(|n| *n == want) {
            return Some(found);
        }
    }
    for &want in names {
        let want_low = want.to_lowercase();
        if let Some(found) = text_cols().find(|n| n.trim().to_lowercase() == want_low) {
            return Some(found);
        }
    }
    None
}

pub(super) fn read_layer_candidates(
    dataset_key: &str,
    dataset_name: &str,
    layer_name: &str,
    file: &Path,
    table: &str,
    work_epsg: u32,
    out: &mut Vec<NearbyCandidate>,
) -> Result<(), String> {
    let facts = table_facts(file, table).map_err(|e| e.0)?;
    let layer_epsg = facts
        .epsg
        .ok_or_else(|| format!("{}: 좌표계를 알 수 없습니다.", file.display()))?;
    let tr = if layer_epsg == work_epsg {
        None
    } else {
        Some(Transformer::new(layer_epsg, work_epsg).map_err(|e| e.0)?)
    };
    let label_cands: &[&str] = match dataset_key {
        "excavation_survey_area" | "surface_survey_area" => {
            &["사업명", "국가유산명", "명칭", "유적명", NAME_COLUMN]
        }
        "alteration_standard" => &["지정종목", "국가유산명", "명칭", "유적명", NAME_COLUMN],
        "designated_heritage" => &["국가유산명", "명칭", "유적명", NAME_COLUMN],
        "buried_heritage_area" => &["유적명", "명칭", "국가유산명", NAME_COLUMN],
        "heritage_distribution_map" => &["명칭", "유적명", "국가유산명", NAME_COLUMN],
        _ => &["유적명", "국가유산명", "명칭", NAME_COLUMN],
    };
    let cols = [
        find_text_col(&facts.columns, label_cands),
        find_text_col(&facts.columns, &["유산코드", CODE_COLUMN]),
        find_text_col(&facts.columns, &["보고서명"]),
        find_text_col(&facts.columns, &["사업명"]),
        find_text_col(&facts.columns, &["소재지", "유적소재지"]),
        find_text_col(&facts.columns, &["조사기관"]),
        find_text_col(&facts.columns, &["시대"]),
        find_text_col(&facts.columns, &["유적유무"]),
        find_text_col(&facts.columns, &["허가번호", "조사허가번호"]),
    ];
    let mut query_cols: Vec<&str> = Vec::new();
    let mut slot_index: [Option<usize>; 9] = [None; 9];
    for (slot, name) in cols.iter().enumerate() {
        if let Some(col_name) = name {
            let idx = query_cols
                .iter()
                .position(|&existing| existing == *col_name)
                .unwrap_or_else(|| {
                    query_cols.push(col_name);
                    query_cols.len() - 1
                });
            slot_index[slot] = Some(idx);
        }
    }
    let mut fid = 0usize;
    let mut xf_err: Option<String> = None;
    read_table(file, table, &query_cols, &mut |row| {
        fid += 1;
        let shapes = match transform_shapes(row.shapes, tr.as_ref()) {
            Ok(s) => s,
            Err(err) => {
                xf_err = Some(err);
                return false;
            }
        };
        let cell_str = |slot: usize| -> String {
            slot_index[slot]
                .and_then(|i| row.cells.get(i))
                .and_then(|c| match c {
                    Cell::Text(s) => Some(s.trim().to_owned()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        out.push(NearbyCandidate {
            feature_id: fid,
            dataset_name: dataset_name.to_owned(),
            layer_name: layer_name.to_owned(),
            site_name: cell_str(0),
            heritage_code: cell_str(1),
            report_name: cell_str(2),
            project_name: cell_str(3),
            site_address: cell_str(4),
            institution: cell_str(5),
            era: cell_str(6),
            heritage_presence: cell_str(7),
            permit_number: cell_str(8),
            shapes,
        });
        true
    })
    .map_err(|e| e.0)?;
    if let Some(err) = xf_err {
        return Err(err);
    }
    Ok(())
}

fn transform_shapes(shapes: Shapes, tr: Option<&Transformer>) -> Result<NearbyShape, String> {
    let Some(tr) = tr else {
        return Ok(match shapes {
            Shapes::Points(p) => NearbyShape::Points(p),
            Shapes::Lines(l) => NearbyShape::Lines(l),
            Shapes::Polygons(p) => NearbyShape::Polygons(p),
        });
    };
    Ok(match shapes {
        Shapes::Points(pts) => NearbyShape::Points(tr.transform_all(&pts).map_err(|e| e.0)?),
        Shapes::Lines(lines) => {
            let mut out = Vec::with_capacity(lines.len());
            for line in lines {
                out.push(tr.transform_all(&line).map_err(|e| e.0)?);
            }
            NearbyShape::Lines(out)
        }
        Shapes::Polygons(polys) => {
            let mut out = Vec::with_capacity(polys.len());
            for poly in polys {
                let mut rings = Vec::with_capacity(poly.len());
                for ring in poly {
                    rings.push(tr.transform_all(&ring).map_err(|e| e.0)?);
                }
                out.push(rings);
            }
            NearbyShape::Polygons(out)
        }
    })
}
