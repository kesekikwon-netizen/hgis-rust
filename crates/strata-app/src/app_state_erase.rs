//! 「겹친 곳 지우기」 — a shape drawn on top cuts its place out of the shape under it and is removed itself
//! (C++ `MainWindow::eraseOverlapWithShape` · `runErasePlan`, MainWindowErase.cpp:23-118; the plan and its
//! hints, `PolygonErase::plan` · `apply`, core/PolygonErase.cpp:162-345). Supports both single-shape selection
//! and Shift multi-selection of 2+ shapes (the largest shape is the target; overlapping smaller shapes cut it).

use std::collections::BTreeMap;

use strata_geo::polygon_erase::{erased, overlap_with_area, Rings};
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::survey_gpkg_read::SurveyFileTable;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::schema::LegendGroup;

use crate::app_state::StrataAppState;
use crate::app_state_layer_remove::UndoStep;
use crate::checklist_state_geometry::{moved, parts_wkt};

type ShapeId = (String, i64);

/// What one layer gets in the one step (`LayerEdit`).
#[derive(Default)]
struct LayerEdit {
    changes: Vec<(i64, String)>,
    additions: Vec<(String, BTreeMap<String, String>)>,
    deletions: Vec<i64>,
}

fn polygons(wkt: &str) -> Option<Vec<Rings>> {
    let parts = wkt_to_parts(wkt).ok()?;
    let rings: Vec<Rings> = parts
        .into_iter()
        .filter_map(|part| if let WkbGeometry::Polygon(rings) = part { Some(rings) } else { None })
        .collect();
    (!rings.is_empty()).then_some(rings)
}

fn area_of(wkt: &str) -> f64 {
    strata_engine::wkt_area(wkt).map_or(0.0, f64::abs)
}

impl StrataAppState {
    fn table(&self, key: &str) -> Option<&SurveyFileTable> {
        self.survey_tables.iter().find(|t| t.table == key)
    }

    /// `PolygonErase::editable`: a polygon layer of the survey's own data that can be changed.
    fn erasable(&self, key: &str) -> bool {
        let polygons = self.table(key).is_some_and(|t| t.geometry_type.to_ascii_uppercase().contains("POLYGON"));
        polygons && self.left_layers.entries.iter().any(|e| e.layer_key == key && e.group == LegendGroup::SurveyData && !e.read_only)
    }

    fn shape_polygons(&self, (key, fid): &ShapeId) -> Option<Vec<Rings>> {
        polygons(&self.table(key)?.layer.features.iter().find(|f| f.fid == *fid)?.wkt_geom)
    }

    fn shape_area(&self, (key, fid): &ShapeId) -> f64 {
        self.table(key)
            .and_then(|t| t.layer.features.iter().find(|f| f.fid == *fid))
            .map_or(0.0, |f| area_of(&f.wkt_geom))
    }

    /// The cutter as the layer `to` holds its shapes (`moved`): carried into that layer's CRS (Fail-Closed).
    fn carried(&self, cutter: &[Rings], from: &str, to: &str) -> Option<Vec<Rings>> {
        let (from, to) = (self.table(from)?.srs_id, self.table(to)?.srs_id);
        if from <= 0 || to <= 0 {
            return None;
        }
        if from == to {
            return Some(cutter.to_vec());
        }
        let carry = strata_engine::Transformer::new(u32::try_from(from).ok()?, u32::try_from(to).ok()?).ok()?;
        let parts: Vec<WkbGeometry> = cutter.iter().cloned().map(WkbGeometry::Polygon).collect();
        Some(
            moved(&parts, &carry)?
                .into_iter()
                .filter_map(|part| if let WkbGeometry::Polygon(rings) = part { Some(rings) } else { None })
                .collect(),
        )
    }

    /// The shapes of a layer under the cutter, each with whether something of it remains (`shapesUnder`).
    fn shapes_under(&self, key: &str, cutter: &[Rings], skip: Option<i64>) -> Vec<(ShapeId, bool)> {
        let Some(table) = self.table(key) else { return Vec::new() };
        let under = table
            .layer
            .features
            .iter()
            .filter(|f| Some(f.fid) != skip)
            .filter_map(|f| Some((f.fid, polygons(&f.wkt_geom)?)));
        under
            .filter(|(_, shape)| overlap_with_area(shape, cutter))
            .map(|(fid, shape)| ((key.to_owned(), fid), !erased(&shape, cutter).is_empty()))
            .collect()
    }

