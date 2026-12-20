//! Geometry collection for unified map snap (`map_snap.rs`).
//! (`target/cpp-ref/src/core/LayerOps.cpp:2847-2882`).

use strata_engine::Transformer;
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::CrsCode;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;

use super::{box_overlaps, seg_bbox, Seg};

fn push_run(
    pts: &[[f64; 2]],
    closed: bool,
    bbox: [f64; 4],
    source_id: usize,
    verts: &mut Vec<[f64; 2]>,
    segs: &mut Vec<Seg>,
) -> bool {
    if pts.is_empty() {
        return false;
    }
    let mut rb = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in pts {
        rb = [rb[0].min(p[0]), rb[1].min(p[1]), rb[2].max(p[0]), rb[3].max(p[1])];
    }
    if !box_overlaps(rb, bbox) {
        return false;
    }
    for &p in pts {
        if p[0] >= bbox[0] && p[0] <= bbox[2] && p[1] >= bbox[1] && p[1] <= bbox[3] {
            verts.push(p);
        }
    }
    let implicit_close = closed && pts.len() >= 3 && pts.first() != pts.last();
    let seg_count = pts.len().saturating_sub(1) + usize::from(implicit_close);
    for (i, w) in pts.windows(2).enumerate() {
        if box_overlaps(seg_bbox(w[0], w[1]), bbox) {
            segs.push(Seg { a: w[0], b: w[1], source_id, seg_idx: i, closed, seg_count });
        }
    }
    if implicit_close {
        if let (Some(&last), Some(&first)) = (pts.last(), pts.first()) {
            if box_overlaps(seg_bbox(last, first), bbox) {
                segs.push(Seg { a: last, b: first, source_id, seg_idx: seg_count - 1, closed, seg_count });
            }
        }
    }
    true
}

fn transform_bbox_and_forward(work: u32, src: u32, bbox: [f64; 4]) -> Option<([f64; 4], Transformer)> {
    let to_src = Transformer::new(work, src).ok()?;
    let to_work = Transformer::new(src, work).ok()?;
    let corners = [[bbox[0], bbox[1]], [bbox[2], bbox[1]], [bbox[2], bbox[3]], [bbox[0], bbox[3]]];
    let moved = to_src.transform_all(&corners).ok()?;
    let mut sb = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in moved {
        sb = [sb[0].min(p[0]), sb[1].min(p[1]), sb[2].max(p[0]), sb[3].max(p[1])];
    }
    sb.iter().all(|v| v.is_finite()).then_some((sb, to_work))
}

fn part_bbox(part: &WkbGeometry) -> Option<[f64; 4]> {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let mut any = false;
    let mut add = |p: &[f64; 2]| {
        any = true;
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    };
    match part {
        WkbGeometry::Point(p) => add(p),
        WkbGeometry::LineString(l) => l.iter().for_each(&mut add),
        WkbGeometry::Polygon(rings) => rings.iter().flatten().for_each(&mut add),
    }
    any.then_some(b)
}

impl StrataAppState {
    fn active_snap_layer_key(&self) -> Option<String> {
        if self.capture_active() {
            return self.edit_layer_key.clone();
        }
        let sel = self.right_inspector.selected_layer_key.as_deref()?;
        self.left_layers
            .entries
            .iter()
            .find(|e| e.layer_key == sel || e.label_ko == sel)
            .map(|e| e.layer_key.clone())
    }

