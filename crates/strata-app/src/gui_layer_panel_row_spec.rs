//! 레이어 카드에 그리는 행 명세와 그 순서.
//!
//! C++ `KaLayerInformationPanel` 은 QGIS 레이어 트리를 **실제 레이어만** 그린다.
//! 예전 Rust 판은 14행을 고정으로 그려서, 빈 새 조사에도 「시굴격자 232」 같은
//! 데모 행이 남아 있었다(사용자 지적, 2026-11-09). 이제 `LeftLayerPanel.entries`
//! 를 그대로 옮겨 그린다 — 레이어가 없으면 행도 없다.

use std::cell::Cell;

use eframe::egui::Color32;
use strata_types::schema::LegendGroup;

pub(crate) use super::gui_layer_panel_paint::SwatchKind;
use crate::left_layer_panel::{LayerTreeEntry, LeftLayerPanel};

thread_local! {
    static IN_DRAWING_LAYER_CONTEXT: Cell<bool> = const { Cell::new(false) };
}

/// Scoped guard marking left-layer-panel row rendering as Drawing-tab context so
/// `layer_rows()` applies `offContext` caption dimming (`MainWindow.cpp:1095-1105`).
#[derive(Debug)]
pub(crate) struct DrawingLayerContextGuard {
    prev: bool,
}

impl DrawingLayerContextGuard {
    #[must_use]
    pub(crate) fn enter() -> Self {
        let prev = IN_DRAWING_LAYER_CONTEXT.with(|flag| flag.replace(true));
        Self { prev }
    }
}

impl Drop for DrawingLayerContextGuard {
    fn drop(&mut self) {
        IN_DRAWING_LAYER_CONTEXT.with(|flag| flag.set(self.prev));
    }
}

/// 한 행을 그리는 데 필요한 값.
pub(crate) struct LayerRowSpec {
    /// 이 행 위에 붙는 구역 띠 제목(빈 문자열이면 띠 없음). 띠에는 윗줄이 있다.
    pub section: &'static str,
    /// 왼쪽 들여쓰기(px).
    pub indent: f32,
    /// 접이식 화살표(없으면 None).
    pub arrow: Option<&'static str>,
    /// 기호 견본 종류.
    pub swatch: SwatchKind,
    /// 화면에 보이는 이름(한국어).
    pub name: String,
    /// 그 레이어의 layer_key(메뉴·동작은 이름이 아니라 이것으로).
    pub key: String,
    /// 묶음(띠 우클릭 = 묶음 머리 메뉴).
    pub group: LegendGroup,
    /// 오른쪽에 셀 개수 배지를 그릴지.
    pub show_count: bool,
    /// 그 레이어의 도형 수(이름이 같은 레이어가 있어도 행마다 제 수).
    pub count: usize,
    /// 오른쪽 칸 이름.
    pub right_label: Option<&'static str>,
    /// 글자색.
    pub ink: Color32,
    /// Whether this row is dimmed as `offContext` (hidden or excluded from the active Drawing context).
    pub off_context: bool,
}

