//! 도형선택 — C++ `FeaturePick::candidates`(core/FeaturePick.cpp)와 `KaFeatureSelectTool::selectAtPoint`
//! (KaFeatureSelectPick.cpp:129-211). 열어 둔 조사 표(저장 안 한 도형 포함)를 범례 차례(위가 먼저)로 본다.
//! Shift 를 누르고 누르면 고른 도형에 더하거나 뺀다(KaFeatureSelectPick.cpp:134-143, 170-175). 아직 없는 것: 안쪽 조각(구멍)
//! 고르기, 끌어서 고르는 상자, 지적·참조 레이어.

use crate::app_state::StrataAppState;

/// 고를 레이어 하나(점·허용치와 같은 좌표계의 도형 WKT).
pub(crate) struct PickLayer {
    pub(crate) key: String,
    /// 조사 레이어인가(지적·참조가 아니면) — 조사 도형이 있으면 지적·참조는 고르지 않는다.
    pub(crate) survey: bool,
    pub(crate) polygons: bool,
    pub(crate) features: Vec<(i64, String)>,
}

/// `kFeaturePickPx`·`kClickSlopPx`.
const PICK_PX: f64 = 10.0;
const CLICK_SLOP_PX: f32 = 4.0;

type Rank = (u8, u8, f64, usize);

/// 레이어마다 (레이어, 그 좌표계의 점, 허용치)로 고른다 — 차례: 조사 먼저, 점·선 → 점을 품은 면(작은 것 먼저) →
/// 가까운 면 테두리, 그 안에서 거리·넓이, 레이어 차례(Rank). 조사 도형이 하나라도 있으면 지적·참조는 뺀다.
fn ranked_hits<'a>(layers: impl Iterator<Item = (&'a PickLayer, [f64; 2], f64)>) -> Vec<(String, i64)> {
    let mut ranked: Vec<(Rank, (String, i64))> = Vec::new();
    for (order, (layer, xy, tol)) in layers.enumerate() {
        if tol.is_nan() || tol <= 0.0 {
            continue;
        }
        let tier = u8::from(!layer.survey);
        let (qmin, qmax) = crate::app_state::feature_bbox::point_tol_bounds(xy, tol);
        for (fid, wkt) in &layer.features {
            match crate::app_state::feature_bbox::wkt_bbox(wkt) {
                crate::app_state::feature_bbox::FeatureBbox::Empty => continue,
                crate::app_state::feature_bbox::FeatureBbox::Bounds(b)
                    if !crate::app_state::feature_bbox::bbox_intersects(b, qmin, qmax) =>
                {
                    continue;
                }
                crate::app_state::feature_bbox::FeatureBbox::Bounds(_)
                | crate::app_state::feature_bbox::FeatureBbox::Unknown => {}
            }
            let Ok((contains, distance)) = strata_engine::wkt_point_relation(wkt, xy) else { continue };
            let rank = if layer.polygons && contains {
                (tier, 1, strata_engine::wkt_area(wkt).unwrap_or(0.0).abs() / (tol * tol), order)
            } else if (0.0..=tol).contains(&distance) {
                (tier, if layer.polygons { 2 } else { 0 }, distance / tol, order)
            } else {
                continue;
            };
            ranked.push((rank, (layer.key.clone(), *fid)));
        }
    }
    if ranked.iter().any(|(r, _)| r.0 == 0) {
        ranked.retain(|(r, _)| r.0 == 0);
    }
    ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    ranked.into_iter().map(|(_, hit)| hit).collect()
}

/// candidates — 모든 레이어가 점과 같은 좌표계일 때(옮긴 C++ 시험용).
#[cfg(test)]
pub(crate) fn pick_candidates(layers: &[PickLayer], xy: [f64; 2], tolerance: f64) -> Vec<(String, i64)> {
    ranked_hits(layers.iter().map(|l| (l, xy, tolerance)))
}

