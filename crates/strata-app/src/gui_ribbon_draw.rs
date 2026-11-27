//! 리본 칩·배경 알약 그리기 — C++ `KaBeginnerRibbon`·`KaRibbonChip` 대응.
//! 평상시 아이콘은 사각 테두리 없이 화면 위에 가볍게 떠 있는 느낌으로 그리고,
//! 마우스가 올라가거나 눌리거나 활성 상태일 때만 둥근 프레임이 나타난다.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::app_state::{MainTab, StrataAppState};
use crate::ribbon_icons::{cpp_icon_id, cpp_ribbon_tooltip, paint_ribbon_icon};

/// C++ `BasemapDsm.h:21` `copernicusTitle()` = `지표모델(DSM) 30m · Copernicus`.
/// Rust 범례(`gui_layer_panel.rs`)는 이 이름을 `지표모델(DSM) 30m · Coperni...` 로 줄여
/// 쓰므로 DEM 토글은 두 키를 함께 맞춘다.
pub(crate) const DEM_LEGEND_KEY: &str = "지표모델(DSM) 30m · Coperni...";
/// Tooltip for map-tab-only ribbon actions when another tab is active
/// (`target/cpp-ref/src/app/KaShellUi.cpp:74-78` `mapTabOnlyReason()`).
pub(crate) const MAP_TAB_ONLY_TOOLTIP: &str = "「지도」 탭에서 쓸 수 있습니다. 지도 탭으로 옮긴 뒤 누르세요.";

/// Chips deferred until their order lands: drawn muted, hover = deferred text, click does nothing.
/// R7 (`GeoTIFF`) is now wired on the Map tab.
pub(crate) fn deferred_ribbon_tooltip(_label: &str) -> Option<&'static str> {
    None
}

/// Returns the map-tab-only disabled tooltip when a Map-only ribbon chip is viewed on another tab
/// (`target/cpp-ref/src/app/MainWindowRibbon.cpp:566-573`).
pub(crate) fn map_tab_only_ribbon_tooltip(label: &str, active_tab: MainTab) -> Option<&'static str> {
    (label == "GeoTIFF" && active_tab != MainTab::Map).then_some(MAP_TAB_ONLY_TOOLTIP)
}

/// Paints a ribbon glyph with a subtle 2-layer drop shadow so it floats cleanly above the bar.
fn paint_floating_ribbon_icon(
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    ink: Color32,
    lifted: bool,
) {
    if let Some(id) = cpp_icon_id(label) {
        let glyph_side = rect.width().min(rect.height()) * crate::svg_path_paint::GLYPH_RATIO;
        let glyph_rect = Rect::from_center_size(rect.center(), Vec2::splat(glyph_side));
        if crate::svg_path_paint::paint_floating_svg_icon(painter, glyph_rect, id, ink, lifted) {
            return;
        }
    }
    let shadow_dy = if lifted { 2.0 } else { 1.2 };
    let lift_dy = if lifted { -1.2 } else { -0.3 };
    let shadow = Color32::from_rgba_unmultiplied(32, 30, 26, if lifted { 42 } else { 28 });
    paint_ribbon_icon(painter, rect.translate(Vec2::new(0.0, shadow_dy)), label, shadow);
    paint_ribbon_icon(painter, rect.translate(Vec2::new(0.0, lift_dy)), label, ink);
}

