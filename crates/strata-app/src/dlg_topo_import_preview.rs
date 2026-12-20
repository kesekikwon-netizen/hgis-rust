//! 「수치지형도 좌표계 확인」 실좌표 변환 기반 정합 미리보기 캔버스
//! (`target/cpp-ref/src/app/KaTopographicImportDialog.cpp:304-306, 498-522`).

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use strata_engine::Transformer;
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::dialogs_modal::TOPO_CRS_UNKNOWN;
use crate::gui_theme_fonts::ui_colors;

fn ref_world_box(app: &StrataAppState) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for ring in &app.home_map.real_survey.survey_rings {
        for &[x, y] in ring {
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
    }
    if b[0] <= b[2] && b[1] <= b[3] {
        return b;
    }
    for t in &app.survey_tables {
        if let Some(ext) = crate::survey_paint_layers::table_extent_in(t, app.work_crs) {
            b = [b[0].min(ext[0]), b[1].min(ext[1]), b[2].max(ext[2]), b[3].max(ext[3])];
        }
    }
    if b[0] <= b[2] && b[1] <= b[3] {
        return b;
    }
    app.home_map.viewport.world_bbox()
}

fn transformed_record_box(app: &StrataAppState, sel_ri: usize, src_epsg: Option<u32>) -> Option<[f64; 4]> {
    let rec = app.modals.topo_records.get(sel_ri)?;
    let ext = rec.extent?;
    if !ext.is_finite() {
        return None;
    }
    let raw = [ext.min_x, ext.min_y, ext.max_x, ext.max_y];
    let src = src_epsg?;
    let dst = CrsCode::from(app.work_crs).epsg_number();
    let out = if src == dst {
        raw
    } else {
        Transformer::new(src, dst).ok()?.transform_box(raw).ok()?
    };
    out.iter().all(|v| v.is_finite()).then_some(out)
}

fn box_to_rect(b: [f64; 4], union: [f64; 4], canvas: Rect) -> Rect {
    let pad = 16.0;
    let inner = canvas.shrink2(Vec2::new(pad, 24.0));
    let uw = (union[2] - union[0]).max(1.0);
    let uh = (union[3] - union[1]).max(1.0);
    let scale = (f64::from(inner.width()) / uw).min(f64::from(inner.height()) / uh);
    let ox = f64::from(inner.center().x) - ((union[0] + union[2]) * 0.5) * scale;
    let oy = f64::from(inner.center().y) + ((union[1] + union[3]) * 0.5) * scale;
    #[allow(clippy::cast_possible_truncation)]
    let x0 = (ox + b[0] * scale) as f32;
    #[allow(clippy::cast_possible_truncation)]
    let x1 = (ox + b[2] * scale) as f32;
    #[allow(clippy::cast_possible_truncation)]
    let y0 = (oy - b[3] * scale) as f32;
    #[allow(clippy::cast_possible_truncation)]
    let y1 = (oy - b[1] * scale) as f32;
    Rect::from_min_max(Pos2::new(x0.min(x1), y0.min(y1)), Pos2::new(x0.max(x1).max(x0.min(x1) + 4.0), y0.max(y1).max(y0.min(y1) + 4.0)))
}

/// 미리보기를 그리고 `(선택 좌표계 번호, 그 이름)` 을 돌려준다.
pub(crate) fn render_topo_import_preview(
    app: &mut StrataAppState,
    ui: &mut egui::Ui,
    modal_w: f32,
    rows: &[crate::modal_types::TopoTableRow],
    sel_ri: usize,
    row_count: usize,
) -> (usize, String) {
    ui.add_space(6.0);
    let sel_crs_idx = app.modals.topo_row_crs_idx.get(sel_ri).copied().unwrap_or(0);
    let sel_crs_lbl = rows
        .get(sel_ri)
        .map_or_else(|| TOPO_CRS_UNKNOWN.to_owned(), |row| row.choice_label(sel_crs_idx));
    let src_epsg = rows.get(sel_ri).and_then(|r| r.choice_epsg(sel_crs_idx));
    let ref_box = ref_world_box(app);
    let topo_box = transformed_record_box(app, sel_ri, src_epsg);

    let (prev_r, _) = ui.allocate_exact_size(Vec2::new(modal_w - 28.0, 125.0), egui::Sense::hover());
    let pp = ui.painter_at(prev_r);
    pp.rect_filled(prev_r, ui_colors::RADIUS_MARK, ui_colors::abyss());
    pp.rect_stroke(prev_r, ui_colors::RADIUS_MARK, Stroke::new(1.0, ui_colors::border_strong()), egui::StrokeKind::Inside);

    let (status_col, status_note) = match topo_box {
        Some(tb) => {
            let union = [
                ref_box[0].min(tb[0]),
                ref_box[1].min(tb[1]),
                ref_box[2].max(tb[2]),
                ref_box[3].max(tb[3]),
            ];
            let r_ref = box_to_rect(ref_box, union, prev_r);
            let r_topo = box_to_rect(tb, union, prev_r);
            let overlaps = tb[0] <= ref_box[2] && tb[2] >= ref_box[0] && tb[1] <= ref_box[3] && tb[3] >= ref_box[1];
            let dx = ((tb[0] + tb[2]) - (ref_box[0] + ref_box[2])) * 0.5;
            let dy = ((tb[1] + tb[3]) - (ref_box[1] + ref_box[3])) * 0.5;
            let dist_km = dx.hypot(dy) / 1000.0;
            let col = if overlaps { ui_colors::ok() } else { ui_colors::danger() };
            // Preserve survey-area orange (#EA580C) reference GIS symbol (§1.3).
            pp.rect_filled(r_ref, 2.0, Color32::from_rgba_unmultiplied(234, 88, 12, 55));
            pp.rect_stroke(r_ref, 2.0, Stroke::new(2.0, Color32::from_rgb(234, 88, 12)), egui::StrokeKind::Middle);
            pp.rect_filled(r_topo, 2.0, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 35));
            pp.rect_stroke(r_topo, 2.0, Stroke::new(1.8, col), egui::StrokeKind::Middle);
            let note = if overlaps {
                format!("● {} 기준 현재 지도·조사구역과 겹침", app.work_crs.auth_id())
            } else {
                format!("▲ {} 기준 중심 거리 {:.1} km 떨어짐 — 원본 좌표계를 확인하세요", app.work_crs.auth_id(), dist_km)
            };
            (col, note)
        }
        None => (
            ui_colors::warn(),
            "원본 좌표계와 도형 범위를 선택하면 실제 변환 영역을 미리 봅니다.".to_owned(),
        ),
    };

    pp.text(
        Pos2::new(prev_r.left() + 10.0, prev_r.top() + 14.0),
        egui::Align2::LEFT_CENTER,
        format!(
            "정합 미리보기 — 선택 행 #{}: {} ({})",
            if row_count == 0 { 0 } else { sel_ri + 1 },
            sel_crs_lbl,
            status_note
        ),
        egui::FontId::proportional(11.5),
        status_col,
    );
    (sel_crs_idx, sel_crs_lbl)
}