impl StrataAppState {
    fn pick_cadastral_ref_layer(&self, xy: [f64; 2], tol: f64, work: u32) -> Option<(PickLayer, [f64; 2], f64)> {
        use crate::app_state::parcel_clipboard::polygon_wkt;
        use crate::ref_vector::cadastral::CADASTRAL_KEY;
        use crate::ref_vector::snap::GeometrySnapshot;
        if let GeometrySnapshot::Ready(epsg, data) = self.ref_vectors.geometry_snapshot(CADASTRAL_KEY) {
            let (q, q_tol) = if epsg == work {
                (xy, tol)
            } else {
                let tr = strata_engine::Transformer::new(work, epsg).ok()?;
                let p = tr.transform(xy).ok()?;
                let edge = tr.transform([xy[0] + tol, xy[1]]).ok()?;
                (p, (edge[0] - p[0]).hypot(edge[1] - p[1]))
            };
            let ox = q[0] - data.origin[0];
            let oy = q[1] - data.origin[1];
            let mut features = Vec::new();
            for (idx, item) in data.items.iter().enumerate() {
                if ox < f64::from(item.bbox[0]) - q_tol
                    || ox > f64::from(item.bbox[2]) + q_tol
                    || oy < f64::from(item.bbox[1]) - q_tol
                    || oy > f64::from(item.bbox[3]) + q_tol
                {
                    continue;
                }
                let start = item.first_run as usize;
                let end = start.saturating_add(item.run_count as usize);
                let Some(runs) = data.runs.get(start..end) else { continue };
                let mut rings = Vec::new();
                for run in runs {
                    let rs = run.start as usize;
                    let re = rs.saturating_add(run.len as usize);
                    let Some(slice) = data.coords.get(rs..re) else { continue };
                    rings.push(slice.iter().map(|p| [data.origin[0] + f64::from(p[0]), data.origin[1] + f64::from(p[1])]).collect());
                }
                if !rings.is_empty() {
                    if let Ok(fid) = i64::try_from(idx + 1) {
                        features.push((fid, polygon_wkt(&rings)));
                    }
                }
            }
            return (!features.is_empty()).then_some((
                PickLayer { key: CADASTRAL_KEY.to_owned(), survey: false, polygons: true, features },
                q,
                q_tol,
            ));
        }
        let mut features = Vec::new();
        for (idx, parcel) in self.home_map.real_survey.cadastral_parcels.iter().enumerate() {
            let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            for p in &parcel.ring {
                b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
            }
            if xy[0] >= b[0] - tol && xy[0] <= b[2] + tol && xy[1] >= b[1] - tol && xy[1] <= b[3] + tol {
                if let Ok(fid) = i64::try_from(idx + 1) {
                    features.push((fid, polygon_wkt(std::slice::from_ref(&parcel.ring))));
                }
            }
        }
        (!features.is_empty()).then_some((
            PickLayer { key: CADASTRAL_KEY.to_owned(), survey: false, polygons: true, features },
            xy,
            tol,
        ))
    }

    /// 보이는 조사·지적 레이어를 범례 차례로, 점·허용치는 그 표의 좌표계로 옮겨(C++ toLayer.transform) 고른다.
    pub(crate) fn pick_at_work_xy(&self, xy: [f64; 2]) -> Vec<(String, i64)> {
        use crate::ref_vector::cadastral::CADASTRAL_KEY;
        let work = strata_types::crs::CrsCode::from(self.work_crs).epsg_number();
        let tol = self.home_map.viewport.meters_per_pixel * PICK_PX;
        let mut layers: Vec<(PickLayer, [f64; 2], f64)> = Vec::new();
        let mut checked_cadastral = false;
        for e in self.left_layers.entries.iter().filter(|e| self.home_map.real_survey.is_layer_visible(&e.label_ko)) {
            if let Some(t) = self.survey_tables.iter().find(|t| t.table == e.layer_key) {
                // target/cpp-ref/src/app/KaVertexEditTool.cpp:110-116: only equal known CRSs permit identity.
                let Ok(src) = u32::try_from(t.srs_id) else { continue };
                let (p, t_tol) = if src == work {
                    (xy, tol)
                } else {
                    let Ok(tr) = strata_engine::Transformer::new(work, src) else { continue };
                    let (Ok(p), Ok(edge)) = (tr.transform(xy), tr.transform([xy[0] + tol, xy[1]])) else { continue };
                    (p, (edge[0] - p[0]).hypot(edge[1] - p[1]))
                };
                let (qmin, qmax) = crate::app_state::feature_bbox::point_tol_bounds(p, t_tol);
                let features: Vec<(i64, String)> = self
                    .feature_bbox_cache
                    .candidate_indices(t, qmin, qmax)
                    .into_iter()
                    .filter_map(|i| t.layer.features.get(i))
                    .filter(|f| !f.wkt_geom.trim().is_empty())
                    .map(|f| (f.fid, f.wkt_geom.clone()))
                    .collect();
                if features.is_empty() {
                    continue;
                }
                let polygons = t.geometry_type.to_ascii_uppercase().contains("POLYGON");
                let survey = e.group != strata_types::schema::LegendGroup::Cadastral;
                layers.push((PickLayer { key: t.table.clone(), survey, polygons, features }, p, t_tol));
            } else if e.layer_key == CADASTRAL_KEY {
                checked_cadastral = true;
                if let Some(item) = self.pick_cadastral_ref_layer(xy, tol, work) {
                    layers.push(item);
                }
            }
        }
        if !checked_cadastral
            && self.home_map.real_survey.is_layer_visible("지적도 · 조사 주변 5km")
            && !self.home_map.real_survey.cadastral_parcels.is_empty()
        {
            if let Some(item) = self.pick_cadastral_ref_layer(xy, tol, work) {
                layers.push(item);
            }
        }
        ranked_hits(layers.iter().map(|(l, p, t)| (l, *p, *t)))
    }