impl StrataAppState {
    pub(crate) fn draw_ribbon_chip(
        &self,
        ui: &mut egui::Ui,
        label: &str,
        muted: bool,
        highlight_save: bool,
        dark_active: bool,
        warm_active: bool,
    ) -> (bool, bool) {
        let target_rect = ui.max_rect();
        let (_, resp) = ui.allocate_exact_size(target_rect.size(), egui::Sense::click());
        let rect = target_rect;
        let p = ui.painter_at(rect);
        // KaBeginnerRibbon.cpp:229-250 — 창 너비에 맞춰 tile 크기를 32..56 범위에서 결정.
        let tile_side = (rect.width() - 6.0).min(rect.height() - 28.0).clamp(26.0, 56.0);
        let icon_box = Rect::from_min_size(
            Pos2::new(rect.center().x - tile_side * 0.5, rect.top() + 3.0),
            Vec2::new(tile_side, tile_side),
        );
        let corner = tile_side * 0.25;
        let is_hovered =
            resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_none_or(|pos| rect.contains(pos));
        let is_pressed = resp.is_pointer_button_down_on();
        let lifted = (is_hovered || dark_active || warm_active || highlight_save) && !is_pressed;
        let icon_rect = if is_pressed {
            icon_box.translate(Vec2::new(0.0, 0.8))
        } else {
            icon_box
        };
        let paper = self.display_options.paper_look;
        if highlight_save {
            let strong_bg = if paper {
                Color32::from_rgb(0xB5, 0x57, 0x3A)
            } else {
                Color32::from_rgb(0x20, 0x6C, 0xB0)
            };
            p.rect_filled(icon_rect.translate(Vec2::new(0.0, 2.0)), corner, Color32::from_black_alpha(26));
            p.rect_filled(icon_rect, corner, strong_bg);
            paint_floating_ribbon_icon(&p, icon_rect, label, Color32::WHITE, lifted);
            p.circle_filled(Pos2::new(icon_rect.right() - 5.5, icon_rect.top() + 5.5), 4.2, Color32::WHITE);
            p.circle_filled(
                Pos2::new(icon_rect.right() - 5.5, icon_rect.top() + 5.5),
                2.8,
                Color32::from_rgb(0xF2, 0xA3, 0x3A),
            );
        } else if dark_active {
            let (on_bg, on_fg) = if paper {
                (Color32::from_rgb(0x30, 0x30, 0x2E), Color32::from_rgb(0xFA, 0xF9, 0xF5))
            } else {
                (Color32::from_rgb(0xE0, 0xEC, 0xF8), Color32::from_rgb(0x10, 0x50, 0x88))
            };
            p.rect_filled(icon_rect.translate(Vec2::new(0.0, 2.0)), corner, Color32::from_black_alpha(28));
            p.rect_filled(icon_rect, corner, on_bg);
            if !paper {
                p.rect_stroke(
                    icon_rect,
                    corner,
                    Stroke::new(1.5, Color32::from_rgb(0x1A, 0x68, 0xB0)),
                    egui::StrokeKind::Inside,
                );
            }
            paint_floating_ribbon_icon(&p, icon_rect, label, on_fg, lifted);
        } else {
            // KaThemePaper.cpp:60-70 vs KaTheme.cpp:105-113
            let stroke_col = if muted {
                if paper {
                    Color32::from_rgb(0x9E, 0x9D, 0x98)
                } else {
                    Color32::from_rgb(0x8F, 0x98, 0xA3)
                }
            } else if warm_active {
                if paper {
                    Color32::from_rgb(0x14, 0x14, 0x13)
                } else {
                    Color32::from_rgb(0x10, 0x50, 0x88)
                }
            } else if paper {
                Color32::from_rgb(0x30, 0x30, 0x2E)
            } else {
                Color32::from_rgb(0x2B, 0x48, 0x58)
            };
            if warm_active || is_hovered || is_pressed {
                let bg = if warm_active {
                    if paper {
                        Color32::from_rgb(0xE3, 0xDA, 0xCC)
                    } else {
                        Color32::from_rgb(0xE0, 0xEC, 0xF8)
                    }
                } else if is_pressed {
                    if paper {
                        Color32::from_rgb(0xE2, 0xDF, 0xD4)
                    } else {
                        Color32::from_rgb(0xCF, 0xDA, 0xE2)
                    }
                } else if paper {
                    Color32::from_rgb(0xEE, 0xEC, 0xE3)
                } else {
                    Color32::from_rgb(0xDF, 0xE7, 0xEC)
                };
                let border_col = if warm_active {
                    if paper {
                        Color32::from_rgb(0xB0, 0xAE, 0xA5)
                    } else {
                        Color32::from_rgb(0x1A, 0x68, 0xB0)
                    }
                } else if paper {
                    Color32::from_rgb(0xC8, 0xC5, 0xBA)
                } else {
                    Color32::from_rgb(0xA6, 0xB8, 0xC4)
                };
                let bw = if warm_active {
                    (tile_side * 2.0 / 32.0).max(1.0)
                } else {
                    1.0
                };
                p.rect_filled(
                    icon_rect.translate(Vec2::new(0.0, if is_pressed { 0.8 } else { 2.0 })),
                    corner,
                    Color32::from_black_alpha(if is_pressed { 12 } else { 20 }),
                );
                p.rect_filled(icon_rect, corner, bg);
                p.rect_stroke(icon_rect, corner, Stroke::new(bw, border_col), egui::StrokeKind::Inside);
            }
            paint_floating_ribbon_icon(&p, icon_rect, label, stroke_col, lifted);
        }
        let txt_col = if muted {
            Color32::from_rgb(0x9E, 0x9D, 0x98)
        } else {
            Color32::from_rgb(0x14, 0x14, 0x13)
        };
        p.text(
            Pos2::new(rect.center().x, rect.top() + tile_side + 15.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(12.5),
            txt_col,
        );
        let resp = resp.on_hover_text(
            deferred_ribbon_tooltip(label)
                .or_else(|| map_tab_only_ribbon_tooltip(label, self.active_tab))
                .unwrap_or_else(|| cpp_ribbon_tooltip(label)),
        );
        let clicked = resp.clicked() && resp.interact_pointer_pos().is_none_or(|pos| rect.contains(pos));
        let secondary = resp.secondary_clicked();
        (clicked, secondary)
    }
}
