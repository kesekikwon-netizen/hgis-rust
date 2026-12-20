//! 경주시 유적·지적·조사 레이어를 지도 캔버스에 그린다 — 원문 `paint_gyeongju_heritage_canvas`.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;

use super::gui_tab_map_canvas_overlay::HeritageOverlayCtx;
use super::gui_tab_map_format::modulate_color_with_opacity_brightness;
use super::gui_tab_map_geom::w2s;
impl StrataAppState {
    pub(crate) fn paint_gyeongju_heritage_canvas(
        &self,
        ctx: &egui::Context,
        p: &egui::Painter,
        rect: Rect,
        cadastral_detail: bool,
    ) {
        let perf_survey =
            crate::perf_recorder::begin_part(crate::perf_recorder::PerfPart::SurveyLayers);
        let vp = &self.home_map.viewport;
        let rs = &self.home_map.real_survey;
        let sel_layer = self.right_inspector.selected_layer_key.as_deref();

        let layer_color = |name: &str, base: Color32| -> Color32 {
            // MainWindow.cpp:994 — each painted layer uses its own opacity. The shared slot is not that layer.
            let op = self.rail_opacity(name);
            let br = if sel_layer == Some(name) {
                rs.layer_brightness
            } else {
                ctx.data_mut(|d| {
                    d.get_temp::<(f32, f32)>(egui::Id::unique(("ka_layer_op_br", name)))
                        .map(|pair| pair.1)
                        .unwrap_or(rs.layer_brightness)
                })
            };
            modulate_color_with_opacity_brightness(base, op, br)
        };

        // 「지형 음영」·「지표모델(DSM)」은 **실제 DEM 래스터**가 있을 때만 그린다.
        //
        // 예전에는 데이터가 없어도 `survey_center` 기준 2100×1440m 사각형에
        // 합성 등고선·색 띠를 칠했다. 그래서 새 조사 화면 한가운데에 초록
        // 사각형이 떴다(사용자 지적 2026-11-09). C++ `LayerOps::addElevationHillshadeMap`
        // 은 실제 QgsRasterLayer(GeoTIFF)만 쓰고, 없으면 아무 것도 그리지 않는다.
        // 여기서도 같게 한다 — 자료를 받기 전에는 지형 음영이 없다.
        // F1: DEM 이 있어도 그 표고를 그리지 않고 경주 기본점 둘레 2100×1440 m 에 합성 등고선·색 띠를 칠하던
        // 것을 없앴다 — 받은 DEM 을 제자리에 그리는 일은 따로(C++ LayerOps::addElevationHillshadeMap = 실제 래스터).

        if rs.is_layer_visible("지적도 · 조사 주변 5km") {
            let base_cad = if cadastral_detail {
                Color32::from_rgb(38, 37, 34)
            } else {
                Color32::from_rgba_unmultiplied(60, 58, 52, 135)
            };
            let cad_col = layer_color("지적도 · 조사 주변 5km", base_cad);
            let cad_s = Stroke::new(if cadastral_detail { 0.85 } else { 0.55 }, cad_col);
            for parcel in &rs.cadastral_parcels {
                let pts: Vec<Pos2> = parcel.ring.iter().map(|&pt| w2s(rect, vp, pt)).collect();
                p.add(egui::Shape::line(pts, cad_s));
            }
        }

        if rs.is_layer_visible("참조 지도") && rs.is_layer_visible("지정유산") {
            let green_col = layer_color("지정유산", Color32::from_rgb(34, 148, 52));
            let mag_col = layer_color("지정유산", Color32::from_rgb(176, 28, 128));
            let green_s = Stroke::new(1.3, green_col);
            let mag_s = Stroke::new(1.2, mag_col);
            for h in &rs.heritage_polys {
                if !rs.is_layer_visible(&h.layer_name) {
                    continue;
                }
                let pts: Vec<Pos2> = h.ring.iter().map(|&pt| w2s(rect, vp, pt)).collect();
                p.add(egui::Shape::line(
                    pts,
                    if h.is_green { green_s } else { mag_s },
                ));
            }
        }

        if rs.is_layer_visible("조사구역") {
            let base_stroke = if let Some([r, g, b]) = self.modals.applied_line_color_rgb {
                Color32::from_rgb(r, g, b)
            } else {
                self.right_inspector.active_stroke_color()
            };
            let sc = layer_color("조사구역", base_stroke);
            let fill_col = if self.right_inspector.no_fill {
                Color32::TRANSPARENT
            } else {
                let base_fill = Color32::from_rgba_unmultiplied(sc.r(), sc.g(), sc.b(), 95);
                layer_color("조사구역", base_fill)
            };
            let stroke = if self.right_inspector.no_stroke {
                Stroke::NONE
            } else {
                Stroke::new(self.right_inspector.stroke_width_mm * 1.6, sc)
            };
            for ring in &rs.survey_rings {
                let pts: Vec<Pos2> = ring.iter().map(|&pt| w2s(rect, vp, pt)).collect();
                p.add(egui::Shape::convex_polygon(
                    pts.clone(),
                    fill_col,
                    Stroke::NONE,
                ));
                p.add(egui::Shape::line(pts, stroke));
            }
            // 예전에는 여기서 survey_center 에 survey_area_m2 를 「0.00 m²」처럼 찍었다(도형이 없어도).
            // 면적 라벨은 C++ 처럼 조사 파일 레이어의 라벨로만 그린다(지시 3-1, gui_tab_map_survey).
        }

        if rs.is_layer_visible("시굴격자") {
            let tr_col = layer_color("시굴격자", Color32::from_rgb(156, 62, 32));
            let tr_s = Stroke::new(1.2, tr_col);
            for (ti, tr) in rs.trenches.iter().enumerate() {
                let pts: Vec<Pos2> = tr.ring.iter().map(|&pt| w2s(rect, vp, pt)).collect();
                p.add(egui::Shape::line(pts, tr_s));
                if cadastral_detail && rs.is_label_visible("시굴격자") && ti % 14 == 3 {
                    let tp = w2s(rect, vp, tr.center);
                    p.text(
                        tp,
                        egui::Align2::CENTER_CENTER,
                        format!("{}\n({:.1} m²)", tr.name, tr.area_m2),
                        FontId::proportional(8.5),
                        Color32::WHITE,
                    );
                }
            }
        }

        // 「주변 Nm」 경계선(user:buffer_ring_N)과 「주변 Nm 거리」 글자(user:buffer_label_N) — 범례에서 켠 것만.
        for (meters, ring) in &rs.distance_rings {
            let title = format!("주변 {meters}m");
            if rs.is_layer_visible(&title) {
                let b_col = layer_color(&title, Color32::from_rgb(184, 58, 24));
                for line in &ring.lines {
                    let ring_pts: Vec<Pos2> = line.iter().map(|&pt| w2s(rect, vp, pt)).collect();
                    p.add(egui::Shape::line(ring_pts, Stroke::new(2.6, b_col)));
                }
            }
            let label_layer = format!("{title} 거리");
            if rs.is_layer_visible(&label_layer) && rs.is_label_visible(&label_layer) {
                for pt in &ring.labels {
                    let b = Rect::from_center_size(w2s(rect, vp, *pt), Vec2::new(36.0, 15.0));
                    p.rect_filled(b, 3.0, Color32::WHITE);
                    let text = format!("{meters}m");
                    p.text(b.center(), egui::Align2::CENTER_CENTER, text, FontId::proportional(9.5), Color32::from_rgb(184, 58, 24));
                }
            }
        }
        self.paint_heritage_overlays(HeritageOverlayCtx {
            ctx,
            p,
            rect,
            vp,
        });
        drop(perf_survey);
        // 「조사 데이터」 묶음은 범례에서 참조 지도·지적 위에 있다 — 그 위에 그린다.
        self.paint_survey_tables(ctx, p, rect);
    }
}

#[cfg(test)]
#[path = "gui_tab_map_heritage_opacity_tests.rs"]
mod opacity_tests;