    /// `PolygonErase::plan` (`PolygonErase.cpp:162-260`): returns `(cutters, targets)` or a Korean hint.
    pub(crate) fn erase_plan(&self, selected: &[ShapeId]) -> Result<(Vec<ShapeId>, Vec<ShapeId>), String> {
        let mut picked: Vec<(ShapeId, Vec<Rings>)> = Vec::new();
        for id in selected {
            if !self.erasable(&id.0) {
                continue;
            }
            if let Some(shape) = self.shape_polygons(id) {
                picked.push((id.clone(), shape));
            }
        }
        if picked.is_empty() {
            return Err(if selected.is_empty() {
                "위에 그린 도형을 [도형선택]으로 고른 뒤 누르세요.".to_owned()
            } else {
                "고른 도형으로는 지울 수 없습니다. 조사 데이터의 면 도형을 고르세요.".to_owned()
            });
        }
        if picked.len() == 1 {
            let (cutter, shape) = &picked[0];
            let mut under = self.shapes_under(&cutter.0, shape, Some(cutter.1));
            if under.is_empty() {
                let shown = self.left_layers.entries.iter().filter(|e| {
                    e.layer_key != cutter.0 && self.home_map.real_survey.is_layer_visible(&e.label_ko)
                });
                for layer in shown.filter(|e| self.erasable(&e.layer_key)) {
                    if let Some(there) = self.carried(shape, &cutter.0, &layer.layer_key) {
                        under.extend(self.shapes_under(&layer.layer_key, &there, None));
                    }
                }
                let remaining = under.iter().filter(|(_, remains)| *remains).count();
                if remaining > 1 {
                    return Err(format!(
                        "아래에 겹친 도형이 {remaining}개입니다. Shift를 누른 채 지울 도형도 함께 고른 뒤 다시 누르세요."
                    ));
                }
            }
            let targets: Vec<ShapeId> = under.iter().filter(|(_, remains)| *remains).map(|(id, _)| id.clone()).collect();
            return match (targets.is_empty(), under.is_empty()) {
                (false, _) => Ok((vec![cutter.clone()], targets)),
                (true, false) => Err("고른 도형이 아래 도형을 모두 덮고 있어 남는 부분이 없습니다. 위에 그린 작은 도형을 고르세요.".to_owned()),
                (true, true) => Err("고른 도형 아래에 겹친 면이 없습니다.".to_owned()),
            };
        }

        // Two or more shapes selected (`PolygonErase.cpp:226-260`): largest area is target, smaller overlapping ones cut it.
        let mut big = 0usize;
        let mut big_area = -1.0_f64;
        for (i, (id, _)) in picked.iter().enumerate() {
            let area = self.shape_area(id);
            if area > big_area {
                big_area = area;
                big = i;
            }
        }
        let (target_id, target_poly) = &picked[big];
        let mut rest = target_poly.clone();
        let mut cutters = Vec::new();
        for (i, (id, shape)) in picked.iter().enumerate() {
            if i == big || rest.is_empty() {
                continue;
            }
            let Some(in_target) = self.carried(shape, &id.0, &target_id.0) else { continue };
            if !overlap_with_area(target_poly, &in_target) {
                continue;
            }
            cutters.push(id.clone());
            rest = erased(&rest, &in_target);
        }
        if cutters.is_empty() {
            return Err("고른 도형들이 서로 겹치지 않습니다.".to_owned());
        }
        if rest.is_empty() {
            return Err("고른 작은 도형들이 큰 도형을 모두 덮어 남는 부분이 없습니다.".to_owned());
        }
        Ok((cutters, vec![target_id.clone()]))
    }