pub(crate) fn swatch_for(entry: &LayerTreeEntry) -> SwatchKind {
    if entry.group == LegendGroup::Cadastral {
        return SwatchKind::CadastralOutline;
    }
    if entry.group == LegendGroup::Basemap {
        return SwatchKind::RasterChecker;
    }
    if let Some(sw) = crate::ref_vector::map::soil_topics::swatch_for_soil_or_dem_landform(&entry.layer_key) {
        return sw;
    }
    // C++ `LayerStyleDefaults.cpp:42-86` forKey — 조사 레이어 기본 색(다른 조사 표는 기본 파랑).
    let rgba = Color32::from_rgba_unmultiplied;
    let rgb = Color32::from_rgb;
    match entry.layer_key.as_str() {
        "survey_area" => SwatchKind::DomainFill { fill: rgba(180, 83, 9, 70), stroke: rgb(146, 64, 14), stroke_mm: 1.6 },
        "feature_poly" => SwatchKind::DomainFill { fill: rgba(22, 163, 74, 90), stroke: rgb(17, 94, 44), stroke_mm: 1.8 },
        "feature_line" => SwatchKind::DomainLine { stroke: rgb(202, 138, 4), width_mm: 1.8, casing: false },
        "section_line" => SwatchKind::DomainLine { stroke: rgb(190, 24, 93), width_mm: 1.8, casing: true },
        "control_points" => SwatchKind::DomainMarker { fill: rgb(234, 179, 8), stroke: rgb(161, 98, 7), size_mm: 4.0 },
        "artifact_point" => SwatchKind::DomainMarker { fill: rgb(185, 28, 28), stroke: rgb(127, 29, 29), size_mm: 3.6 },
        "trial_trench" => SwatchKind::DomainFill { fill: rgba(220, 38, 38, 18), stroke: rgb(220, 38, 38), stroke_mm: 0.5 },
        // A file of the user (user_files.rs): the black outline of `applySimpleVectorStyle` (MainWindow.cpp:2969).
        k if is_user_file_key(k) => SwatchKind::DomainFill { fill: Color32::TRANSPARENT, stroke: rgb(0, 0, 0), stroke_mm: 0.2 },
        // 버퍼 반경 레이어(C++ 「주변 500m」)는 띠 견본을 쓴다.
        k if k.contains("buffer") => SwatchKind::BufferBand,
        // A row of the 「유산」 button: the outline in the colour of its kind (`HeritageSiteLegend.cpp:44-74`).
        k if k.starts_with(crate::heritage_run::KEY_PREFIX) => match crate::heritage_run::colour_of_key(k) {
            Some([red, green, blue]) => SwatchKind::DomainFill { fill: Color32::TRANSPARENT, stroke: rgb(red, green, blue), stroke_mm: 1.2 },
            None => SwatchKind::HeritageSub,
        },
        // 지정유산 하위 항목은 흰 견본(C++ 트리의 하위 노드).
        k if k.contains("heritage") => SwatchKind::HeritageSub,
        // Vector reference maps (GeologyMapService / SoilMapService / VWorld soil / DEM landform / River / Topographic DXF).
        "ref_geology" => SwatchKind::DomainFill { fill: rgba(186, 152, 108, 70), stroke: rgb(110, 82, 52), stroke_mm: 0.4 },
        "ref_soil" => SwatchKind::DomainFill { fill: rgba(164, 184, 118, 70), stroke: rgb(94, 116, 56), stroke_mm: 0.4 },
        "ref_river" => SwatchKind::DomainLine { stroke: rgb(42, 116, 188), width_mm: 0.9, casing: false },
        k if k == "ref_topo" || k.starts_with("ref_topo:") || k == "ref_topographic" => {
            SwatchKind::DomainLine { stroke: rgb(122, 108, 86), width_mm: 0.4, casing: false }
        }
        _ if entry.group == LegendGroup::SurveyData => {
            SwatchKind::DomainFill { fill: rgba(37, 99, 235, 90), stroke: rgb(37, 99, 235), stroke_mm: 1.2 }
        }
        _ => SwatchKind::RasterChecker,
    }
}

