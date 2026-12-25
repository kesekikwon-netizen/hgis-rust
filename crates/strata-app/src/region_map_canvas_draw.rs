//! Batched Earcut mesh rendering, crisp borders, zoom-responsive `geo::InteriorPoint` labels,
//! and floating zoom buttons (`＋`/`－`/`맞춤`) for `region_map_canvas.rs`.

use eframe::egui::{self, Color32, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2};

use crate::gui_theme_fonts::ui_colors;
use crate::map_wheel_zoom::{ZOOM_IN_MPP_FACTOR, ZOOM_OUT_MPP_FACTOR};
use crate::survey_paint_layers::cache::CachedTriangulation;

use super::super::geom::{ProjectedAdminFeature, ProjectedAdminLayer, RegionMapViewport};
use super::labels::{rect_edge_toward, PlannedRegionLabel};
use super::palette::{paint_sea_grid, tone_index, RegionMapPalette};

fn append_tri_to_mesh(
    mesh: &mut Mesh,
    tri: &CachedTriangulation,
    vp: &RegionMapViewport,
    rect: Rect,
    fill: Color32,
) {
    let Ok(base) = u32::try_from(mesh.vertices.len()) else { return };
    mesh.vertices.reserve(tri.local_vertices.len());
    for lv in &tri.local_vertices {
        let pos = vp.world_to_pos(rect, [tri.origin[0] + lv[0], tri.origin[1] + lv[1]]);
        mesh.colored_vertex(pos, fill);
    }
    mesh.indices.reserve(tri.indices.len());
    for &idx in &tri.indices {
        mesh.indices.push(base + idx);
    }
}

fn append_feature_fill(
    mesh: &mut Mesh,
    feat: &ProjectedAdminFeature,
    vp: &RegionMapViewport,
    rect: Rect,
    fill: Color32,
) {
    for part in &feat.parts {
        if let Some(ref tri) = part.tri {
            append_tri_to_mesh(mesh, tri, vp, rect, fill);
        }
    }
}

fn paint_feature_borders(
    p: &egui::Painter,
    feat: &ProjectedAdminFeature,
    vp: &RegionMapViewport,
    rect: Rect,
    stroke: Stroke,
) {
    for part in &feat.parts {
        for ring in &part.rings_5179 {
            if ring.len() < 3 { continue; }
            let mut pts: Vec<Pos2> = ring.iter().map(|&xy| vp.world_to_pos(rect, xy)).collect();
            if pts.first() == pts.last() && pts.len() > 3 {
                pts.pop();
            }
            if pts.len() >= 3 {
                p.add(Shape::closed_line(pts, stroke));
            }
        }
    }
}

fn feature_screen_bbox(feat: &ProjectedAdminFeature, vp: &RegionMapViewport, rect: Rect) -> Rect {
    let sw = vp.world_to_pos(rect, [feat.bbox_5179[0], feat.bbox_5179[1]]);
    let ne = vp.world_to_pos(rect, [feat.bbox_5179[2], feat.bbox_5179[3]]);
    Rect::from_two_pos(sw, ne)
}

