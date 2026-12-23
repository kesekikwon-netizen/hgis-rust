//! VWorld Data API 2.0 soil topic reference maps (5 explicit datasets under 「토양」 right-click)
//! and offline DEM landform classification metadata, swatches, label captions, and soil popup menu.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Pos2, Rect, RichText};
use strata_refmap::soil_vworld::{prepare_dep, prepare_dra, prepare_forest, prepare_stn, prepare_tex};
use strata_refmap::soil_vworld_palette::{SoilTopic, COLOUR_COLUMN, LABEL_COLUMN, STORED_EPSG};

use super::{Prepare, RefMapKind, GEOLOGY, RIVER, SOIL};
use crate::app_state::StrataAppState;
use crate::gui_layer_panel::gui_layer_panel_paint::SwatchKind;
use crate::gui_ribbon_bar::gui_ribbon_menus_a::{menu_popup_frame, paint_popup_menu_row};
use crate::gui_theme_fonts::ui_colors;
use crate::ref_vector::data::{LabelLook, LoadSpec, Look, PolygonFill};

#[cfg(test)]
#[path = "ref_map_soil_topics_tests.rs"]
mod tests;

/// `layer_key`, title, table, and GPKG filename of offline DEM landform classification.
pub(crate) const DEM_LANDFORM_KEY: &str = "ref_dem_landform";
pub(crate) const DEM_LANDFORM_TITLE: &str = "지형분류(DEM 분석)";
pub(crate) const DEM_LANDFORM_TABLE: &str = "landform_dem_map";
pub(crate) const DEM_LANDFORM_FILE: &str = "지형분류_DEM.gpkg";

const TOPIC_LOOK: Look = Look::Polygons {
    stroke: [45, 50, 58, 170],
    width_mm: 0.24,
    fill: PolygonFill::Column { name: COLOUR_COLUMN, alpha: 175, missing: [200, 200, 200] },
};

const TOPIC_LABEL: LabelLook = LabelLook {
    column: LABEL_COLUMN,
    size_pt: 8.0,
    ink: [28, 32, 38],
    halo_mm: 0.7,
    halo: [255, 255, 255, 235],
    bold: true,
    closest_scale: Some(40_000.0),
    inside_only: true,
};

pub(crate) const SOIL_DRA: RefMapKind = RefMapKind {
    key: "ref_soil_dra",
    title: "배수등급(VWorld)",
    job_title: "배수등급",
    file_name: SoilTopic::Dra.file_name(),
    table: SoilTopic::Dra.table(),
    stored_epsg: STORED_EPSG,
    radius_m: 10_000.0,
    look: TOPIC_LOOK,
    label: Some(TOPIC_LABEL),
    prepare: Prepare::VworldKey(prepare_dra),
    needs_survey: GEOLOGY.needs_survey,
    needs_area: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 10km 안의 배수등급도를 받습니다.",
    offline: "인터넷 접속이 꺼져 있어 VWorld 배수등급 서버에 연결할 수 없습니다.",
    fetching: "VWorld 배수등급 자료를 내려받는 중입니다. 지도 작업을 계속할 수 있습니다.",
    added: "배수등급(VWorld)을 추가했습니다. 조사 저장으로 지도 구성을 보관하세요.",
    kept: "보관해 둔 배수등급(VWorld)을 올렸습니다.",
    cancelled: "배수등급 내려받기를 취소했습니다. 기존 지도는 유지됩니다.",
};

pub(crate) const SOIL_DEP: RefMapKind = RefMapKind {
    key: "ref_soil_dep",
    title: "유효토심(VWorld)",
    job_title: "유효토심",
    file_name: SoilTopic::Dep.file_name(),
    table: SoilTopic::Dep.table(),
    stored_epsg: STORED_EPSG,
    radius_m: 10_000.0,
    look: TOPIC_LOOK,
    label: Some(TOPIC_LABEL),
    prepare: Prepare::VworldKey(prepare_dep),
    needs_survey: GEOLOGY.needs_survey,
    needs_area: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 10km 안의 유효토심도를 받습니다.",
    offline: "인터넷 접속이 꺼져 있어 VWorld 유효토심 서버에 연결할 수 없습니다.",
    fetching: "VWorld 유효토심 자료를 내려받는 중입니다. 지도 작업을 계속할 수 있습니다.",
    added: "유효토심(VWorld)을 추가했습니다. 조사 저장으로 지도 구성을 보관하세요.",
    kept: "보관해 둔 유효토심(VWorld)을 올렸습니다.",
    cancelled: "유효토심 내려받기를 취소했습니다. 기존 지도는 유지됩니다.",
};

