//! 리본 우클릭 팝업 메뉴(앞부분) — DEM·토양·지적도·지형도·옛 지도.

use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};

use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;
use crate::gui_theme_fonts::ui_colors;

#[path = "soil_local_import.rs"]
mod soil_local_import;

pub(super) fn menu_popup_frame(ctx: &egui::Context) -> egui::Frame {
    ui_colors::active_window_frame(&ctx.global_style())
        .fill(ui_colors::surface())
        .corner_radius(ui_colors::RADIUS_CTRL)
        .inner_margin(egui::Margin::symmetric(8, 8))
}

/// Paints a single Ash-Gold popup menu row with live hover/press states and AccessKit label.
pub(super) fn paint_popup_menu_row(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    font_pt: f32,
    label: &str,
    enabled: bool,
    tip: Option<&str>,
) -> bool {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let pressed = enabled && response.is_pointer_button_down_on();
    let hovered = enabled && response.hovered();
    let (fill, fg) = if !enabled {
        (Color32::TRANSPARENT, ui_colors::ink_disabled())
    } else if pressed {
        (ui_colors::gold_wash(), ui_colors::gold_bright())
    } else if hovered {
        (ui_colors::hover(), ui_colors::ink())
    } else {
        (Color32::TRANSPARENT, ui_colors::ink())
    };
    let p = ui.painter_at(rect);
    if pressed {
        p.rect(rect, ui_colors::RADIUS_MARK, fill, Stroke::new(1.0, ui_colors::gold_bright()), egui::StrokeKind::Inside);
    } else if fill != Color32::TRANSPARENT {
        p.rect_filled(rect, ui_colors::RADIUS_MARK, fill);
    }
    p.text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(font_pt),
        fg,
    );
    let response = match tip.filter(|t| !t.is_empty()) {
        Some(t) if enabled => response.on_hover_text(t),
        Some(t) => response.on_hover_text(t).on_disabled_hover_text(t),
        None => response,
    };
    enabled && response.clicked()
}

