//! 리본 칩·배경 알약 그리기 — C++ `KaBeginnerRibbon`·`KaRibbonChip` 대응.
//! 평상시 아이콘은 사각 테두리 없이 화면 위에 가볍게 떠 있는 느낌으로 그리고,
//! 마우스가 올라가거나 눌리거나 활성 상태일 때만 둥근 프레임이 나타난다.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::app_state::{MainTab, StrataAppState};
use crate::gui_theme_fonts::ui_colors;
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
    let shadow = Color32::from_black_alpha(if lifted { 42 } else { 28 });
    paint_ribbon_icon(painter, rect.translate(Vec2::new(0.0, shadow_dy)), label, shadow);
    paint_ribbon_icon(painter, rect.translate(Vec2::new(0.0, lift_dy)), label, ink);
}

impl StrataAppState {
    #[cfg(test)]
    pub(crate) fn draw_ribbon_chip(
        &self,
        ui: &mut egui::Ui,
        label: &str,
        muted: bool,
        highlight_save: bool,
        dark_active: bool,
        warm_active: bool,
    ) -> (bool, bool) {
        self.draw_ribbon_chip_state(ui, label, muted, highlight_save, dark_active || warm_active)
    }

    pub(crate) fn draw_ribbon_chip_state(
        &self,
        ui: &mut egui::Ui,
        label: &str,
        muted: bool,
        highlight_save: bool,
        active: bool,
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
        let is_active = !muted && (highlight_save || active);
        let icon_rect = if is_pressed {
            icon_box.translate(Vec2::new(0.0, 0.8))
        } else {
            icon_box
        };
        // Ash-Gold ribbon chip state hierarchy (`Strata_잿빛_황금_단일테마_전환_계획서.md` §3, §4 THEME-2).
        if muted {
            paint_ribbon_icon(&p, icon_rect, label, ui_colors::ink_disabled());
        } else if is_active {
            let bg = if is_pressed {
                ui_colors::gold_deep()
            } else if is_hovered {
                ui_colors::gold_hover()
            } else {
                ui_colors::gold_solid()
            };
            p.rect_filled(
                icon_rect.translate(Vec2::new(0.0, if is_pressed { 0.8 } else { 2.0 })),
                corner,
                Color32::from_black_alpha(if is_pressed { 16 } else { 32 }),
            );
            p.rect(
                icon_rect,
                corner,
                bg,
                Stroke::new(1.5, ui_colors::gold_bright()),
                egui::StrokeKind::Inside,
            );
            // Flat dark ink (`gold_ink` #111114) on gold tile: WCAG AAA 8.44:1, never white.
            paint_ribbon_icon(&p, icon_rect, label, ui_colors::gold_ink());
            if highlight_save {
                let inset = (corner * 0.55).max(5.5) + 1.5;
                let dot_pos = Pos2::new(icon_rect.right() - inset, icon_rect.top() + inset);
                p.circle_filled(dot_pos, 4.2, ui_colors::chrome());
                p.circle_filled(dot_pos, 2.8, ui_colors::gold_bright());
            }
        } else if is_pressed {
            p.rect_filled(
                icon_rect.translate(Vec2::new(0.0, 0.8)),
                corner,
                Color32::from_black_alpha(16),
            );
            p.rect(
                icon_rect,
                corner,
                ui_colors::gold_wash(),
                Stroke::new(1.0, ui_colors::gold_bright()),
                egui::StrokeKind::Inside,
            );
            paint_floating_ribbon_icon(&p, icon_rect, label, ui_colors::gold_bright(), false);
        } else if is_hovered {
            p.rect_filled(
                icon_rect.translate(Vec2::new(0.0, 2.0)),
                corner,
                Color32::from_black_alpha(24),
            );
            p.rect(
                icon_rect,
                corner,
                ui_colors::tile(),
                Stroke::new(1.0, ui_colors::border_strong()),
                egui::StrokeKind::Inside,
            );
            paint_floating_ribbon_icon(&p, icon_rect, label, ui_colors::ink(), true);
        } else {
            paint_floating_ribbon_icon(&p, icon_rect, label, ui_colors::glyph_idle(), false);
        }
        let txt_col = if muted {
            ui_colors::ink_disabled()
        } else if is_active || is_pressed {
            ui_colors::gold_bright()
        } else if is_hovered {
            ui_colors::ink()
        } else {
            ui_colors::glyph_idle()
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