pub(crate) const SOIL_TEX: RefMapKind = RefMapKind {
    key: "ref_soil_tex",
    title: "심토토성(VWorld)",
    job_title: "심토토성",
    file_name: SoilTopic::Tex.file_name(),
    table: SoilTopic::Tex.table(),
    stored_epsg: STORED_EPSG,
    radius_m: 10_000.0,
    look: TOPIC_LOOK,
    label: Some(TOPIC_LABEL),
    prepare: Prepare::VworldKey(prepare_tex),
    needs_survey: GEOLOGY.needs_survey,
    needs_area: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 10km 안의 심토토성도를 받습니다.",
    offline: "인터넷 접속이 꺼져 있어 VWorld 심토토성 서버에 연결할 수 없습니다.",
    fetching: "VWorld 심토토성 자료를 내려받는 중입니다. 지도 작업을 계속할 수 있습니다.",
    added: "심토토성(VWorld)을 추가했습니다. 조사 저장으로 지도 구성을 보관하세요.",
    kept: "보관해 둔 심토토성(VWorld)을 올렸습니다.",
    cancelled: "심토토성 내려받기를 취소했습니다. 기존 지도는 유지됩니다.",
};

pub(crate) const SOIL_STN: RefMapKind = RefMapKind {
    key: "ref_soil_stn",
    title: "자갈함량(VWorld)",
    job_title: "자갈함량",
    file_name: SoilTopic::Stn.file_name(),
    table: SoilTopic::Stn.table(),
    stored_epsg: STORED_EPSG,
    radius_m: 10_000.0,
    look: TOPIC_LOOK,
    label: Some(TOPIC_LABEL),
    prepare: Prepare::VworldKey(prepare_stn),
    needs_survey: GEOLOGY.needs_survey,
    needs_area: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 10km 안의 자갈함량도를 받습니다.",
    offline: "인터넷 접속이 꺼져 있어 VWorld 자갈함량 서버에 연결할 수 없습니다.",
    fetching: "VWorld 자갈함량 자료를 내려받는 중입니다. 지도 작업을 계속할 수 있습니다.",
    added: "자갈함량(VWorld)을 추가했습니다. 조사 저장으로 지도 구성을 보관하세요.",
    kept: "보관해 둔 자갈함량(VWorld)을 올렸습니다.",
    cancelled: "자갈함량 내려받기를 취소했습니다. 기존 지도는 유지됩니다.",
};

pub(crate) const SOIL_FOREST: RefMapKind = RefMapKind {
    key: "ref_soil_forest",
    title: "산림입지토양도(VWorld)",
    job_title: "산림입지토양도",
    file_name: SoilTopic::Forest.file_name(),
    table: SoilTopic::Forest.table(),
    stored_epsg: STORED_EPSG,
    radius_m: 10_000.0,
    look: TOPIC_LOOK,
    label: Some(TOPIC_LABEL),
    prepare: Prepare::VworldKey(prepare_forest),
    needs_survey: GEOLOGY.needs_survey,
    needs_area: "조사구역을 먼저 그려 주세요. 조사구역에서 반경 10km 안의 산림입지토양도를 받습니다.",
    offline: "인터넷 접속이 꺼져 있어 VWorld 산림입지토양도 서버에 연결할 수 없습니다.",
    fetching: "VWorld 산림입지토양도 자료를 내려받는 중입니다. 지도 작업을 계속할 수 있습니다.",
    added: "산림입지토양도(VWorld)을 추가했습니다. 조사 저장으로 지도 구성을 보관하세요.",
    kept: "보관해 둔 산림입지토양도(VWorld)을 올렸습니다.",
    cancelled: "산림입지토양도 내려받기를 취소했습니다. 기존 지도는 유지됩니다.",
};

