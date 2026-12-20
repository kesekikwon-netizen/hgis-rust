//! 레이어 목록 우클릭 메뉴의 줄 — C++ `MainWindow::showLayerTreeContextMenu`(MainWindowContextMenus.cpp:176-448)와 가지
//! `menuKind`(:44-67), plus owner-requested single-layer EPSG:5179 SHP export (`layer.export5179`, S3-EXP5179).

use crate::layer_menu_label::LabelInfo;
use crate::survey_area_setup::is_survey_area_key;

#[path = "layer_menu_model_rows.rs"]
mod rows;

use rows::{checkable, collapse_separators, label_menu, row, submenu};
pub(crate) use rows::blank_menu_entries;

/// 동작이 있는 줄의 C++ 객체 이름(스냅 단계가 이름을 &'static str 로 찾는다).
pub(crate) const MENU_IDS: [&str; 23] = [
    "layer.import", "layer.style", "layer.attributes", "layer.draw", "layer.vertices", "layer.merge",
    "layer.area", "layer.trench10", "layer.trench2", "layer.trenchCustom", "layer.offline",
    "layer.zoom", "layer.fullExtent", "layer.labelsVisible", "layer.rename",
    "layer.labelFieldValue", "layer.labelArea", "layer.labelSizeValue", "layer.opacityValue",
    "layer.bottom", "layer.export5179", "layer.clear", "layer.remove",
];

/// menuKind 의 가지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayerMenuKind {
    Area,
    Feature,
    Control,
    Section,
    Trench,
    Reference,
    ExternalVector,
    ExternalRaster,
}

/// :44-63 — 조사 레이어는 layer_key 로(한글 제목이 아니다), 그 밖은 참조·지도 바탕이면 Reference, 아니면 바깥 자료.
pub(crate) fn menu_kind(layer_key: &str, vector: bool, reference: bool) -> LayerMenuKind {
    match layer_key {
        k if vector && is_survey_area_key(k) => LayerMenuKind::Area,
        "control_points" if vector => LayerMenuKind::Control,
        "section_line" if vector => LayerMenuKind::Section,
        "trial_trench" if vector => LayerMenuKind::Trench,
        "feature_poly" | "feature_line" | "artifact_point" if vector => LayerMenuKind::Feature,
        _ if reference => LayerMenuKind::Reference,
        _ if vector => LayerMenuKind::ExternalVector,
        _ => LayerMenuKind::ExternalRaster,
    }
}

/// 도형 형식(래스터는 None).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuGeom {
    Point,
    Line,
    Polygon,
}

/// 메뉴 한 줄(하위 메뉴면 `submenu`). `value` 는 고른 항목(라벨 항목 이름·글자 크기·투명도 %).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MenuRow {
    pub(crate) id: &'static str,
    pub(crate) text: String,
    pub(crate) enabled: bool,
    pub(crate) tooltip: String,
    pub(crate) checked: Option<bool>,
    pub(crate) value: String,
    pub(crate) submenu: Option<Vec<MenuEntry>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MenuEntry {
    Row(MenuRow),
    Separator,
}

/// 메뉴를 만들 때 보는 레이어 상태.
#[derive(Debug, Clone)]
pub(crate) struct LayerMenuInput {
    pub(crate) kind: LayerMenuKind,
    pub(crate) vector: bool,
    pub(crate) valid: bool,
    pub(crate) feature_count: usize,
    pub(crate) geom: Option<MenuGeom>,
    /// m_isOpeningSurvey.
    pub(crate) busy: bool,
    pub(crate) survey_open: bool,
    /// 조사 레이어이고 원본이 지금 조사 파일.
    pub(crate) own_survey: bool,
    pub(crate) read_only: bool,
    /// LayerOps::isReferenceLayer || isCadastralLayer — 편집 줄을 숨긴다.
    pub(crate) reference_or_cadastral: bool,
    /// 원본이 .shp.
    pub(crate) shp: bool,
    /// 공급자 wms + type=xyz.
    pub(crate) xyz: bool,
    pub(crate) at_group_bottom: bool,
    /// layer->opacity().
    pub(crate) opacity: f64,
    pub(crate) label: LabelInfo,
    pub(crate) has_labeling: bool,
    /// vector->labelsEnabled() — 「숨기기」/「보이기」.
    pub(crate) labels_visible: bool,
    /// QGIS 가 보이는 항목(GPKG 는 fid 가 맨 앞).
    pub(crate) fields: Vec<String>,
    pub(crate) current_label_field: String,
    pub(crate) show_area: bool,
    pub(crate) label_size_pt: f64,
    /// True when the layer lacks a known CRS (`srs_id <= 0` or `ref_vectors.is_raw_local`).
    pub(crate) export5179_missing_crs: bool,
    /// True for unloaded file-backed reference/user vector layers whose row count is deferred.
    pub(crate) export5179_count_deferred: bool,
    /// True while a background single-layer EPSG:5179 export is running.
    pub(crate) export5179_running: bool,
}

