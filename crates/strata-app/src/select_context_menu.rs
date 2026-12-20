//! Select-tool right-click context menu (CM3), `target/cpp-ref/src/app/KaFeatureSelectTool.cpp:276-420`.

use strata_geo::polygon_erase::Rings;
use strata_geo::polygon_inner_pieces::{inner_piece_at, with_piece_cut_out, without_piece, InnerPiece};
use strata_storage::gpkg_wkt::wkt_to_parts;
use strata_storage::wkb_codec::WkbGeometry;
use strata_types::crs::CrsCode;
use strata_types::schema::LegendGroup;

use crate::app_state::vertex_edit_geom::{segment_near, vertex_near, FEWEST_OF_A_LINE, FEWEST_OF_A_POLYGON};
use crate::app_state::StrataAppState;
use crate::app_state_layer_remove::UndoStep;
use crate::checklist_state_geometry::parts_wkt;

#[path = "select_context_menu_ui.rs"]
mod ui;

/// `KaEditTolerance.h:10,12` — right-click vertex and edge tolerances (screen pixels).
const VERTEX_MENU_PX: f64 = 24.0;
pub(super) const SEGMENT_MENU_PX: f64 = 16.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SelectMenuAction {
    DeleteVertex { index: usize },
    InsertVertex { place: [f64; 2] },
    RemoveInnerPiece { piece: InnerPiece, cut_hole: bool },
    EraseOverlap,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SelectMenuItem {
    pub(crate) label: &'static str,
    pub(crate) enabled: bool,
    pub(crate) tooltip: String,
    pub(crate) action: SelectMenuAction,
    pub(crate) separator_before: bool,
}

fn polygon_rings(parts: &[WkbGeometry]) -> Vec<Rings> {
    parts
        .iter()
        .filter_map(|p| match p {
            WkbGeometry::Polygon(rings) => Some(rings.clone()),
            _ => None,
        })
        .collect()
}

fn delete_vertex_guard(parts: &[WkbGeometry], vtx_idx: usize) -> Option<&'static str> {
    let mut cursor = 0usize;
    for part in parts {
        match part {
            WkbGeometry::Point(_) => {
                if cursor == vtx_idx {
                    return Some("지울 꼭짓점을 다시 선택해 주세요.");
                }
                cursor += 1;
            }
            WkbGeometry::LineString(line) => {
                if vtx_idx < cursor + line.len() {
                    return (line.len() < 3).then_some(FEWEST_OF_A_LINE);
                }
                cursor += line.len();
            }
            WkbGeometry::Polygon(rings) => {
                for ring in rings {
                    if vtx_idx < cursor + ring.len() {
                        return (ring.len() < 5).then_some(FEWEST_OF_A_POLYGON);
                    }
                    cursor += ring.len();
                }
            }
        }
    }
    Some("지울 꼭짓점을 다시 선택해 주세요.")
}

impl StrataAppState {
    /// Transform `work_pt` and a screen tolerance of `px` into `srs_id` (fail-closed PROJ).
    fn work_pt_in_table(&self, srs_id: i32, work_pt: [f64; 2], px: f64) -> Option<([f64; 2], f64)> {
        if srs_id <= 0 {
            return None;
        }
        let work = CrsCode::from(self.work_crs).epsg_number();
        let table = u32::try_from(srs_id).ok()?;
        let reach = self.home_map.viewport.meters_per_pixel.max(0.0) * px;
        if table == work {
            return Some((work_pt, reach));
        }
        let tr = strata_engine::Transformer::new(work, table).ok()?;
        let place = tr.transform(work_pt).ok()?;
        let edge = tr.transform([work_pt[0] + reach, work_pt[1]]).ok()?;
        Some((place, (edge[0] - place[0]).hypot(edge[1] - place[1])))
    }

    fn edit_reason_for(&self, all: &[(String, i64)]) -> String {
        let Some((first_key, _)) = all.first() else {
            return "도형이 있는 레이어를 다시 열어 주세요.".to_owned();
        };
        if all.iter().any(|(k, _)| k != first_key) {
            return "같은 레이어의 도형만 선택해 주세요.".to_owned();
        }
        let Some(entry) = self.left_layers.entries.iter().find(|e| e.layer_key == *first_key) else {
            return "도형이 있는 레이어를 다시 열어 주세요.".to_owned();
        };
        if entry.group != LegendGroup::SurveyData {
            return "조사 데이터의 도형을 선택해 주세요.".to_owned();
        }
        if entry.read_only {
            return "읽기 전용 레이어는 수정할 수 없습니다.".to_owned();
        }
        String::new()
    }