pub(super) fn paint_zoom_controls(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    controls_rect: Rect,
    vp: &mut RegionMapViewport,
    rect: Rect,
) {
    let center_local = [f64::from(rect.width()) * 0.5, f64::from(rect.height()) * 0.5];
    let btns = [
        ("ka_reg_zoom_in", "＋", "지도 확대", 0.0_f32, 24.0_f32),
        ("ka_reg_zoom_out", "－", "지도 축소", 27.0_f32, 24.0_f32),
        ("ka_reg_zoom_fit", "맞춤", "전체 보기 맞춤", 54.0_f32, 38.0_f32),
    ];
    for (id_s, lbl, tip, dx, w) in btns {
        let br = Rect::from_min_size(Pos2::new(controls_rect.left() + dx, controls_rect.top()), Vec2::new(w, 22.0));
        let r = ui.interact(br, egui::Id::unique(id_s), egui::Sense::click_and_drag()).on_hover_text(tip);
        let bg = if r.is_pointer_button_down_on() {
            ui_colors::gold_wash()
        } else if r.hovered() {
            ui_colors::hover()
        } else {
            ui_colors::surface()
        };
        let border = if r.hovered() { ui_colors::gold_bright() } else { ui_colors::border_strong() };
        p.rect(br, ui_colors::RADIUS_MARK, bg, Stroke::new(1.0, border), egui::StrokeKind::Inside);
        let ink = if r.hovered() { ui_colors::gold_bright() } else { ui_colors::ink() };
        p.text(br.center(), egui::Align2::CENTER_CENTER, lbl, FontId::proportional(10.5), ink);
        if r.clicked() {
            match id_s {
                "ka_reg_zoom_in" => vp.zoom_by(ZOOM_IN_MPP_FACTOR, center_local),
                "ka_reg_zoom_out" => vp.zoom_by(ZOOM_OUT_MPP_FACTOR, center_local),
                _ => vp.reset(),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_layer_polygons_and_labels(
    p: &egui::Painter,
    layer: &ProjectedAdminLayer,
    context_layer: Option<&ProjectedAdminLayer>,
    vp: &RegionMapViewport,
    rect: Rect,
    planned: &[PlannedRegionLabel],
    pal: &RegionMapPalette,
    selected_name: &str,
    hovered_name: Option<&str>,
) {
    let clip_rect = rect.expand(32.0);
    paint_sea_grid(p, rect, vp, pal);

    if let Some(ctx_l) = context_layer {
        let mut ctx_mesh = Mesh::default();
        for &idx in &ctx_l.draw_order {
            let f = &ctx_l.features[idx];
            if feature_screen_bbox(f, vp, rect).intersects(clip_rect) {
                append_feature_fill(&mut ctx_mesh, f, vp, rect, pal.context_fill);
            }
        }
        if !ctx_mesh.indices.is_empty() {
            p.add(Shape::mesh(ctx_mesh));
        }
        for &idx in &ctx_l.draw_order {
            let f = &ctx_l.features[idx];
            let sbb = feature_screen_bbox(f, vp, rect);
            if sbb.intersects(clip_rect) && (sbb.width() >= 2.0 || sbb.height() >= 2.0) {
                paint_feature_borders(p, f, vp, rect, pal.context_stroke);
            }
        }
    }

    let mut tone_meshes: [Mesh; 6] = std::array::from_fn(|_| Mesh::default());
    let mut hovered_idx = None;
    let mut selected_idx = None;

    for &idx in &layer.draw_order {
        let f = &layer.features[idx];
        let sbb = feature_screen_bbox(f, vp, rect);
        if !sbb.intersects(clip_rect) { continue; }
        let is_sel = !selected_name.is_empty()
            && (f.feature.name == selected_name || f.feature.short_name == selected_name);
        let is_hov = hovered_name == Some(f.feature.name.as_str())
            || hovered_name == Some(f.feature.short_name.as_str());
        if is_sel {
            selected_idx = Some(idx);
        } else if is_hov {
            hovered_idx = Some(idx);
        } else {
            let ti = tone_index(&f.feature.short_name);
            append_feature_fill(&mut tone_meshes[ti], f, vp, rect, pal.land_tones[ti]);
        }
    }
    for mesh in tone_meshes {
        if !mesh.indices.is_empty() {
            p.add(Shape::mesh(mesh));
        }
    }
    for &idx in &layer.draw_order {
        if Some(idx) == hovered_idx || Some(idx) == selected_idx { continue; }
        let f = &layer.features[idx];
        let sbb = feature_screen_bbox(f, vp, rect);
        if sbb.intersects(clip_rect) && (sbb.width() >= 2.0 || sbb.height() >= 2.0) {
            paint_feature_borders(p, f, vp, rect, pal.land_stroke);
        }
    }
    for (opt_idx, fill, stroke) in [
        (hovered_idx, ui_colors::hover(), Stroke::new(1.8, ui_colors::gold_solid())),
        (selected_idx, ui_colors::gold_wash(), Stroke::new(2.2, ui_colors::gold_bright())),
    ] {
        if let Some(idx) = opt_idx {
            let f = &layer.features[idx];
            let mut m = Mesh::default();
            append_feature_fill(&mut m, f, vp, rect, fill);
            if !m.indices.is_empty() {
                p.add(Shape::mesh(m));
            }
            paint_feature_borders(p, f, vp, rect, stroke);
        }
    }

    // Paint hairline leaders first (beneath pills), then resting labels (ALL visible dongs shown),
    // and finally hovered/selected gold pills + gold leaders on top at their stable planned rects.
    let dot_color = ui_colors::ink_muted();
    for item in planned {
        if Some(item.feat_idx) == selected_idx || Some(item.feat_idx) == hovered_idx { continue; }
        if item.displaced {
            let edge = rect_edge_toward(item.rect, item.anchor);
            p.line_segment([item.anchor, edge], pal.leader_stroke);
            p.circle_filled(item.anchor, 1.8, dot_color);
        }
    }
    for item in planned {
        if Some(item.feat_idx) == selected_idx || Some(item.feat_idx) == hovered_idx { continue; }
        let f = &layer.features[item.feat_idx];
        if item.displaced {
            p.rect(item.rect, 2.5, pal.pill_bg, Stroke::new(0.7, ui_colors::border_strong()), egui::StrokeKind::Inside);
        }
        p.text(item.rect.center(), egui::Align2::CENTER_CENTER, &f.feature.short_name, FontId::proportional(item.font_size), pal.label_ink);
    }
    for opt_idx in [hovered_idx, selected_idx] {
        let Some(idx) = opt_idx else { continue };
        let f = &layer.features[idx];
        if let Some(item) = planned.iter().find(|l| l.feat_idx == idx) {
            if item.displaced {
                let edge = rect_edge_toward(item.rect, item.anchor);
                p.line_segment([item.anchor, edge], Stroke::new(1.1, ui_colors::gold_solid()));
                p.circle_filled(item.anchor, 2.4, ui_colors::gold_bright());
            }
            p.rect(item.rect, 3.0, pal.pill_bg, Stroke::new(1.2, ui_colors::gold_solid()), egui::StrokeKind::Inside);
            p.text(item.rect.center(), egui::Align2::CENTER_CENTER, &f.feature.short_name, FontId::proportional(item.font_size), ui_colors::gold_bright());
        } else {
            let anchor = vp.world_to_pos(rect, f.label_xy_5179);
            if !rect.contains(anchor) { continue; }
            let est_w = (f.feature.short_name.chars().count() as f32 * 10.5 * 1.04 + 8.0).max(24.0);
            let est_r = Rect::from_center_size(anchor, Vec2::new(est_w, 15.5));
            p.rect(est_r, 3.0, pal.pill_bg, Stroke::new(1.2, ui_colors::gold_solid()), egui::StrokeKind::Inside);
            p.text(anchor, egui::Align2::CENTER_CENTER, &f.feature.short_name, FontId::proportional(10.5), ui_colors::gold_bright());
        }
    }
}
