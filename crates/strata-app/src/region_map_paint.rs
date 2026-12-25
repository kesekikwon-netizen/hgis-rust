//! Interactive 4-level Korea administrative boundary map widget inside the `지역` popup
//! (`전국 → 시·도 → 시·군·구 → 읍·면 → 리`), returning both map actions and the single-source
//! list of items for the synced right-hand filterable pane.

use eframe::egui::{self, RichText, Vec2};
use strata_net::address_search::KoreaRegionCatalog;

use crate::gui_theme_fonts::ui_colors;
use crate::ribbon::RegionMapLevel;

use super::region_map_worker::{
    cached_boundaries_with_rev, clear_error_for, emd_cache_key, is_known_empty, loader_status,
    ri_cache_key, sigungu_cache_key,
};

#[path = "region_map_canvas.rs"]
mod canvas;
#[path = "region_map_chrome.rs"]
mod chrome;
#[path = "region_map_geom.rs"]
mod geom;

pub(crate) use geom::builtin::builtin_sigungu_features;
pub(crate) use geom::offline_sido_features;
#[cfg(test)]
pub(crate) use geom::{
    get_or_build_projected_layer, hit_test_admin_features, LayerCacheKey, ProjectedAdminLayer,
    RegionMapViewport,
};

/// One selectable region row shared by both the map canvas and right-hand list.
#[derive(Debug, Clone)]
pub(super) struct AdminListItem {
    pub(super) display_name: String,
    pub(super) match_name: String,
    pub(super) short_name: String,
    pub(super) code: String,
    pub(super) bbox: Option<[f64; 4]>,
    pub(super) polygons: Vec<Vec<Vec<[f64; 2]>>>,
    pub(super) drills_deeper: bool,
}

/// Action emitted by clicking a breadcrumb, map polygon, retry button, or synced list item.
#[derive(Debug, Clone)]
pub(crate) enum RegionMapAction {
    BackToNation,
    BackToSido,
    BackToSigungu,
    RetryLevel,
    PickSido {
        short_name: String,
        code: String,
        bbox: [f64; 4],
        polygons: Vec<Vec<Vec<[f64; 2]>>>,
        jump_now: bool,
    },
    PickSigungu {
        city: String,
        code: String,
        bbox: Option<[f64; 4]>,
        polygons: Vec<Vec<Vec<[f64; 2]>>>,
        jump_now: bool,
    },
    PickEmd {
        dong: String,
        code: String,
        bbox: Option<[f64; 4]>,
        polygons: Vec<Vec<Vec<[f64; 2]>>>,
        jump_now: bool,
    },
    PickRi {
        ri: String,
        code: String,
        bbox: Option<[f64; 4]>,
        polygons: Vec<Vec<Vec<[f64; 2]>>>,
        jump_now: bool,
    },
}

pub(super) struct RegionMapPaneOut {
    pub(super) action: Option<RegionMapAction>,
    pub(super) hovered_name: Option<String>,
    pub(super) items: Vec<AdminListItem>,
    pub(super) ri_empty: bool,
}

pub(super) fn action_for_item(level: RegionMapLevel, item: &AdminListItem, jump_now: bool) -> RegionMapAction {
    match level {
        RegionMapLevel::Nation => RegionMapAction::PickSido {
            short_name: item.short_name.clone(),
            code: item.code.clone(),
            bbox: item.bbox.unwrap_or([125.0, 33.0, 131.0, 38.7]),
            polygons: item.polygons.clone(),
            jump_now,
        },
        RegionMapLevel::Sido => RegionMapAction::PickSigungu {
            city: item.match_name.clone(),
            code: item.code.clone(),
            bbox: item.bbox,
            polygons: item.polygons.clone(),
            jump_now,
        },
        RegionMapLevel::Sigungu => RegionMapAction::PickEmd {
            dong: item.match_name.clone(),
            code: item.code.clone(),
            bbox: item.bbox,
            polygons: item.polygons.clone(),
            jump_now,
        },
        RegionMapLevel::Emd => RegionMapAction::PickRi {
            ri: item.match_name.clone(),
            code: item.code.clone(),
            bbox: item.bbox,
            polygons: item.polygons.clone(),
            jump_now,
        },
    }
}