    pub(super) fn collect_snap_geometry(
        &self,
        bbox: [f64; 4],
        verts: &mut Vec<[f64; 2]>,
        segs: &mut Vec<Seg>,
        preview_rings: Option<&mut Vec<Vec<[f64; 2]>>>,
    ) {
        let mut rings_out = preview_rings;
        let work = CrsCode::from(self.work_crs).epsg_number();
        let current_only = self.home_map.cad.snap_target_current_only;
        let current_key = current_only.then(|| self.active_snap_layer_key()).flatten();
        let mut next_source = 1usize;

        for row in self
            .left_layers
            .entries
            .iter()
            .filter(|r| self.home_map.real_survey.is_layer_visible(&r.label_ko))
        {
            let has_table = self.survey_tables.iter().any(|t| t.table == row.layer_key);
            let has_ref = self.ref_vectors.has(&row.layer_key);
            let eligible = if current_only {
                current_key.as_deref() == Some(row.layer_key.as_str()) && (has_table || has_ref)
            } else {
                // C++ LayerOps::isSnapSourceLayer (LayerOps.cpp:1278-1282) & align_snap_sources.rs:86:
                // ref_vector Cadastral/SurveyData rows keep snap_enabled=false on LayerTreeEntry but are snap sources.
                row.snap_enabled
                    || (has_ref && matches!(row.group, LegendGroup::Cadastral | LegendGroup::SurveyData))
            };
            if !eligible {
                continue;
            }
            if let Some(table) = self.survey_tables.iter().find(|t| t.table == row.layer_key) {
                let Ok(Some(src)) = u32::try_from(table.srs_id).map(|s| (s > 0).then_some(s)) else { continue };
                let (src_bbox, to_work) = if src == work {
                    (bbox, None)
                } else {
                    let Some((sb, tr)) = transform_bbox_and_forward(work, src, bbox) else { continue };
                    (sb, Some(tr))
                };
                // Pre-filter features by cached per-table WKT bounding boxes before parsing WKT geometry.
                let pad = 1e-6_f64;
                let candidates = self.feature_bbox_cache.candidate_indices(
                    table,
                    [src_bbox[0] - pad, src_bbox[1] - pad],
                    [src_bbox[2] + pad, src_bbox[3] + pad],
                );
                for idx in candidates {
                    let Some(f) = table.layer.features.get(idx) else { continue };
                    let Ok(parts) = wkt_to_parts(&f.wkt_geom) else { continue };
                    for part in parts {
                        if part_bbox(&part).is_none_or(|pb| !box_overlaps(pb, src_bbox)) {
                            continue;
                        }
                        match part {
                            WkbGeometry::Point(pt) => {
                                let p = match &to_work { Some(tr) => match tr.transform(pt) { Ok(v) => v, Err(_) => continue }, None => pt };
                                if p[0] >= bbox[0] && p[0] <= bbox[2] && p[1] >= bbox[1] && p[1] <= bbox[3] {
                                    verts.push(p);
                                    if let Some(out) = rings_out.as_deref_mut() { out.push(vec![p]); }
                                }
                            }
                            WkbGeometry::LineString(line) => {
                                let pts = match &to_work { Some(tr) => match tr.transform_all(&line) { Ok(v) => v, Err(_) => continue }, None => line };
                                if push_run(&pts, false, bbox, next_source, verts, segs) {
                                    next_source += 1;
                                    if let Some(out) = rings_out.as_deref_mut() { out.push(pts); }
                                }
                            }
                            WkbGeometry::Polygon(rings) => {
                                for ring in rings {
                                    let pts = match &to_work { Some(tr) => match tr.transform_all(&ring) { Ok(v) => v, Err(_) => continue }, None => ring };
                                    if push_run(&pts, true, bbox, next_source, verts, segs) {
                                        next_source += 1;
                                        if let Some(out) = rings_out.as_deref_mut() { out.push(pts); }
                                    }
                                }
                            }
                        }
                    }
                }
            } else if has_ref {
                if let crate::ref_vector::snap::GeometrySnapshot::Ready(epsg, data) =
                    self.ref_vectors.geometry_snapshot(&row.layer_key)
                {
                    if epsg == 0 || work == 0 {
                        continue;
                    }
                    let closed = data.closed;
                    let (src_bbox, to_work) = if epsg == work {
                        (bbox, None)
                    } else {
                        let Some((sb, tr)) = transform_bbox_and_forward(work, epsg, bbox) else { continue };
                        (sb, Some(tr))
                    };
                    let runs = self.ref_vectors.runs_within(&row.layer_key, src_bbox);
                    for run in runs {
                        let pts = match &to_work {
                            Some(tr) => match tr.transform_all(&run) { Ok(v) => v, Err(_) => continue },
                            None => run,
                        };
                        if push_run(&pts, closed, bbox, next_source, verts, segs) {
                            next_source += 1;
                            if let Some(out) = rings_out.as_deref_mut() { out.push(pts); }
                        }
                    }
                }
            }
        }
        let rs = &self.home_map.real_survey;
        if (!current_only || current_key.as_deref() == Some(crate::ref_vector::cadastral::CADASTRAL_KEY))
            && rs.is_layer_visible("지적도 · 조사 주변 5km")
        {
            for p in &rs.cadastral_parcels {
                if push_run(&p.ring, true, bbox, next_source, verts, segs) {
                    next_source += 1;
                    if let Some(out) = rings_out.as_deref_mut() { out.push(p.ring.clone()); }
                }
            }
        }
        if !current_only {
            if rs.is_layer_visible("참조 지도") && rs.is_layer_visible("지정유산") {
                for h in rs.heritage_polys.iter().filter(|h| rs.is_layer_visible(&h.layer_name)) {
                    if push_run(&h.ring, true, bbox, next_source, verts, segs) {
                        next_source += 1;
                        if let Some(out) = rings_out.as_deref_mut() { out.push(h.ring.clone()); }
                    }
                }
            }
            if rs.is_layer_visible("조사구역") {
                for r in &rs.survey_rings {
                    if push_run(r, true, bbox, next_source, verts, segs) {
                        next_source += 1;
                        if let Some(out) = rings_out.as_deref_mut() { out.push(r.clone()); }
                    }
                }
            }
            if rs.is_layer_visible("시굴격자") {
                for t in &rs.trenches {
                    if push_run(&t.ring, true, bbox, next_source, verts, segs) {
                        next_source += 1;
                        if let Some(out) = rings_out.as_deref_mut() { out.push(t.ring.clone()); }
                    }
                }
            }
        }
        for item in &self.home_map.scene.polygons {
            if current_only && current_key.as_deref() != Some(item.layer_key.as_str()) {
                continue;
            }
            if let Some(row) = self
                .left_layers
                .entries
                .iter()
                .find(|e| e.layer_key == item.layer_key || e.label_ko == item.layer_key)
            {
                if !rs.is_layer_visible(&row.label_ko) || (!current_only && !row.snap_enabled) {
                    continue;
                }
            } else if !rs.is_layer_visible(&item.layer_key) {
                continue;
            }
            if push_run(&item.world_pts, true, bbox, next_source, verts, segs) {
                next_source += 1;
                if let Some(out) = rings_out.as_deref_mut() { out.push(item.world_pts.clone()); }
            }
        }
    }
}