    /// selectAtPoint — 같은 자리(4 px 안, 같은 후보)를 다시 누르면 다음 겹친 도형. 상태줄에 C++ 글. The map clicks with
    /// `select_at_with` (it knows Shift).
    #[cfg(test)]
    pub(crate) fn select_at(&mut self, xy: [f64; 2], screen: [f32; 2]) -> bool {
        self.select_at_with(xy, screen, false)
    }

    /// selectAtPoint with Shift (`add`): the shape under the pointer is added to the selection, or taken off
    /// when it is selected; no cycling (:156, :183). The words then count the shapes (:203-209).
    pub(crate) fn select_at_with(&mut self, xy: [f64; 2], screen: [f32; 2], add: bool) -> bool {
        let candidates = self.pick_at_work_xy(xy);
        if add {
            let mut all = self.all_selected();
            if let Some(hit) = candidates.first() {
                match all.iter().position(|shape| shape == hit) {
                    Some(at) => drop(all.remove(at)),
                    None => all.push(hit.clone()),
                }
            }
            self.home_map.selected_shape = all.pop();
            (self.home_map.also_selected, self.home_map.active_vertex, self.home_map.pick_cycle) = (all, None, None);
            self.sync_card_with_selection();
            let all = self.all_selected();
            match all.len() {
                0 => self.show_status_message("선택된 도형 없음"),
                1 if self.vertex_target().is_some() => self.show_status_message("수정점이 나왔습니다. 점을 끌어 옮기세요. 점 우클릭은 삭제, 선 우클릭은 추가입니다."),
                1 => {}
                2 => {
                    let (first, second) = (self.layer_label_of(&all[0].0), self.layer_label_of(&all[1].0));
                    self.show_status_message(format!("도형 2개 선택됨 ({first}, {second}) — [겹친 곳 지우기](우클릭)는 큰 도형에서 작은 도형 자리를 지우고, [폴리곤 나누기]는 겹친 자리를 새 도형으로 나눕니다."));
                }
                n => self.show_status_message(format!("도형 {n}개 선택됨")),
            }
            return !candidates.is_empty();
        }
        self.home_map.also_selected.clear();
        let pick = match &self.home_map.pick_cycle {
            Some((last, idx, pos))
                if !candidates.is_empty()
                    && *last == candidates
                    && (screen[0] - pos[0]).abs() + (screen[1] - pos[1]).abs() <= CLICK_SLOP_PX =>
            {
                (idx + 1) % candidates.len()
            }
            _ => 0,
        };
        self.home_map.selected_shape = candidates.get(pick).cloned();
        self.home_map.active_vertex = None;
        self.home_map.pick_cycle = (!candidates.is_empty()).then(|| (candidates.clone(), pick, screen));
        // canvas selectionChanged → syncFeatureCard(MainWindowFeatureCard.cpp:32).
        self.sync_card_with_selection();
        if candidates.len() == 1 && self.vertex_target().is_some() {
            // KaFeatureSelectPick.cpp:206 without its 「(Ctrl=자석)」: the magnet of a held handle is not there yet.
            self.show_status_message("수정점이 나왔습니다. 점을 끌어 옮기세요. 점 우클릭은 삭제, 선 우클릭은 추가입니다.");
        } else if candidates.is_empty() {
            self.show_status_message("선택된 도형 없음");
        } else if candidates.len() > 1 {
            self.show_status_message(format!("겹친 도형 {}/{} — 같은 자리를 다시 누르면 다음 도형을 고릅니다.", pick + 1, candidates.len()));
        }
        !candidates.is_empty()
    }
}

impl StrataAppState {
    /// The name of a layer as the legend shows it.
    pub(crate) fn layer_label_of(&self, key: &str) -> String {
        self.left_layers.entries.iter().find(|e| e.layer_key == key).map_or_else(|| key.to_owned(), |e| e.label_ko.clone())
    }
}

#[cfg(test)]
#[path = "feature_pick_tests.rs"]
mod tests;
