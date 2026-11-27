//! Cadastral parcel selection lookup & `Ctrl+C` copy (`parcel_clipboard.rs` companion).
//! (`target/cpp-ref/src/core/ParcelClipboard.cpp:65-85`, `src/app/KaParcelCopyKeys.cpp:36-50`).

use std::collections::{BTreeMap, BTreeSet};

use strata_engine::{read_table, table_facts, Cell, ColumnKind, Shapes, Transformer};
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::ref_vector::cadastral::layer::{Style as CadastralStyle, CADASTRAL_KEY};
use crate::ref_vector::snap::GeometrySnapshot;

use super::{is_reserved_column, sanitize_columns, CopiedParcel};

fn rings_bbox(rings: &[Vec<[f64; 2]>]) -> Option<[f64; 4]> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let mut any = false;
    for p in rings.iter().flatten() {
        any = true;
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    any.then_some(b)
}

fn bbox_close(a: [f64; 4], b: [f64; 4], tol: f64) -> bool {
    (a[0] - b[0]).abs() <= tol
        && (a[1] - b[1]).abs() <= tol
        && (a[2] - b[2]).abs() <= tol
        && (a[3] - b[3]).abs() <= tol
}

fn cell_to_string(cell: &Cell) -> Option<String> {
    match cell {
        Cell::Null => None,
        Cell::Text(s) => Some(s.clone()),
        Cell::Real(v) => Some(v.to_string()),
        Cell::Integer(v) => Some(v.to_string()),
    }
}

fn col_kind_str(kind: ColumnKind) -> &'static str {
    match kind {
        ColumnKind::Text => "TEXT",
        ColumnKind::Real => "REAL",
        ColumnKind::Integer => "INTEGER",
    }
}

fn lookup_gpkg_parcels(
    spec: &crate::ref_vector::data::LoadSpec,
    target_boxes_work: &[[f64; 4]],
    work_epsg: u32,
) -> (Vec<CopiedParcel>, Vec<bool>) {
    let unmatched = || (Vec::new(), vec![false; target_boxes_work.len()]);
    let Ok(facts) = table_facts(&spec.file, &spec.table) else { return unmatched() };
    let Some(src_epsg) = facts.epsg else { return unmatched() };
    let carry = if src_epsg == work_epsg {
        None
    } else {
        match Transformer::new(src_epsg, work_epsg) {
            Ok(tr) => Some(tr),
            Err(_) => return unmatched(),
        }
    };
    let cols: Vec<(String, String)> = facts
        .columns
        .iter()
        .filter(|(n, _)| !is_reserved_column(n))
        .map(|(n, k)| (n.clone(), col_kind_str(*k).to_owned()))
        .collect();
    let col_names: Vec<&str> = cols.iter().map(|(n, _)| n.as_str()).collect();
    let style = CadastralStyle::of(spec);
    let mut matched_targets = vec![false; target_boxes_work.len()];
    let mut out = Vec::new();
    let _ = read_table(&spec.file, &spec.table, &col_names, &mut |row| {
        let Shapes::Polygons(polys) = row.shapes else { return true };
        let mut hit_any = false;
        for poly in &polys {
            let Some(raw_b) = rings_bbox(poly) else { continue };
            let work_b = match &carry {
                Some(tr) => {
                    let cs = [[raw_b[0], raw_b[1]], [raw_b[2], raw_b[1]], [raw_b[2], raw_b[3]], [raw_b[0], raw_b[3]]];
                    let Ok(mv) = tr.transform_all(&cs) else { continue };
                    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
                    for p in mv {
                        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
                    }
                    b
                }
                None => raw_b,
            };
            for (idx, tb) in target_boxes_work.iter().enumerate() {
                if !matched_targets[idx] && bbox_close(work_b, *tb, 0.05) {
                    matched_targets[idx] = true;
                    hit_any = true;
                }
            }
        }
        if hit_any {
            let mut attributes = BTreeMap::new();
            for ((name, _), cell) in cols.iter().zip(row.cells.iter()) {
                if let Some(val) = cell_to_string(cell) {
                    attributes.insert(name.clone(), val);
                }
            }
            out.push(CopiedParcel {
                polygons: polys,
                crs_epsg: src_epsg,
                columns: cols.clone(),
                attributes,
                color: style.colour,
                labels: style.labels,
            });
        }
        !matched_targets.iter().all(|m| *m)
    });
    (out, matched_targets)
}

impl StrataAppState {
    /// Rings (work CRS) of a selected received/in-memory cadastral parcel (`fid` is 1-based item index).
    pub(crate) fn cadastral_parcel_rings(&self, fid: i64) -> Option<Vec<Vec<[f64; 2]>>> {
        let idx = usize::try_from(fid.checked_sub(1)?).ok()?;
        if let GeometrySnapshot::Ready(epsg, data) = self.ref_vectors.geometry_snapshot(CADASTRAL_KEY) {
            let item = data.items.get(idx)?;
            let work = CrsCode::from(self.work_crs).epsg_number();
            let tr = (epsg != work).then(|| Transformer::new(epsg, work).ok()).flatten();
            if epsg != work && tr.is_none() {
                return None;
            }
            let start = item.first_run as usize;
            let end = start.saturating_add(item.run_count as usize);
            let mut rings = Vec::new();
            for run in data.runs.get(start..end)? {
                let rs = run.start as usize;
                let re = rs.saturating_add(run.len as usize);
                let mut pts: Vec<[f64; 2]> = data
                    .coords
                    .get(rs..re)?
                    .iter()
                    .map(|p| [data.origin[0] + f64::from(p[0]), data.origin[1] + f64::from(p[1])])
                    .collect();
                if let Some(t) = &tr {
                    pts = t.transform_all(&pts).ok()?;
                }
                rings.push(pts);
            }
            return (!rings.is_empty()).then_some(rings);
        }
        let parcel = self.home_map.real_survey.cadastral_parcels.get(idx)?;
        Some(vec![parcel.ring.clone()])
    }