fn export5179_disabled_reason<'a>(m: &LayerMenuInput, busy: &'a str, invalid: &'a str) -> &'a str {
    if !m.vector {
        "래스터·배경 지도 레이어는 SHP(EPSG:5179)로 내보낼 수 없습니다."
    } else if m.busy {
        busy
    } else if m.export5179_running {
        "이미 EPSG:5179 SHP 내보내기를 실행하고 있습니다. 끝난 뒤 다시 시도하세요."
    } else if !m.valid {
        invalid
    } else if m.export5179_missing_crs {
        "좌표계가 없는 레이어는 EPSG:5179로 내보낼 수 없습니다."
    } else if !m.export5179_count_deferred && m.feature_count == 0 {
        "이 레이어에는 도형이 없습니다."
    } else {
        ""
    }
}

/// 레이어 줄의 메뉴.
pub(crate) fn layer_menu_entries(m: &LayerMenuInput) -> Vec<MenuEntry> {
    let domain = matches!(m.kind, LayerMenuKind::Area | LayerMenuKind::Feature | LayerMenuKind::Control | LayerMenuKind::Section | LayerMenuKind::Trench);
    let invalid = if m.valid { "" } else { "레이어 파일을 찾을 수 없습니다. 자료를 다시 열어 주세요." };
    let empty = if !m.valid { invalid } else if m.vector && m.feature_count == 0 { "이 레이어에는 도형이 없습니다." } else { "" };
    let busy = if m.busy { "조사 파일 처리가 끝난 뒤 다시 실행하세요." } else { "" };
    let not_own = "이 자료가 저장된 조사 파일을 먼저 열어 주세요.";
    let edit_unavailable = if !m.valid { "레이어 파일을 다시 열어 주세요." } else if m.read_only { "읽기 전용 자료입니다. 편집 가능한 조사 자료를 선택하세요." } else { "" };
    let draw_reason = if m.busy { busy } else if domain && !m.own_survey { not_own } else { edit_unavailable };
    let vertex_reason = if m.busy { busy } else if domain && !m.own_survey { not_own } else if !empty.is_empty() { empty } else { edit_unavailable };
    let mut out = vec![MenuEntry::Row(row("layer.import", "레이어 불러오기 (SHP·DXF·GPKG)", busy, "")), MenuEntry::Separator];
    out.push(MenuEntry::Row(row("layer.rename", "이름 바꾸기 (두 번 클릭)", "", "")));
    out.push(MenuEntry::Row(row("layer.style", "면·외곽선 색", if m.vector { invalid } else { "영상 지도는 투명도로 표시를 조절하세요." }, "")));
    let attr_reason = if m.busy { busy } else if domain && !m.own_survey { not_own } else if !empty.is_empty() { empty } else { edit_unavailable };
    out.push(MenuEntry::Row(row("layer.attributes", "도형 속성", if m.vector { attr_reason } else { "영상 지도에는 편집할 도형 속성이 없습니다." }, "")));
    out.push(MenuEntry::Row(label_menu(m)));
    if m.vector && m.shp {
        let items = ["CP949", "EUC-KR", "UTF-8", "System"]
            .iter()
            .map(|v| {
                let mut r = row("layer.encodingValue", if *v == "System" { "이 컴퓨터 설정" } else { v }, invalid, "");
                r.value = (*v).to_owned();
                MenuEntry::Row(r)
            })
            .collect();
        out.push(MenuEntry::Row(submenu("layer.encoding", "깨진 한글 바로잡기", "", "", items)));
    }
    let opacity_reason = if m.valid { "" } else { "레이어 파일을 찾을 수 없습니다. 자료를 다시 열어 주세요." };
    let opacity_items = [0, 20, 40, 50, 60, 80]
        .iter()
        .map(|t| MenuEntry::Row(checkable(row("layer.opacityValue", format!("{t}% 투명하게"), opacity_reason, ""), (m.opacity * 100.0 - f64::from(100 - t)).abs() < 1.0, t.to_string())))
        .collect();
    out.push(MenuEntry::Row(submenu("layer.opacity", "투명도", opacity_reason, "지도에서만 흐리게 보입니다. 자료와 색은 바뀌지 않습니다.", opacity_items)));
    out.push(MenuEntry::Separator);
    out.push(MenuEntry::Row(row("layer.zoom", "이 레이어로 이동", if m.vector { empty } else { invalid }, "")));
    out.push(MenuEntry::Row(row("layer.fullExtent", "전체 보기", "", "")));
    out.push(MenuEntry::Row(row("layer.bottom", "같은 묶음의 맨 아래로", if m.at_group_bottom { "이 묶음에서 이미 맨 아래에 있습니다." } else { "" }, "")));
    let polygon = m.vector && m.geom == Some(MenuGeom::Polygon);
    let editable = m.vector && m.kind != LayerMenuKind::Reference && !m.reference_or_cadastral;
    if editable || polygon || m.kind == LayerMenuKind::Area {
        out.push(MenuEntry::Separator);
    }
    if editable {
        out.push(MenuEntry::Row(row("layer.draw", "그리기·편집 시작", draw_reason, "")));
        if m.geom != Some(MenuGeom::Point) {
            out.push(MenuEntry::Row(row("layer.vertices", "꼭짓점 수정", vertex_reason, "")));
        }
    }
    if editable && polygon {
        let r = row("layer.merge", "폴리곤 묶기", vertex_reason, "지도에서 고른 면 2개 이상을 하나로 묶습니다. Ctrl+Z로 되돌릴 수 있습니다.");
        out.push(MenuEntry::Row(r));
    }
    if polygon {
        out.push(MenuEntry::Row(row("layer.area", if m.kind == LayerMenuKind::Trench { "면적·조사 비율 확인" } else { "면적 확인" }, empty, "")));
    }
    if m.kind == LayerMenuKind::Area {
        let reason = if draw_reason.is_empty() { empty } else { draw_reason };
        let items = [("layer.trench10", "시굴 · 조사구역의 10%"), ("layer.trench2", "표본 · 조사구역의 2%"), ("layer.trenchCustom", "규격 지정·격자 만들기…")];
        let items = items.iter().map(|(id, t)| MenuEntry::Row(row(id, *t, reason, ""))).collect();
        out.push(MenuEntry::Row(submenu("layer.trenchCreate", "시굴격자", reason, "", items)));
    }
    if m.xyz {
        out.push(MenuEntry::Row(row("layer.offline", "오프라인 저장 — 지금 화면 범위", invalid, "")));
    }
    out.push(MenuEntry::Separator);
    let export5179_reason = export5179_disabled_reason(m, busy, invalid);
    let export5179_help = "우클릭한 이 레이어만 EPSG:5179 SHP 파일로 내보냅니다. 원본 파일과 작업 상태는 바꾸지 않습니다.";
    out.push(MenuEntry::Row(row("layer.export5179", "EPSG:5179로 내보내기 (SHP)…", export5179_reason, export5179_help)));
    if domain {
        let reason = if m.busy { busy } else if !m.survey_open { "먼저 조사 파일을 열어 주세요." } else { "" };
        let help = "현재 조사 전체를 검수한 뒤 5179 SHP·조사도면.pdf·MANIFEST 제출 꾸러미를 만듭니다. 검수 오류가 남아 있으면 한 번 묻고 README에 적습니다.";
        out.push(MenuEntry::Row(row("layer.export", "제출 꾸러미 만들기…", reason, help)));
    }
    out.push(MenuEntry::Separator);
    if domain {
        let reason = if m.busy { busy } else if !m.own_survey { not_own } else { empty };
        out.push(MenuEntry::Row(row("layer.clear", "그린 도형 모두 지우기…", reason, "")));
    }
    out.push(MenuEntry::Row(row("layer.remove", "레이어 삭제", busy, "목록에서 제거합니다. 원본 파일은 보존하며 Ctrl+Z로 복원할 수 있습니다.")));
    collapse_separators(out)
}

#[cfg(test)]
#[path = "layer_menu_model_tests.rs"]
mod tests;
