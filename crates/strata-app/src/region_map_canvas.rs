//! Interactive zoom/pan gesture controller and viewport cache for the Korea boundary map
//! (`region_map_paint.rs`). Delegates mesh/border/label painting to `region_map_canvas_draw.rs`.

use std::cell::RefCell;
use std::collections::VecDeque;

use eframe::egui::{self, FontId, Pos2, Rect, Stroke, Vec2};
use strata_net::vworld_client::AdminBoundaryFeature;

use crate::gui_theme_fonts::ui_colors;
use crate::map_wheel_zoom::wheel_mpp_factor_of_frame;

use super::geom::{get_or_build_projected_layer, LayerCacheKey, RegionMapViewport};

#[path = "region_map_canvas_draw.rs"]
mod draw;
#[path = "region_map_labels.rs"]
pub(crate) mod labels;
#[path = "region_map_palette.rs"]
mod palette;

const MAX_VIEWPORT_STATES: usize = 8;
const PAN_DRAG_THRESHOLD_PX: f32 = 4.0;

#[derive(Default)]
struct CanvasGestureState {
    press_origin: Option<Pos2>,
    did_pan: bool,
}

thread_local! {
    static VIEWPORT_CACHE: RefCell<VecDeque<(LayerCacheKey, RegionMapViewport)>> =
        const { RefCell::new(VecDeque::new()) };
    static GESTURE_STATE: RefCell<CanvasGestureState> =
        const { RefCell::new(CanvasGestureState { press_origin: None, did_pan: false }) };
}

pub(super) struct CanvasPaintOutcome {
    pub(super) clicked: Option<(AdminBoundaryFeature, bool /* double_click */)>,
    pub(super) hovered_name: Option<String>,
}

fn with_layer_viewport<R>(
    key: &LayerCacheKey,
    bounds_5179: [f64; 4],
    size: Vec2,
    f: impl FnOnce(&mut RegionMapViewport) -> R,
) -> R {
    VIEWPORT_CACHE.with(|cache| {
        let mut q = cache.borrow_mut();
        if let Some(mut item) = q.iter().position(|(k, _)| k == key).and_then(|pos| q.remove(pos)) {
            item.1.sync_size(size);
            let out = f(&mut item.1);
            q.push_back(item);
            out
        } else {
            let mut vp = RegionMapViewport::fit(bounds_5179, size);
            let out = f(&mut vp);
            if q.len() >= MAX_VIEWPORT_STATES {
                q.pop_front();
            }
            q.push_back((key.clone(), vp));
            out
        }
    })
}

