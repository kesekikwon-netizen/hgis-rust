//! 지도 캔버스 한 프레임 — 입력 처리, 배경, 캔버스 그리기, HUD 구간 호출.

use eframe::egui::{self, Color32, Rect, Stroke, Vec2};

use strata_canvas2d::map_tools::MapToolKind;

use crate::app_state::StrataAppState;

use super::gui_tab_map_hud::MapToolFlags;

use super::gui_tab_map_geom::s2w;

/// `render_map_tab_ui` 가 넘기는 도구 상태 묶음.
pub(crate) struct MapFrameInput {
    pub(crate) is_trench: bool,
    pub(crate) is_measure: bool,
    pub(crate) is_draw_tool: bool,
    pub(crate) is_select_tool: bool,
    pub(crate) is_style: bool,
}

impl StrataAppState {
    /// 캔버스 한 프레임 (원문 CentralPanel 클로저 본문).
    pub(crate) fn paint_map_canvas(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        tab_clip: Rect,
        input: MapFrameInput,
    ) {
        let MapFrameInput {
            is_trench,
            is_measure,
            is_draw_tool,
            is_select_tool,
            is_style,
        } = input;
        if is_trench {
            let (trench_cnt, trench_area) = crate::trench_place::placed_trench_totals(self);
            let survey_area: f64 = self.trench_survey_area_m2().max(1.0);
            let ratio_pct = (trench_area / survey_area * 100.0).clamp(0.0, 100.0);
            let shape_lbl = if self.modals.trench_shape.arm_bend().is_some() {
                self.modals.trench_shape.label_ko()
            } else {
                self.modals.trench_length.label_ko()
            };
            egui::Frame::NONE
                .fill(Color32::from_rgb(225, 240, 218))
                .stroke(Stroke::new(1.0, Color32::from_rgb(145, 195, 138)))
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let _ = ui.small_button("II");
                        ui.colored_label(Color32::from_rgb(22, 138, 42), "✔");
                        ui.label(
                            egui::RichText::new(format!(
                                "시굴격자: {shape_lbl} 시굴격자 {trench_cnt}개 · 총 {trench_area:.2}m² · 조사구역의 {ratio_pct:.1}% (시굴 기준 10%)"
                            ))
                            .size(12.0)
                            .strong(),
                        );
                    });
                });
        }

        let avail_sz = Vec2::new(
            ui.available_width(),
            (tab_clip.bottom() - ui.cursor().top()).max(120.0),
        );
        let (rect, response) =
            ui.allocate_exact_size(avail_sz, egui::Sense::click_and_drag());
        self.home_map.viewport.screen_size_px =
            [f64::from(rect.width()), f64::from(rect.height())];
        self.apply_pending_align_view(ctx);
        let hover_world = response.hover_pos().filter(|c| rect.contains(*c)).map(|hp| s2w(rect, &self.home_map.viewport, hp));
        let mut flags = MapToolFlags { is_trench, is_measure, is_draw_tool, is_select_tool, is_style, effective_tool: self.active_tool, cursor_world: hover_world };
        let rail_guide = self.map_guide_band_spec(flags).is_some();
        let modal_blocks = self.modal_window_open() || self.home_map.section_split_open;
        let dragging_select = self.home_map.held_vertex.is_some() || self.home_map.select_box.is_some();
        let rail_pointer = !modal_blocks && !dragging_select && self.handle_map_opacity_pointer(ui, rect.intersect(tab_clip), rail_guide);
        // Qt: a press on the canvas gives it the keyboard focus, so Delete is the map's again.
        if !rail_pointer && !modal_blocks && response.is_pointer_button_down_on() {
            self.home_map.legend_focus = false;
        }

        // C++ 은 그리기 줄을 열어도 도구가 이동 그대로다 — 그릴 대상을 눌러야 그리기 도구가 켜진다.
        let effective_tool = self.active_tool;
        if !modal_blocks && !rail_pointer {
            if let Some(wxy) = hover_world {
                self.home_map.cursor_world_xy = wxy;
                self.home_map.cursor_seen = true;
            }
        }
        self.update_map_snap_hover(effective_tool, (!modal_blocks && !rail_pointer).then_some(hover_world).flatten());
        flags.cursor_world = hover_world.map(|w| self.home_map.snap_hit.map_or(w, |h| h.point));
        let paused = !self.map_rendering_enabled;
        if paused || self.modal_window_open() {
            self.home_map.held_vertex = None;
            self.home_map.select_box = None;
            self.home_map.select_menu_open = false;
            self.map_context_menu_open = false;
            self.map_menu_sub_open = false;
        }
        let capture = rail_pointer || modal_blocks || paused || self.handle_align_map_input(ui, &response, rect);
        let capture = capture || self.handle_polygon_capture_input(ui, &response, rect);
        // A held handle of the selected shape: the map does not pan and the click selects nothing new.
        let capture = capture || self.handle_vertex_handles(ui, &response, rect);
        // A drag on bare map in 「도형선택」 draws the selection box.
        let capture = capture || self.handle_select_box(ui, &response, rect);
        if !modal_blocks && !rail_pointer && !paused && response.hovered() {
            crate::map_wheel_zoom::apply_map_wheel_zoom(
                ui,
                rect,
                response.hover_pos(),
                self.map_wheel_block_reason(),
                &mut self.home_map.viewport,
            );
        }
        let capture_owns_drag = (capture || effective_tool == MapToolKind::Select || modal_blocks)
            && response.dragged_by(egui::PointerButton::Primary);
        if !modal_blocks && response.dragged() && !capture_owns_drag && !rail_pointer && !paused {
            let d = response.drag_delta();
            self.home_map
                .viewport
                .pan_by_pixels(f64::from(d.x), f64::from(d.y));
        }
        if !capture && !modal_blocks && response.clicked() {
            if let Some(cp) = response.interact_pointer_pos() {
                let wxy = s2w(rect, &self.home_map.viewport, cp);
                match effective_tool {
                    // Polygon, line, and point capture are handled by handle_polygon_capture_input
                    // (target/cpp-ref/src/app/KaCaptureMapTool.cpp:260-314).
                    MapToolKind::Measure => {
                        let hit = self.resolve_map_snap(wxy);
                        let pt = hit.map_or(wxy, |h| h.point);
                        self.home_map.snap_hit = hit;
                        self.home_map.cad.push_measure_point(pt, hit.is_some(), &mut self.home_map.scene);
                    }
                    MapToolKind::TrenchPlace => {
                        let len_m = self.modals.trench_length.meters();
                        let ring_5 = strata_geo::trench_grid::create_trench_rectangle_polygon(
                            wxy,
                            2.0,
                            len_m,
                            self.modals.trench_azimuth_deg,
                        );
                        let next_no = self.home_map.real_survey.trenches.len() + 1;
                        let name = format!("Tr-{next_no}");
                        let area_m2 = 2.0 * len_m;
                        self.home_map
                            .real_survey
                            .trenches
                            .push(crate::real_survey::RealTrenchPoly {
                                name: name.clone(),
                                ring: ring_5.0,
                                area_m2,
                                center: wxy,
                            });
                        self.is_dirty = true;
                        self.home_map.draw_guide_message = Some(format!(
                            "시굴격자 {name} ({area_m2:.1} m²)을(를) 배치했습니다 — 화살표 키(Shift: 1 m)로 미세 이동할 수 있습니다."
                        ));
                    }
                    // 도형선택은 열어 둔 조사 표에서 C++ FeaturePick 차례로 고른다(feature_pick.rs). 못 고르면 Rust 의
                    // 메모리 시굴격자(아직 표가 아님)를 본다.
                    MapToolKind::Select if self.select_at_with(wxy, [cp.x, cp.y], ui.input(|i| i.modifiers.shift)) => {}
                    MapToolKind::Select | MapToolKind::Pan => {
                        let mpp = self.home_map.viewport.meters_per_pixel;
                        if let Some((idx, tr)) = self
                            .home_map
                            .real_survey
                            .trenches
                            .iter()
                            .enumerate()
                            .find(|(_, t)| {
                                let min_x = t
                                    .ring
                                    .iter()
                                    .map(|p| p[0])
                                    .fold(f64::INFINITY, f64::min);
                                let max_x = t
                                    .ring
                                    .iter()
                                    .map(|p| p[0])
                                    .fold(f64::NEG_INFINITY, f64::max);
                                let min_y = t
                                    .ring
                                    .iter()
                                    .map(|p| p[1])
                                    .fold(f64::INFINITY, f64::min);
                                let max_y = t
                                    .ring
                                    .iter()
                                    .map(|p| p[1])
                                    .fold(f64::NEG_INFINITY, f64::max);
                                strata_canvas2d::canvas_painter::perform_canvas_hit_test_10px(
                                    Some(([min_x, min_y], [max_x, max_y], 1)),
                                    None,
                                    wxy,
                                    mpp,
                                    10.0,
                                )
                                .has_hit
                            })
                        {
                            let tr_name = tr.name.clone();
                            let tr_area = tr.area_m2;
                            self.home_map.selected_feature_idx = Some(0);
                            self.right_inspector.selected_layer_key =
                                Some("시굴격자".to_owned());
                            self.home_map.draw_guide_message = Some(format!(
                                "도형 선택: 시굴격자 #{idx} ({tr_name}, {tr_area:.1} m²) — 화살표 키(0.1 m) 또는 Shift+화살표(1.0 m)로 이동"
                            ));
                        } else {
                            self.home_map.selected_feature_idx = None;
                        }
                    }
                    _ => {}
                }
            }
        }
        if !capture && !modal_blocks && response.secondary_clicked() {
            // Suppress context menu while measure or capture tool is active
            // (target/cpp-ref/src/app/MainWindowContextMenus.cpp:163-166).
            if effective_tool == MapToolKind::Measure {
                let _ = self.home_map.cad.on_right_click(effective_tool, &mut self.home_map.scene);
            } else if !self.capture_active() {
                // Route all Select right-clicks through CM3 select_context_menu (KaFeatureSelectTool.cpp:276-420).
                if let Some(pos) = response.interact_pointer_pos() {
                    let wxy = s2w(rect, &self.home_map.viewport, pos);
                    self.map_context_menu_open = true;
                    self.map_context_menu_pos = [pos.x, pos.y];
                    self.map_context_menu_world = wxy;
                }
            }
        }

        let rect = rect.intersect(tab_clip);
        let p = ui.painter_at(rect);
        // MainWindow.cpp:512 setCanvasColor(canvasNeutral) — KaTheme.cpp:75 흰색. 지도는 그림이라 테마·
        // 레이어 밝기와 상관없이 언제나 흰 바탕이다(KaThemeColors.cpp:152).
        p.rect_filled(rect, 0.0, Color32::WHITE);

        if self.map_rendering_enabled {
            // 배경지도 타일(위성·일반도). C++ 은 QGIS 가 그리지만 Rust 는 직접 받아 칠한다.
            {
                let _perf = crate::perf_recorder::begin_part(crate::perf_recorder::PerfPart::BackgroundTiles);
                self.paint_basemap_layer(ctx, &p, rect);
                self.paint_reference_tile_layers(ctx, &p, rect);
            }
            {
                let _perf = crate::perf_recorder::begin_part(crate::perf_recorder::PerfPart::CadastralTiles);
                self.paint_cadastral_layer(ctx, &p, rect);
            }
            // Aligned user pictures paint above basemap & cadastral tiles (`MainWindowAlign.cpp:653-664`),
            // matching Drawing Studio and PDF backdrop order (`gui_tab_drawing_refs.rs`).
            self.paint_picture_layers(ctx, &p, rect);
            self.paint_reference_vector_layers(ctx, &p, rect);
            self.paint_gyeongju_heritage_canvas(ctx, &p, rect, is_trench || is_measure || is_style);
            self.paint_selected_shape(&p, rect);
            self.paint_vertex_handles(&p, rect);
            self.paint_select_box(&p);
            self.paint_polygon_sketch(&p, rect, response.hover_pos());
            self.paint_align_marks(&p, rect);
        } else {
            self.basemap_tiles_painted = 0;
            self.paint_map_render_paused(&p, rect);
        }
        self.paint_map_hud(ui, &p, rect, flags);
        self.paint_map_overlays(ctx, ui, &p, rect);
        self.render_merge_ask(ctx);
        ui.add_enabled_ui(!modal_blocks, |ui| self.paint_map_opacity_rail(ctx, ui, &p, rect, rail_guide));
    }
}