/// Whether a layer is excluded from the Drawing sheet context (`offContext`:
/// `target/cpp-ref/src/core/LayoutService.cpp:1369-1394`, `BasemapOps.cpp:2087`,
/// `GeologyMapService.cpp:358-362`), preserving OC4 (`vworld_cadastral_wms`) and
/// `ref_heritage:*` numbered-badge layers.
#[must_use]
pub(crate) fn is_drawing_off_context_layer(entry: &LayerTreeEntry, swatch: SwatchKind) -> bool {
    let key = entry.layer_key.as_str();
    if key == "vworld_cadastral_wms"
        || key == crate::topo_download::dem::DEM_KEY
        || key.starts_with(crate::heritage_run::KEY_PREFIX)
    {
        return false;
    }
    if entry.group == LegendGroup::Basemap
        || key.starts_with("user:buffer_label_")
        || key == crate::topo_download::dem::RELIEF_KEY
        || key.starts_with(crate::app_state::picture_layers::PICTURE_PREFIX)
        || crate::ref_tile_layers::ref_tile_layer(key).is_some()
        || matches!(swatch, SwatchKind::RasterChecker | SwatchKind::HeritageSub)
    {
        return true;
    }
    crate::gui_tab_drawing::gui_tab_drawing_legend::sheet_legend_omits_layer_name(&entry.label_ko)
}

/// A row of a file of the user (the buffer rings are made, not files).
fn is_user_file_key(key: &str) -> bool {
    key.starts_with(crate::app_state::user_files::USER_PREFIX) && !key.starts_with("user:buffer_")
}

/// 조사 레이어의 「글자」 칸 이름 — C++ `LayerLabelControls.cpp:98-102, 140-145`.
fn label_caption(entry: &LayerTreeEntry, drawing_context: bool) -> Option<&'static str> {
    if drawing_context && entry.layer_key.starts_with(crate::heritage_run::KEY_PREFIX) {
        return Some("번호");
    }
    if entry.group != LegendGroup::SurveyData {
        return None;
    }
    Some(match entry.layer_key.as_str() {
        // The names of a user file are not written yet: no switch.
        k if is_user_file_key(k) => return None,
        "trial_trench" => "이름·면적",
        "survey_area" | "feature_poly" => "면적",
        k if k.starts_with("user_poly_") => "면적",
        _ => "이름",
    })
}

/// 패널의 실제 레이어 목록에서 행 목록을 만든다.
///
/// 순서는 `LeftLayerPanel.entries` 순서 그대로다(= C++ 트리 순서).
/// 레이어가 하나도 없으면 빈 목록을 돌려주고, 화면에는 안내문만 남는다.
pub fn layer_rows(panel: &LeftLayerPanel, dark: Color32, purple_leaf: Color32) -> Vec<LayerRowSpec> {
    let drawing_context = IN_DRAWING_LAYER_CONTEXT.with(Cell::get);
    layer_rows_for_context(panel, dark, purple_leaf, drawing_context)
}

/// Builds left-panel row specs for the explicit workspace context (`drawing_context = true`
/// dims captions of `offContext` and hidden rows per `KaLayerInformation.cpp:47-55` &
/// `MainWindow.cpp:1095-1105`).
pub(crate) fn layer_rows_for_context(
    panel: &LeftLayerPanel,
    dark: Color32,
    purple_leaf: Color32,
    drawing_context: bool,
) -> Vec<LayerRowSpec> {
    let mut rows: Vec<LayerRowSpec> = Vec::with_capacity(panel.entries.len());
    let mut last_group: Option<LegendGroup> = None;

    for entry in &panel.entries {
        let group = entry.group;
        // C++ `KaLayerSectionDelegate.cpp:46-69` — 구역이 바뀌는 첫 행 위에 띠 제목을 붙인다
        // (따로 한 줄을 만들지 않는다).
        let section = if last_group == Some(group) {
            ""
        } else {
            last_group = Some(group);
            match group {
                LegendGroup::SurveyData => "조사 데이터",
                LegendGroup::Cadastral => "지적도",
                LegendGroup::ReferenceMap => "주변·참조",
                LegendGroup::Basemap => "배경 지도",
            }
        };
        let swatch = swatch_for(entry);
        let off_context = !entry.visible || (drawing_context && is_drawing_off_context_layer(entry, swatch));
        let base_ink = if group == LegendGroup::Cadastral {
            purple_leaf
        } else {
            dark
        };
        let ink = super::gui_layer_panel_paint::off_context_caption_ink(base_ink, off_context);
        rows.push(LayerRowSpec {
            section,
            indent: 0.0,
            arrow: None,
            swatch,
            name: entry.label_ko.clone(),
            key: entry.layer_key.clone(),
            group,
            show_count: entry.feature_count > 0,
            count: entry.feature_count,
            right_label: label_caption(entry, drawing_context),
            ink,
            off_context,
        });
    }

    rows
}