    /// `PolygonErase::apply`: everything is worked out first, then each layer gets its changes as one step.
    fn apply_erase(&mut self, cutters: &[ShapeId], targets: &[ShapeId]) -> Result<usize, String> {
        let mut cutter_shapes: Vec<(&ShapeId, Vec<Rings>)> = Vec::with_capacity(cutters.len());
        for cutter in cutters {
            let shape = self.shape_polygons(cutter).ok_or("위에 그린 도형을 찾지 못했습니다. 도형을 다시 고르세요.")?;
            cutter_shapes.push((cutter, shape));
        }
        let mut edits: Vec<(String, LayerEdit)> = Vec::new();
        let mut added = 0;
        for target in targets {
            let table = self.table(&target.0).ok_or("고칠 수 없는 레이어의 도형입니다.")?;
            let feature = table.layer.features.iter().find(|f| f.fid == target.1).ok_or("지울 도형을 찾지 못했습니다. 도형을 다시 고르세요.")?;
            let mut rest = polygons(&feature.wkt_geom).ok_or("지울 도형을 찾지 못했습니다. 도형을 다시 고르세요.")?;
            for (cutter, shape) in &cutter_shapes {
                if *cutter == target {
                    continue;
                }
                let with = self.carried(shape, &cutter.0, &target.0).ok_or("위에 그린 도형을 찾지 못했습니다. 도형을 다시 고르세요.")?;
                rest = erased(&rest, &with);
                if rest.is_empty() {
                    return Err("남는 부분이 없어 지우지 않았습니다.".to_owned());
                }
            }
            let pieces: Vec<String> = if table.geometry_type.to_ascii_uppercase().starts_with("MULTI") {
                vec![parts_wkt(&rest.into_iter().map(WkbGeometry::Polygon).collect::<Vec<_>>())]
            } else {
                rest.into_iter().map(|rings| parts_wkt(&[WkbGeometry::Polygon(rings)])).collect()
            };
            let mut attributes = feature.attributes.clone();
            attributes.retain(|name, _| !name.eq_ignore_ascii_case("uid"));
            let at = edits.iter().position(|(key, _)| *key == target.0).unwrap_or_else(|| {
                edits.push((target.0.clone(), LayerEdit::default()));
                edits.len() - 1
            });
            added += pieces.len().saturating_sub(1);
            let mut pieces = pieces.into_iter();
            edits[at].1.changes.extend(pieces.next().map(|largest| (target.1, largest)));
            edits[at].1.additions.extend(pieces.map(|piece| (piece, attributes.clone())));
        }
        for cutter in cutters {
            match edits.iter_mut().find(|(key, _)| *key == cutter.0) {
                Some((_, edit)) if !edit.deletions.contains(&cutter.1) => edit.deletions.push(cutter.1),
                Some(_) => {}
                None => edits.push((cutter.0.clone(), LayerEdit { deletions: vec![cutter.1], ..LayerEdit::default() })),
            }
        }
        let mut done: Vec<String> = Vec::new();
        for (key, edit) in edits {
            let table = self.survey_tables.iter_mut().find(|t| t.table == key);
            if table.and_then(|t| t.layer.change_add_delete(&edit.changes, edit.additions, &edit.deletions)).is_none() {
                for table in self.survey_tables.iter_mut().filter(|t| done.contains(&t.table)) {
                    table.layer.undo();
                }
                return Err("지울 도형을 찾지 못했습니다. 도형을 다시 고르세요.".to_owned());
            }
            done.push(key);
        }
        self.redo_tables.clear();
        for key in &done {
            self.after_layer_edit(key);
        }
        self.undo_tables.push(if done.len() == 1 { UndoStep::Table(done.remove(0)) } else { UndoStep::Linked(done) });
        Ok(added)
    }

    /// The button 「겹친 곳 지우기」 (`MainWindowErase.cpp:23-118`).
    pub(crate) fn erase_overlap_with_shape(&mut self) {
        let selected = self.all_selected();
        let drawn = self.home_map.last_drawn_shape.clone().filter(|shape| self.erasable(&shape.0) && self.shape_polygons(shape).is_some());
        if selected.is_empty() {
            if let Some(drawn) = drawn {
                self.home_map.selected_shape = Some(drawn);
                return self.show_status_message("방금 그린 도형을 골랐습니다. 이 모양대로 아래 도형에서 지우려면 [겹친 곳 지우기]를 한 번 더 누르세요.");
            }
        }
        let (cutters, targets) = match self.erase_plan(&selected) {
            Ok(plan) => plan,
            Err(hint) => return self.show_status_message(hint),
        };
        let first = targets[0].clone();
        let before = self.shape_area(&first);
        let layer = self.left_layers.entries.iter().find(|e| e.layer_key == first.0).map(|e| e.label_ko.clone()).unwrap_or_default();
        let added = match self.apply_erase(&cutters, &targets) {
            Ok(added) => added,
            Err(why) => return self.show_status_message(format!("지우지 못했습니다. {why}")),
        };
        self.is_dirty = true;
        self.home_map.selected_shape = None;
        self.home_map.also_selected.clear();
        self.home_map.active_vertex = None;
        self.right_inspector.selected_layer_key = Some(layer.clone());
        let mut text = format!("「{layer}」 도형 {}개에서 겹친 자리를 지웠습니다.", targets.len());
        if targets.len() == 1 && added == 0 {
            text.push_str(&format!(" 면적 {} ㎡ → {} ㎡.", crate::survey_measure::grouped2(before), crate::survey_measure::grouped2(self.shape_area(&first))));
        }
        if added > 0 {
            text.push_str(&format!(" 떨어진 조각 {added}개는 따로 도형이 되었습니다."));
        }
        self.show_status_message(text + " 위에 그린 도형은 없앴습니다. Ctrl+Z로 되돌립니다.");
    }
}

#[cfg(test)]
#[path = "app_state_erase_tests.rs"]
mod tests;