/// Renders the left interactive Korea boundary map pane with 4-level breadcrumb and zoom/pan.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_region_map_pane(
    ui: &mut egui::Ui,
    level: RegionMapLevel,
    selected_sido: &str,
    city_input: &str,
    selected_emd: &str,
    dong_input: &str,
    external_hover: Option<&str>,
    has_vworld_key: bool,
    lot_empty: bool,
    map_size: Vec2,
) -> RegionMapPaneOut {
    let mut action = chrome::paint_breadcrumb(ui, level, selected_sido, city_input, selected_emd);
    ui.add_space(4.0);

    let canon_sido = KoreaRegionCatalog::canonical_sido(selected_sido);
    let mut hovered_name = None;
    let mut items = Vec::new();
    let mut ri_empty = false;

    let (cache_key, status_note, show_loader) = match level {
        RegionMapLevel::Nation => {
            let features = offline_sido_features();
            items = chrome::items_from_features(&features, level);
            let out = canvas::paint_polygon_canvas(
                ui, "sido_builtin", false, 0, &features, None, selected_sido, external_hover, true, map_size,
            );
            hovered_name = out.hovered_name;
            if let Some((hit, _)) = out.clicked {
                action = Some(RegionMapAction::PickSido {
                    short_name: hit.short_name, code: hit.code, bbox: hit.bbox_wgs84, polygons: hit.polygons, jump_now: false,
                });
            }
            ("sido_builtin".to_owned(), "시·도 클릭 · 휠 확대 · 드래그 이동 (내장 행정경계 · 통계청 SGIS)", false)
        }
        RegionMapLevel::Sido => {
            let sido_ctx = offline_sido_features();
            let key = sigungu_cache_key(&canon_sido);
            let (features, rev) = cached_boundaries_with_rev(&key)
                .unwrap_or_else(|| (builtin_sigungu_features(&canon_sido), 0));
            if !features.is_empty() {
                items = chrome::items_from_features(&features, level);
                let out = canvas::paint_polygon_canvas(
                    ui, &key, false, rev, &features, Some(("nation_ctx", &sido_ctx)),
                    city_input, external_hover, false, map_size,
                );
                hovered_name = out.hovered_name;
                if let Some((hit, _)) = out.clicked {
                    action = Some(RegionMapAction::PickSigungu {
                        city: hit.name, code: hit.code, bbox: Some(hit.bbox_wgs84), polygons: hit.polygons, jump_now: false,
                    });
                }
            } else {
                let cities = KoreaRegionCatalog::cities_of(&canon_sido);
                items = cities.iter().map(|c| AdminListItem {
                    display_name: c.clone(), match_name: c.clone(), short_name: c.clone(),
                    code: String::new(), bbox: None, polygons: Vec::new(), drills_deeper: true,
                }).collect();
                if let Some(city) = chrome::paint_name_grid_fallback(ui, &cities, city_input, map_size, "시·군·구 목록을 불러오는 중입니다.") {
                    action = Some(RegionMapAction::PickSigungu { city, code: String::new(), bbox: None, polygons: Vec::new(), jump_now: false });
                }
            }
            (key, "시·군·구 클릭 · 휠 확대 · 드래그 이동", false)
        }
        RegionMapLevel::Sigungu => {
            let key = emd_cache_key(&canon_sido, city_input);
            let prov_ctx = builtin_sigungu_features(&canon_sido);
            let ctx_opt = (!prov_ctx.is_empty()).then_some((canon_sido.as_str(), prov_ctx.as_slice()));
            if let Some((features, rev)) = cached_boundaries_with_rev(&key) {
                items = chrome::items_from_features(&features, level);
                let out = canvas::paint_polygon_canvas(
                    ui, &key, false, rev, &features, ctx_opt, dong_input, external_hover, false, map_size,
                );
                hovered_name = out.hovered_name;
                if let Some((hit, _)) = out.clicked {
                    let drills = hit.name.ends_with('읍') || hit.name.ends_with('면');
                    action = Some(RegionMapAction::PickEmd {
                        dong: hit.name, code: hit.code, bbox: Some(hit.bbox_wgs84), polygons: hit.polygons, jump_now: lot_empty && !drills,
                    });
                }
            } else {
                let dongs = KoreaRegionCatalog::dongs_of(&canon_sido, city_input);
                items = dongs.iter().map(|d| AdminListItem {
                    display_name: d.clone(), match_name: d.clone(), short_name: d.clone(),
                    code: String::new(), bbox: None, polygons: Vec::new(), drills_deeper: d.ends_with('읍') || d.ends_with('면'),
                }).collect();
                if let Some(dong) = chrome::paint_name_grid_fallback(ui, &dongs, dong_input, map_size, "법정동·읍·면 경계를 불러오는 중입니다.") {
                    let drills = dong.ends_with('읍') || dong.ends_with('면');
                    action = Some(RegionMapAction::PickEmd { dong, code: String::new(), bbox: None, polygons: Vec::new(), jump_now: lot_empty && !drills });
                }
            }
            (key, "동 클릭 시 바로 이동 · 읍·면 클릭 시 리(里) 경계 표시", true)
        }
        RegionMapLevel::Emd => {
            let key = ri_cache_key(&canon_sido, city_input, selected_emd);
            let sel_ri = dong_input.split_whitespace().last().unwrap_or("");
            let prov_ctx = builtin_sigungu_features(&canon_sido);
            let ctx_opt = (!prov_ctx.is_empty()).then_some((canon_sido.as_str(), prov_ctx.as_slice()));
            if let Some((features, rev)) = cached_boundaries_with_rev(&key) {
                items = chrome::items_from_features(&features, level);
                let out = canvas::paint_polygon_canvas(
                    ui, &key, false, rev, &features, ctx_opt, sel_ri, external_hover, false, map_size,
                );
                hovered_name = out.hovered_name;
                if let Some((hit, _)) = out.clicked {
                    action = Some(RegionMapAction::PickRi {
                        ri: hit.name, code: hit.code, bbox: Some(hit.bbox_wgs84), polygons: hit.polygons, jump_now: lot_empty,
                    });
                }
            } else {
                ri_empty = is_known_empty(&key) || !has_vworld_key;
                let hint = if !has_vworld_key {
                    "VWorld 키가 없어 리 경계를 불러올 수 없습니다.\n오른쪽 입력칸에 리 이름을 직접 입력하세요."
                } else if ri_empty {
                    "리 경계 자료가 없습니다.\n오른쪽 입력칸에 리 이름을 직접 입력하거나 바로 이동하세요."
                } else {
                    "리(里) 행정경계를 불러오는 중입니다…"
                };
                let _ = chrome::paint_name_grid_fallback(ui, &[], sel_ri, map_size, hint);
            }
            (key, "리(里) 클릭 시 선택한 지역으로 바로 이동합니다", true)
        }
    };

    let (level_loading, err) = if show_loader { loader_status(&cache_key) } else { (false, None) };
    let foot = if level_loading { "행정경계 불러오는 중…".to_owned() } else { err.clone().unwrap_or_else(|| status_note.to_owned()) };
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(foot).size(10.0).color(ui_colors::ink_muted())).truncate());
        if show_loader
            && has_vworld_key
            && err.is_some()
            && !level_loading
            && ui.small_button("↻ 다시 시도").clicked()
        {
            clear_error_for(&cache_key);
            action = Some(RegionMapAction::RetryLevel);
        }
    });
    RegionMapPaneOut { action, hovered_name, items, ri_empty }
}