/// 패널이 비었을 때 보여 줄 안내 문구(C++ `MainWindow.cpp:805-811` m_layerEmpty, 가운데 맞춤).
#[must_use]
pub fn layer_panel_empty_hint() -> &'static str {
    "레이어가 없습니다.\n파일함에서 SHP·DXF·DWG를 끌어 넣거나\n위성·지적 배경을 올리세요."
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui_theme_fonts::ui_colors;
    use strata_types::schema::DomainLayerKey;

    /// `offContext` caption dimming (`KaLayerInformation.cpp:47-55`, `MainWindow.cpp:1095-1105`) uses
    /// theme-aware `ui_colors::ink_muted()` in Drawing context while keeping OC4 and `ref_heritage:*` active.
    #[test]
    fn off_context_dims_drawing_excluded_and_hidden_layer_captions() {
        let mut panel = LeftLayerPanel::new_empty();
        panel.apply_default_basemaps();
        panel.ensure_domain_layer(DomainLayerKey::SurveyArea);
        panel.ensure_domain_layer(DomainLayerKey::FeatureLine);
        if let Some(line) = panel.entries.iter_mut().find(|e| e.layer_key == "feature_line") {
            line.visible = false;
        }
        for (key, name, group) in [
            ("ref_heritage:designated_heritage:국가지정유산", "국가지정유산", LegendGroup::ReferenceMap),
            ("ref_dem_relief", "지형 음영", LegendGroup::ReferenceMap),
            ("user:buffer_label_500", "주변 500m 거리", LegendGroup::SurveyData),
        ] {
            panel.entries.push(LayerTreeEntry {
                layer_key: key.to_owned(),
                label_ko: name.to_owned(),
                group,
                visible: true,
                opacity: 1.0,
                brightness: 0.0,
                read_only: true,
                snap_enabled: false,
                feature_count: 1,
            });
        }
        let dark = Color32::from_rgb(35, 35, 32);
        let purple = Color32::from_rgb(112, 36, 138);
        let muted = ui_colors::ink_muted();
        fn find<'a>(rows: &'a [LayerRowSpec], key: &str) -> &'a LayerRowSpec {
            rows.iter().find(|r| r.key == key).expect("row")
        }

        let map_rows = layer_rows_for_context(&panel, dark, purple, false);
        assert!(!find(&map_rows, "vworld_satellite").off_context);
        assert_eq!(find(&map_rows, "vworld_satellite").ink, dark);
        assert!(find(&map_rows, "feature_line").off_context);
        assert_eq!(find(&map_rows, "feature_line").ink, muted);

        let draw_rows = {
            let _guard = DrawingLayerContextGuard::enter();
            layer_rows(&panel, dark, purple)
        };
        assert!(!find(&draw_rows, "survey_area").off_context);
        assert_eq!(find(&draw_rows, "survey_area").ink, dark);
        assert!(!find(&draw_rows, "vworld_cadastral_wms").off_context);
        assert_eq!(find(&draw_rows, "vworld_cadastral_wms").ink, purple);
        let heritage = find(&draw_rows, "ref_heritage:designated_heritage:국가지정유산");
        assert!(!heritage.off_context);
        assert_eq!(heritage.right_label, Some("번호"));
        for dimmed in ["vworld_satellite", "ref_dem_relief", "user:buffer_label_500", "feature_line"] {
            let row = find(&draw_rows, dimmed);
            assert!(row.off_context, "{dimmed} must be marked off_context in Drawing");
            assert_eq!(row.ink, muted, "{dimmed} caption must use muted ink");
        }
    }
}