    /// Build select-tool right-click menu items matching `KaFeatureSelectTool.cpp:290-390`.
    pub(crate) fn build_select_context_menu(&self, click_world: [f64; 2]) -> Vec<SelectMenuItem> {
        let all = self.all_selected();
        if all.is_empty() {
            return Vec::new();
        }
        let mut items = Vec::new();
        let mut has_vertex = false;
        let mut has_piece = false;
        let base_reason = self.edit_reason_for(&all);
        let vertex_reason = if !base_reason.is_empty() {
            base_reason
        } else if all.len() != 1 {
            "꼭짓점을 고칠 도형 하나만 선택해 주세요.".to_owned()
        } else {
            String::new()
        };

        if all.len() == 1 {
            let (ref key, fid) = all[0];
            if let Some(table) = self.survey_tables.iter().find(|t| t.table == *key) {
                if let Some(feat) = table.layer.features.iter().find(|f| f.fid == fid) {
                    if let Ok(parts) = wkt_to_parts(&feat.wkt_geom) {
                        let editable_type = parts.iter().any(|p| !matches!(p, WkbGeometry::Point(_)));
                        if editable_type {
                            if let Some((pt, v_reach)) = self.work_pt_in_table(table.srs_id, click_world, VERTEX_MENU_PX) {
                                if let Some(vtx) = vertex_near(&parts, pt, v_reach) {
                                    has_vertex = true;
                                    let reason = if !vertex_reason.is_empty() {
                                        vertex_reason.clone()
                                    } else {
                                        delete_vertex_guard(&parts, vtx).unwrap_or("").to_owned()
                                    };
                                    items.push(SelectMenuItem {
                                        label: "점삭제",
                                        enabled: reason.is_empty(),
                                        tooltip: reason,
                                        action: SelectMenuAction::DeleteVertex { index: vtx },
                                        separator_before: false,
                                    });
                                } else if let Some((pt_s, s_reach)) = self.work_pt_in_table(table.srs_id, click_world, SEGMENT_MENU_PX) {
                                    if let Some((_, on_line)) = segment_near(&parts, pt_s, s_reach) {
                                        let resolved_work = if table.srs_id > 0 {
                                            let work = CrsCode::from(self.work_crs).epsg_number();
                                            u32::try_from(table.srs_id).ok().and_then(|src| {
                                                if src == work {
                                                    Some(on_line)
                                                } else {
                                                    strata_engine::Transformer::new(src, work).ok().and_then(|t| t.transform(on_line).ok())
                                                }
                                            })
                                        } else {
                                            None
                                        };
                                        if let Some(place) = resolved_work {
                                            has_vertex = true;
                                            items.push(SelectMenuItem {
                                                label: "점추가",
                                                enabled: vertex_reason.is_empty(),
                                                tooltip: vertex_reason.clone(),
                                                action: SelectMenuAction::InsertVertex { place },
                                                separator_before: false,
                                            });
                                        }
                                    }
                                }
                                let polys = polygon_rings(&parts);
                                if !polys.is_empty() {
                                    if let Some(piece) = inner_piece_at(&polys, pt, v_reach) {
                                        has_piece = true;
                                        items.push(SelectMenuItem {
                                            label: "안쪽 도형 지우기",
                                            enabled: vertex_reason.is_empty(),
                                            tooltip: vertex_reason.clone(),
                                            action: SelectMenuAction::RemoveInnerPiece { piece, cut_hole: false },
                                            separator_before: has_vertex,
                                        });
                                        if !piece.is_hole() {
                                            items.push(SelectMenuItem {
                                                label: "안쪽 도형만큼 구멍 내기",
                                                enabled: vertex_reason.is_empty(),
                                                tooltip: vertex_reason.clone(),
                                                action: SelectMenuAction::RemoveInnerPiece { piece, cut_hole: true },
                                                separator_before: false,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // KaFeatureSelectTool.cpp:371-387: offer 「겹친 곳 지우기」 when no vertex or piece is hit.
        if !has_vertex && !has_piece {
            let any_poly = all.iter().any(|(k, _)| {
                self.survey_tables
                    .iter()
                    .any(|t| t.table == *k && t.geometry_type.to_ascii_uppercase().contains("POLYGON"))
            });
            if any_poly {
                let plan = self.erase_plan(&all);
                if plan.is_ok() || all.len() >= 2 {
                    let (enabled, tooltip) = match plan {
                        Ok(_) => (true, String::new()),
                        Err(hint) => (false, hint),
                    };
                    items.push(SelectMenuItem {
                        label: "겹친 곳 지우기",
                        enabled,
                        tooltip,
                        action: SelectMenuAction::EraseOverlap,
                        separator_before: false,
                    });
                }
            }
        }
        items
    }

    /// Remove a hole or nested part (optionally cutting a hole in the enclosing polygon).
    pub(crate) fn remove_inner_piece(&mut self, piece: InnerPiece, cut_hole: bool) -> bool {
        let Some((key, fid)) = self.home_map.selected_shape.clone() else { return false };
        let Some(t) = self.survey_tables.iter().find(|t| t.table == key) else { return false };
        let Some(feat) = t.layer.features.iter().find(|f| f.fid == fid) else { return false };
        let Ok(parts) = wkt_to_parts(&feat.wkt_geom) else { return false };
        let polys = polygon_rings(&parts);
        let updated = if cut_hole {
            with_piece_cut_out(&polys, piece)
        } else {
            without_piece(&polys, piece)
        };
        let Some(updated) = updated else { return false };
        let wkt = parts_wkt(&updated.into_iter().map(WkbGeometry::Polygon).collect::<Vec<_>>());
        let Some(t) = self.survey_tables.iter_mut().find(|t| t.table == key) else { return false };
        if t.layer.change_add_delete(&[(fid, wkt)], Vec::new(), &[]).is_none() {
            return false;
        }
        self.redo_tables.clear();
        self.undo_tables.push(UndoStep::Table(key.clone()));
        self.is_dirty = true;
        self.home_map.active_vertex = None;
        self.after_layer_edit(&key);
        self.show_status_message(if cut_hole {
            "안쪽 도형만큼 구멍을 냈습니다. Ctrl+Z로 되돌릴 수 있습니다."
        } else {
            "안쪽 도형을 지웠습니다. Ctrl+Z로 되돌릴 수 있습니다."
        });
        true
    }
}

#[cfg(test)]
#[path = "select_context_menu_tests.rs"]
mod tests;