/// All 5 VWorld soil topic menus paired with short menu copy.
pub(crate) const SOIL_TOPIC_MENU: [(&RefMapKind, &str); 5] = [
    (&SOIL_DRA, "배수등급 받기 (충적·습지 판독)"),
    (&SOIL_DEP, "유효토심 받기 (토양 깊이)"),
    (&SOIL_TEX, "심토토성 받기 (모래·미사·점토)"),
    (&SOIL_STN, "자갈함량 받기 (선상지·역질)"),
    (&SOIL_FOREST, "산림입지토양도 받기 (산지)"),
];

/// Looks up any registered `RefMapKind` by `layer_key` (for AccountSettings retry & survey restore).
#[must_use]
pub(crate) fn ref_map_kind_by_key(key: &str) -> Option<&'static RefMapKind> {
    [&GEOLOGY, &SOIL, &RIVER, &SOIL_DRA, &SOIL_DEP, &SOIL_TEX, &SOIL_STN, &SOIL_FOREST]
        .into_iter()
        .find(|k| k.key == key)
}

/// Whether `key` is a categorized polygon reference map whose Drawing/PDF legend expands per-unit
/// categories and suppresses stale rows when zero features fall inside `sheet_box`.
#[must_use]
pub(crate) fn is_categorized_ref_key(key: &str) -> bool {
    key == GEOLOGY.key
        || key == SOIL.key
        || key == DEM_LANDFORM_KEY
        || matches!(key, "ref_soil_dra" | "ref_soil_dep" | "ref_soil_tex" | "ref_soil_stn" | "ref_soil_forest")
}

/// Builds the `LoadSpec` for a prepared `지형분류(DEM 분석)` GeoPackage.
#[must_use]
pub(crate) fn dem_landform_spec(file: PathBuf, work_epsg: u32) -> LoadSpec {
    LoadSpec { file, table: DEM_LANDFORM_TABLE.to_owned(), work_epsg, look: TOPIC_LOOK, label: Some(TOPIC_LABEL) }
}

/// Left-panel & Drawing-context swatch for VWorld soil topics and DEM landform classification
/// (`SwatchKind::DomainFill` keeps them active in Drawing & Vector PDF legends).
#[must_use]
pub(crate) fn swatch_for_soil_or_dem_landform(key: &str) -> Option<SwatchKind> {
    let rgba = Color32::from_rgba_unmultiplied;
    let rgb = Color32::from_rgb;
    Some(match key {
        "ref_soil_dra" => SwatchKind::DomainFill { fill: rgba(126, 184, 158, 90), stroke: rgb(43, 92, 143), stroke_mm: 0.4 },
        "ref_soil_dep" => SwatchKind::DomainFill { fill: rgba(157, 193, 131, 90), stroke: rgb(61, 139, 110), stroke_mm: 0.4 },
        "ref_soil_tex" => SwatchKind::DomainFill { fill: rgba(216, 180, 108, 90), stroke: rgb(158, 131, 102), stroke_mm: 0.4 },
        "ref_soil_stn" => SwatchKind::DomainFill { fill: rgba(201, 165, 108, 90), stroke: rgb(122, 114, 107), stroke_mm: 0.4 },
        "ref_soil_forest" => SwatchKind::DomainFill { fill: rgba(132, 168, 112, 90), stroke: rgb(74, 108, 62), stroke_mm: 0.4 },
        DEM_LANDFORM_KEY => SwatchKind::DomainFill { fill: rgba(183, 207, 130, 90), stroke: rgb(116, 138, 72), stroke_mm: 0.4 },
        _ => return None,
    })
}

/// Layer-inspector `표시 설정` label caption for VWorld soil topics and DEM landform classification.
#[must_use]
pub(crate) fn label_caption_for_soil_or_dem_landform(key: &str) -> Option<&'static str> {
    Some(match key {
        "ref_soil_dra" => "배수등급",
        "ref_soil_dep" => "유효토심",
        "ref_soil_tex" => "심토토성",
        "ref_soil_stn" => "자갈함량",
        "ref_soil_forest" => "토양형",
        DEM_LANDFORM_KEY => "지형명",
        _ => return None,
    })
}