impl StrataAppState {
    /// 팝업 메뉴를 그린다. 항목을 고르면 닫고 실제 동작을 실행한다.
    pub(crate) fn render_ribbon_context_menus(&mut self, ctx: &egui::Context) {
        let anchor = self.ribbon.context_menu_anchor;
        let mut old_map_rect = None;
        // ── DEM (5항목, MainWindowChrome.cpp:215-223)
        if self.ribbon.dem_menu_open {
            let mut picked: Option<&'static str> = None;
            egui::Window::new("ka_dem_menu")
                .title_bar(false)
                .resizable(false)
                .fixed_pos(anchor)
                .frame(menu_popup_frame(ctx))
                .show(ctx, |ui| {
                    const ITEMS: [&str; 5] = [
                        "국토지리정보원 계정 설정·자동 다운로드…",
                        "국토지리원 DEM 불러오기(.img)…",
                        "DEM 파일로 음영 만들기…",
                        "DEM 표현…",
                        "측량점으로 등고선…",
                    ];
                    for item in ITEMS {
                        if paint_popup_menu_row(ui, 330.0, 24.0, ui_colors::TYPE_LABEL, item, true, None) {
                            picked = Some(item);
                        }
                    }
                });
            if let Some(item) = picked {
                self.ribbon.dem_menu_open = false;
                self.run_dem_menu_action(item);
            }
        }
        // ── 토양 (2항목, MainWindowRibbon.cpp:447-452)
        if self.ribbon.soil_menu_open {
            let mut picked: Option<&'static str> = None;
            egui::Window::new("ka_soil_menu")
                .title_bar(false)
                .resizable(false)
                .fixed_pos(anchor)
                .frame(menu_popup_frame(ctx))
                .show(ctx, |ui| {
                    for item in [
                        "분포지형 내려받기 — 현재 화면 범위",
                        "토양도 파일 불러오기(SHP·GPKG)",
                    ] {
                        if paint_popup_menu_row(ui, 250.0, 24.0, ui_colors::TYPE_LABEL, item, true, None) {
                            picked = Some(item);
                        }
                    }
                });
            if let Some(item) = picked {
                self.ribbon.soil_menu_open = false;
                // MainWindowRibbon.cpp:447-452: first row downloads NAAS soil terrain, second picks a local SHP/GPKG.
                if item == "토양도 파일 불러오기(SHP·GPKG)" {
                    self.pick_local_soil_file();
                } else {
                    self.request_reference_map_download(&crate::ref_vector::map::SOIL);
                }
            }
        }
        // ── 지적 (2항목, MainWindowRibbon.cpp:477-478)
        if self.ribbon.cadastral_menu_open {
            let mut picked: Option<&'static str> = None;
            egui::Window::new("ka_cadastral_menu")
                .title_bar(false)
                .resizable(false)
                .fixed_pos(anchor)
                .frame(menu_popup_frame(ctx))
                .show(ctx, |ui| {
                    for item in ["VWorld 계정 설정", "선 색·지번 표시"] {
                        if paint_popup_menu_row(ui, 190.0, 24.0, ui_colors::TYPE_LABEL, item, true, None) {
                            picked = Some(item);
                        }
                    }
                });
            if let Some(item) = picked {
                self.ribbon.cadastral_menu_open = false;
                if item.contains("계정") {
                    self.modals.active = Some(ActiveModalDialog::AccountSettings);
                } else {
                    self.open_cadastral_style();
                }
            }
        }
        // ── 수치지형 (2항목, MainWindowRibbon.cpp:391-392)
        if self.ribbon.topo_menu_open {
            let mut picked: Option<&'static str> = None;
            egui::Window::new("ka_topo_menu")
                .title_bar(false)
                .resizable(false)
                .fixed_pos(anchor)
                .frame(menu_popup_frame(ctx))
                .show(ctx, |ui| {
                    for item in ["국토지리정보원에서 내려받기…", "받아 둔 수치지형도 폴더…"]
                    {
                        if paint_popup_menu_row(ui, 230.0, 24.0, ui_colors::TYPE_LABEL, item, true, None) {
                            picked = Some(item);
                        }
                    }
                });
            if let Some(item) = picked {
                self.ribbon.topo_menu_open = false;
                // MainWindowRibbon.cpp:391-392 — the first row is the button itself, the second opens
                // sheets that are already on this PC.
                if item == "국토지리정보원에서 내려받기…" {
                    self.open_topographic_download();
                } else {
                    self.modals.active = Some(ActiveModalDialog::TopographicImport);
                }
            }
        }
        // ── 옛 지도 (2항목, MainWindowRibbon.cpp:492-500 & 12-oldmap.png / 14-drawing.png)
        if self.ribbon.old_map_menu_open {
            let mut picked: Option<&'static str> = None;
            // target/cpp-ref/src/app/MainWindowRibbon.cpp:490: QMenu owns outside presses until dismissal.
            let id = egui::Id::unique("ka_old_map_menu");
            let area = egui::Area::new(id).kind(egui::UiKind::Modal).sense(egui::Sense::hover()).fixed_pos(anchor).order(egui::Order::Foreground);
            let history_key_ready = !(self.history_gis_key_reader)().trim().is_empty();
            let shown = egui::Modal::new(id)
                .area(area)
                .backdrop_color(Color32::TRANSPARENT)
                .frame(menu_popup_frame(ctx))
                .show(ctx, |ui| {
                    for item in ["▤  대동여지도", "▤  1919 조선지형도 1:5만"] {
                        let (tip, enabled) = if item.contains("1919") {
                            // MainWindow.cpp:1425-1436 updateHistoricalMapButtons.
                            crate::ref_tile_layers::history::history_1919_menu(history_key_ready)
                        } else {
                            ("", true)
                        };
                        if paint_popup_menu_row(ui, 196.0, 26.0, 12.5, item, enabled, Some(tip)) {
                            picked = Some(item);
                        }
                    }
                });
            old_map_rect = Some(shown.response.rect);
            if let Some(item) = picked {
                self.ribbon.old_map_menu_open = false;
                self.active_tab = MainTab::Map;
                if item.contains("1919") {
                    // MainWindowRibbon.cpp:496-498 → MainWindow::addHistoryGisMap1919 (MainWindowOffline.cpp:467-477).
                    self.add_history_map_1919();
                } else {
                    // MainWindowRibbon.cpp:493-494 → MainWindow::addDaedongyeojidoMap (MainWindowOffline.cpp:456-465).
                    self.add_reference_tile_layer(&crate::ref_tile_layers::DAEDONGYEOJIDO);
                }
            }
        }
        self.render_ribbon_context_menus_b(ctx, anchor, old_map_rect);
    }
}