/// Renders the zoomable/pannable filled boundary canvas and returns click + hover results.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_polygon_canvas(
    ui: &mut egui::Ui,
    cache_key: &str,
    is_offline: bool,
    rev: u64,
    features: &[AdminBoundaryFeature],
    context_layer: Option<(&str, &[AdminBoundaryFeature])>,
    selected_name: &str,
    external_hover: Option<&str>,
    nation_mode: bool,
    map_size: Vec2,
) -> CanvasPaintOutcome {
    let (rect, _) = ui.allocate_exact_size(map_size, egui::Sense::hover());
    // Key interaction ID by `(cache_key, is_offline)` so click #2 after a level transition
    // never fires `double_clicked()` onto an unrelated child polygon.
    let canvas_id = egui::Id::unique(("ka_reg_map_canvas", cache_key, is_offline));
    let resp = ui.interact(rect, canvas_id, egui::Sense::click_and_drag());
    let p = ui.painter_at(rect);
    let pal = palette::RegionMapPalette::for_active_theme();
    p.rect(rect, ui_colors::RADIUS_CTRL, pal.sea_bg, Stroke::new(1.0, ui_colors::border_strong()), egui::StrokeKind::Inside);

    let key = LayerCacheKey { cache_key: cache_key.to_owned(), is_offline, rev };
    let Some(layer) = get_or_build_projected_layer(key.clone(), features, nation_mode) else {
        return CanvasPaintOutcome { clicked: None, hovered_name: None };
    };
    let ctx_proj = context_layer.and_then(|(ck, cf)| {
        let ckey = LayerCacheKey { cache_key: format!("ctx:{ck}"), is_offline: false, rev: 0 };
        get_or_build_projected_layer(ckey, cf, false)
    });
    let controls_rect = Rect::from_min_size(Pos2::new(rect.right() - 98.0, rect.top() + 6.0), Vec2::new(92.0, 22.0));
    let pointer_pos = resp.hover_pos().or_else(|| ui.input(|i| i.pointer.interact_pos()));
    let over_controls = pointer_pos.is_some_and(|pos| controls_rect.contains(pos));
    let raw_press_origin = ui.input(|i| i.pointer.press_origin());
    let press_started_in_controls = raw_press_origin.is_some_and(|pos| controls_rect.contains(pos));

    with_layer_viewport(&key, layer.bounds_5179, map_size, |vp| {
        if resp.hovered()
            && !over_controls
            && let Some(factor) = wheel_mpp_factor_of_frame(ui)
        {
            let anchor = match pointer_pos {
                Some(hp) => [f64::from(hp.x - rect.left()), f64::from(hp.y - rect.top())],
                None => [f64::from(rect.width()) * 0.5, f64::from(rect.height()) * 0.5],
            };
            vp.zoom_by(factor, anchor);
        }
        let mut panned_this_gesture = false;
        GESTURE_STATE.with(|g| {
            let mut st = g.borrow_mut();
            let (primary_down, middle_down) = ui.input(|i| (i.pointer.primary_down(), i.pointer.middle_down()));
            if !over_controls && !press_started_in_controls && resp.is_pointer_button_down_on() && st.press_origin.is_none() {
                st.press_origin = raw_press_origin.or(pointer_pos);
                st.did_pan = false;
            }
            if !over_controls && !press_started_in_controls && resp.dragged_by(egui::PointerButton::Middle) {
                let d = resp.drag_delta();
                vp.pan_by(f64::from(d.x), f64::from(d.y));
                st.did_pan = true;
            } else if !over_controls
                && !press_started_in_controls
                && resp.dragged_by(egui::PointerButton::Primary)
                && let (Some(orig), Some(cur)) = (st.press_origin, pointer_pos)
                && (st.did_pan || (cur - orig).length() > PAN_DRAG_THRESHOLD_PX)
            {
                st.did_pan = true;
                let d = resp.drag_delta();
                vp.pan_by(f64::from(d.x), f64::from(d.y));
            }
            panned_this_gesture = st.did_pan;
            if !primary_down && !middle_down {
                st.press_origin = None;
                st.did_pan = false;
            }
        });

        let planned = labels::get_or_plan_region_labels(&key, &layer, vp, rect, controls_rect, nation_mode);
        let hit_at = |cur_vp: &RegionMapViewport, pos: Pos2| {
            if let Some(idx) = labels::hit_test_planned_label(&planned, pos) {
                return Some(&layer.features[idx]);
            }
            layer.hit_test_5179(cur_vp.pos_to_world(rect, pos))
        };
        let map_hover = resp
            .hover_pos()
            .filter(|pos| rect.contains(*pos) && !controls_rect.contains(*pos))
            .and_then(|pos| hit_at(vp, pos))
            .map(|f| f.feature.name.clone());
        let active_hover = map_hover.as_deref().or(external_hover);

        draw::paint_layer_polygons_and_labels(
            &p,
            &layer,
            ctx_proj.as_deref(),
            vp,
            rect,
            &planned,
            &pal,
            selected_name,
            active_hover,
        );
        palette::paint_map_hud(&p, rect, vp, active_hover.is_some());
        draw::paint_zoom_controls(ui, &p, controls_rect, vp, rect);

        if let Some(hov) = active_hover {
            let galley = p.layout_no_wrap(hov.to_owned(), FontId::proportional(10.5), ui_colors::gold_bright());
            let pill_w = (galley.size().x + 14.0).min(rect.width() - 72.0);
            let pill_r = Rect::from_min_size(Pos2::new(rect.left() + 6.0, rect.bottom() - 24.0), Vec2::new(pill_w, 18.0));
            p.rect(pill_r, 3.0, ui_colors::surface(), Stroke::new(1.0, ui_colors::border_strong()), egui::StrokeKind::Inside);
            p.galley(Pos2::new(pill_r.left() + 7.0, pill_r.center().y - galley.size().y * 0.5), galley, ui_colors::gold_bright());
        }
        let zr = vp.zoom_ratio();
        if zr > 1.05 {
            let z_txt = format!("{zr:.1}×");
            let zr_r = Rect::from_min_size(Pos2::new(rect.right() - 46.0, rect.bottom() - 24.0), Vec2::new(40.0, 18.0));
            p.rect(zr_r, 3.0, ui_colors::surface(), Stroke::new(1.0, ui_colors::border()), egui::StrokeKind::Inside);
            p.text(zr_r.center(), egui::Align2::CENTER_CENTER, z_txt, FontId::proportional(10.0), ui_colors::ink_muted());
        }

        let mut clicked = None;
        if !panned_this_gesture && !over_controls && (resp.double_clicked() || resp.clicked()) {
            let is_dbl = resp.double_clicked();
            if let Some(pos) = resp.interact_pointer_pos().filter(|pos| rect.contains(*pos) && !controls_rect.contains(*pos))
                && let Some(hit) = hit_at(vp, pos)
            {
                clicked = Some((hit.feature.clone(), is_dbl));
            }
        }
        CanvasPaintOutcome { clicked, hovered_name: map_hover }
    })
}