    /// Copy selected cadastral parcels into `parcel_clipboard` (`KaParcelCopyKeys.cpp:36-50`, `ParcelClipboard.cpp:65-85`).
    pub(crate) fn copy_selected_parcels(&mut self) -> usize {
        let selected = self.all_selected();
        let work = CrsCode::from(self.work_crs).epsg_number();
        let mut copied: Vec<CopiedParcel> = Vec::new();
        type RingSet = Vec<Vec<[f64; 2]>>;
        let mut ref_boxes: Vec<([f64; 4], RingSet)> = Vec::new();
        let mut seen_copy_fids: BTreeSet<(String, i64)> = BTreeSet::new();

        for (key, fid) in selected {
            if !self.is_cadastral_layer_key(&key) || !seen_copy_fids.insert((key.clone(), fid)) {
                continue;
            }
            if key == CADASTRAL_KEY && !self.survey_tables.iter().any(|t| t.table == key) {
                if let Some(rings) = self.cadastral_parcel_rings(fid) {
                    if self.ref_vectors.spec_of(CADASTRAL_KEY).is_some() {
                        if let Some(b) = rings_bbox(&rings) {
                            ref_boxes.push((b, rings));
                        }
                    } else if let Some(idx) = fid.checked_sub(1).and_then(|v| usize::try_from(v).ok()) {
                        if let Some(p) = self.home_map.real_survey.cadastral_parcels.get(idx) {
                            let mut attributes = BTreeMap::new();
                            if !p.jibun.is_empty() {
                                attributes.insert("JIBUN".to_owned(), p.jibun.clone());
                            }
                            copied.push(CopiedParcel {
                                polygons: vec![vec![p.ring.clone()]],
                                crs_epsg: work,
                                columns: vec![("PNU".to_owned(), "TEXT".to_owned()), ("JIBUN".to_owned(), "TEXT".to_owned())],
                                attributes,
                                color: [0, 0, 0],
                                labels: true,
                            });
                        }
                    }
                }
            } else if let Some(t) = self.survey_tables.iter().find(|t| t.table == key) {
                let Ok(Some(crs_epsg)) = u32::try_from(t.srs_id).map(|s| (s > 0).then_some(s)) else { continue };
                let Some(feat) = t.layer.features.iter().find(|f| f.fid == fid) else { continue };
                let Ok(parts) = wkt_to_parts(&feat.wkt_geom) else { continue };
                let polygons: Vec<Vec<Vec<[f64; 2]>>> = parts
                    .into_iter()
                    .filter_map(|p| if let WkbGeometry::Polygon(rings) = p { Some(rings) } else { None })
                    .collect();
                if polygons.is_empty() {
                    continue;
                }
                let style = self.home_map.real_survey.layer_styles.get(&key);
                let color = style.map_or([0, 0, 0], |s| [s.stroke[0], s.stroke[1], s.stroke[2]]);
                let label_name = self.layer_label_of(&key);
                let labels = self.home_map.real_survey.is_label_visible(&label_name);
                copied.push(CopiedParcel {
                    polygons,
                    crs_epsg,
                    columns: sanitize_columns(&t.columns),
                    attributes: feat.attributes.clone(),
                    color,
                    labels,
                });
            }
        }
        if !ref_boxes.is_empty() {
            if let Some(spec) = self.ref_vectors.spec_of(CADASTRAL_KEY) {
                let boxes: Vec<[f64; 4]> = ref_boxes.iter().map(|(b, _)| *b).collect();
                let (from_file, matched) = lookup_gpkg_parcels(spec, &boxes, work);
                copied.extend(from_file);
                let style = CadastralStyle::of(spec);
                for ((_, rings), hit) in ref_boxes.into_iter().zip(matched) {
                    if !hit {
                        copied.push(CopiedParcel {
                            polygons: vec![rings],
                            crs_epsg: work,
                            columns: vec![("PNU".to_owned(), "TEXT".to_owned()), ("JIBUN".to_owned(), "TEXT".to_owned())],
                            attributes: BTreeMap::new(),
                            color: style.colour,
                            labels: style.labels,
                        });
                    }
                }
            }
        }
        if copied.is_empty() {
            self.show_status_message("지적 필지를 도형선택으로 고른 뒤 Ctrl+C 하세요.");
            return 0;
        }
        let n = copied.len();
        self.home_map.parcel_clipboard = copied;
        self.show_status_message(format!("지적 필지 {n}개를 복사했습니다. Ctrl+V 하면 같은 자리에 붙습니다."));
        n
    }
}
