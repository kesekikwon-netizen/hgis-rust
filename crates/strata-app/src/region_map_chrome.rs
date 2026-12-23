//! Breadcrumb navigation bar, offline grid fallback, and item list conversion helpers
//! for `region_map_paint.rs`.

use eframe::egui::{self, RichText, Stroke, Vec2};
use strata_net::address_search::KoreaRegionCatalog;
use strata_net::vworld_client::AdminBoundaryFeature;

use crate::gui_theme_fonts::ui_colors;
use crate::ribbon::RegionMapLevel;

use super::{AdminListItem, RegionMapAction};

pub(super) fn items_from_features(features: &[AdminBoundaryFeature], level: RegionMapLevel) -> Vec<AdminListItem> {
    let mut items: Vec<AdminListItem> = features
        .iter()
        .map(|f| {
            let drills = match level {
                RegionMapLevel::Nation | RegionMapLevel::Sido => true,
                RegionMapLevel::Sigungu => f.name.ends_with('읍') || f.name.ends_with('면'),
                RegionMapLevel::Emd => false,
            };
            AdminListItem {
                display_name: f.name.clone(),
                match_name: f.name.clone(),
                short_name: f.short_name.clone(),
                code: f.code.clone(),
                bbox: Some(f.bbox_wgs84),
                polygons: f.polygons.clone(),
                drills_deeper: drills,
            }
        })
        .collect();
    if level != RegionMapLevel::Nation {
        items.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    }
    items
}

pub(super) fn paint_name_grid_fallback(
    ui: &mut egui::Ui,
    names: &[String],
    selected: &str,
    map_size: Vec2,
    empty_hint: &str,
) -> Option<String> {
    let mut picked = None;
    egui::Frame::NONE
        .fill(ui_colors::desk())
        .stroke(Stroke::new(1.0, ui_colors::border()))
        .corner_radius(ui_colors::RADIUS_CTRL)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_size(map_size - Vec2::splat(16.0));
            ui.set_max_size(map_size - Vec2::splat(16.0));
            if names.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(empty_hint).size(11.0).color(ui_colors::ink_muted()));
                });
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("ka_region_fallback_grid")
                .max_height(map_size.y - 18.0)
                .show(ui, |ui| {
                    let cols = if map_size.x >= 380.0 { 4_usize } else { 3_usize };
                    let gap = 5.0_f32;
                    let cell_w = ((map_size.x - 28.0 - gap * (cols as f32 - 1.0)) / cols as f32).max(64.0);
                    for chunk in names.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for name in chunk {
                                let mut btn = egui::Button::new(RichText::new(name).size(11.0))
                                    .wrap_mode(egui::TextWrapMode::Truncate)
                                    .corner_radius(ui_colors::RADIUS_MARK)
                                    .min_size(Vec2::new(cell_w, 24.0));
                                if name == selected {
                                    btn = btn.fill(ui_colors::gold_wash()).stroke(Stroke::new(1.0, ui_colors::gold_solid()));
                                }
                                if ui.add(btn).on_hover_text(name).clicked() {
                                    picked = Some(name.clone());
                                }
                            }
                        });
                        ui.add_space(4.0);
                    }
                });
        });
    picked
}

pub(super) fn paint_breadcrumb(
    ui: &mut egui::Ui,
    level: RegionMapLevel,
    selected_sido: &str,
    city_input: &str,
    selected_emd: &str,
) -> Option<RegionMapAction> {
    let mut action = None;
    let is_sejong = KoreaRegionCatalog::canonical_sido(selected_sido) == "세종특별자치시";
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if level != RegionMapLevel::Nation {
            let back = ui.add(
                egui::Button::new(RichText::new("← 뒤로").size(10.5).color(ui_colors::ink()))
                    .corner_radius(ui_colors::RADIUS_MARK)
                    .min_size(Vec2::new(48.0, 20.0)),
            );
            if back.clicked() {
                action = Some(match level {
                    RegionMapLevel::Nation | RegionMapLevel::Sido => RegionMapAction::BackToNation,
                    RegionMapLevel::Sigungu if is_sejong => RegionMapAction::BackToNation,
                    RegionMapLevel::Sigungu => RegionMapAction::BackToSido,
                    RegionMapLevel::Emd => RegionMapAction::BackToSigungu,
                });
            }
            ui.add_space(2.0);
        }
        let nation_col = if level == RegionMapLevel::Nation { ui_colors::gold_bright() } else { ui_colors::ink_muted() };
        if ui.add(egui::Button::new(RichText::new("전국").size(11.0).color(nation_col)).frame(false)).clicked() {
            action = Some(RegionMapAction::BackToNation);
        }
        if !selected_sido.trim().is_empty() && level != RegionMapLevel::Nation {
            ui.label(RichText::new("›").size(11.0).color(ui_colors::ink_muted()));
            let col = if level == RegionMapLevel::Sido || (is_sejong && level == RegionMapLevel::Sigungu) {
                ui_colors::gold_bright()
            } else {
                ui_colors::ink_muted()
            };
            if ui.add(egui::Button::new(RichText::new(selected_sido).size(11.0).color(col)).frame(false)).clicked() {
                action = Some(if is_sejong { RegionMapAction::BackToSigungu } else { RegionMapAction::BackToSido });
            }
        }
        if !is_sejong && !city_input.trim().is_empty() && matches!(level, RegionMapLevel::Sigungu | RegionMapLevel::Emd) {
            ui.label(RichText::new("›").size(11.0).color(ui_colors::ink_muted()));
            let col = if level == RegionMapLevel::Sigungu { ui_colors::gold_bright() } else { ui_colors::ink_muted() };
            if ui.add(egui::Button::new(RichText::new(city_input).size(11.0).color(col)).frame(false)).clicked() {
                action = Some(RegionMapAction::BackToSigungu);
            }
        }
        if !selected_emd.trim().is_empty() && level == RegionMapLevel::Emd {
            ui.label(RichText::new("›").size(11.0).color(ui_colors::ink_muted()));
            ui.label(RichText::new(selected_emd).size(11.0).strong().color(ui_colors::gold_bright()));
        }
    });
    action
}