/// Renders the expanded 「토양」 right-click menu and returns its screen rect for outside-click close.
pub(crate) fn render_soil_context_menu(app: &mut StrataAppState, ctx: &egui::Context, anchor: Pos2) -> Option<Rect> {
    enum SoilAction {
        RefreshNaas,
        PickFile,
        PickLib,
        ClearLib,
        Vworld(&'static RefMapKind),
        DemLandform,
    }
    let screen = ctx.content_rect();
    let row_w = (screen.width() - 24.0).clamp(240.0, 340.0);
    let max_h = (screen.height() - 40.0).max(160.0);
    let mut action: Option<SoilAction> = None;
    let has_library = app.ref_maps.soil_library_dir.is_some();
    let lib_tip = app.ref_maps.soil_library_dir.as_ref().map_or_else(
        || "분포지형 SHP·GPKG 보관 폴더를 지정하면 '토양' 클릭 시 조사구역 반경 10km를 자동으로 불러옵니다.".to_owned(),
        |p| format!("현재 보관 폴더: {}\n클릭하여 다른 폴더로 변경합니다.", p.display()),
    );
    let shown = egui::Window::new("ka_soil_menu")
        .title_bar(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .constrain_to(screen.shrink(4.0))
        .frame(menu_popup_frame(ctx))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                let hdr = |ui: &mut egui::Ui, title: &str| {
                    ui.label(RichText::new(title).size(ui_colors::TYPE_CAPTION).strong().color(ui_colors::ink_muted()));
                };
                hdr(ui, "흙토람 분포지형");
                if paint_popup_menu_row(ui, row_w, 24.0, ui_colors::TYPE_LABEL, "분포지형 내려받기 — 현재 화면 범위", true, None) {
                    action = Some(SoilAction::RefreshNaas);
                }
                if paint_popup_menu_row(ui, row_w, 24.0, ui_colors::TYPE_LABEL, "토양도 파일 불러오기(SHP·GPKG)", true, None) {
                    action = Some(SoilAction::PickFile);
                }
                if paint_popup_menu_row(ui, row_w, 24.0, ui_colors::TYPE_LABEL, "공용 토양도 보관 폴더 설정…", true, Some(&lib_tip)) {
                    action = Some(SoilAction::PickLib);
                }
                if has_library && paint_popup_menu_row(ui, row_w, 24.0, ui_colors::TYPE_LABEL, "공용 토양도 보관 폴더 해제", true, None) {
                    action = Some(SoilAction::ClearLib);
                }
                ui.separator();
                hdr(ui, "VWorld 토양 주제도 (인증키 필요)");
                for &(kind, label) in &SOIL_TOPIC_MENU {
                    let text = if app.reference_map_shown(kind) { format!("✓ {label}") } else { label.to_owned() };
                    if paint_popup_menu_row(ui, row_w, 24.0, ui_colors::TYPE_LABEL, &text, true, Some("조사구역 반경 10km 범위를 VWorld에서 받거나 현재 구역으로 갱신합니다.")) {
                        action = Some(SoilAction::Vworld(kind));
                    }
                }
                ui.separator();
                hdr(ui, "DEM 오프라인 분석");
                if paint_popup_menu_row(
                    ui,
                    row_w,
                    24.0,
                    ui_colors::TYPE_LABEL,
                    "지형분류도 만들기 (DEM 분석 · 평탄·곡간·사면·산지)",
                    true,
                    Some("불러온 DEM으로 서버 없이 평탄지·곡간·완사면·중사면·급사면·능선 지형분류도를 생성합니다."),
                ) {
                    action = Some(SoilAction::DemLandform);
                }
            });
        });
    if let Some(act) = action {
        app.ribbon.soil_menu_open = false;
        match act {
            SoilAction::RefreshNaas => app.force_refresh_reference_map(&SOIL),
            SoilAction::PickFile => app.pick_local_soil_file(),
            SoilAction::PickLib => app.pick_soil_library_dir(),
            SoilAction::ClearLib => app.clear_soil_library_dir(),
            SoilAction::Vworld(kind) => {
                app.active_tab = crate::app_state::MainTab::Map;
                app.start_reference_map_fetch(kind);
            }
            SoilAction::DemLandform => app.start_dem_landform(),
        }
    }
    shown.map(|inner| inner.response.rect)
}
