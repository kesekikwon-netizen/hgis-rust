//! 조사 데이터의 기하 타입(지적·유산·시굴·조사구역)과 면적/둘레/중심 계산.
//!
//! `real_survey.rs` 가 300줄 규칙에 맞춰 나눈 파일이다. 옮긴 항목의 이름·필드·동작은 그대로다.

use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct RealCadastralParcel {
    pub jibun: String,
    pub ring: Vec<[f64; 2]>,
    pub center: [f64; 2],
}

#[derive(Debug, Clone)]
pub struct RealHeritagePoly {
    pub layer_name: String,
    pub site_name: String,
    pub is_green: bool,
    pub ring: Vec<[f64; 2]>,
    pub center: [f64; 2],
}

#[derive(Debug, Clone)]
pub struct RealTrenchPoly {
    pub name: String,
    pub ring: Vec<[f64; 2]>,
    pub area_m2: f64,
    pub center: [f64; 2],
}

pub use strata_types::buffer::DistanceRing;

#[derive(Debug, Clone)]
pub struct PendingTrenchReplace {
    pub cells: Vec<strata_geo::trench_plan::Cell>,
    pub area_m2: f64,
    pub target_pct: f64,
    pub existing_count: usize,
}

#[derive(Debug, Clone)]
pub struct RealSurveyData {
    pub survey_name: String,
    pub site_name: String,
    pub survey_rings: Vec<Vec<[f64; 2]>>,
    pub survey_area_m2: f64,
    pub trenches: Vec<RealTrenchPoly>,
    /// Recent generated `trial_trench` layout signatures (up to 8, C++ `TrenchLayerEdit.cpp:31`).
    pub placed_trench_signatures: Vec<String>,
    /// Pending confirmation to overwrite a hand-adjusted `trial_trench` grid (`KaTrenchDialogPlan.cpp:199`).
    pub trench_replace_ask: Option<PendingTrenchReplace>,
    /// Cached / async terrain upslope state for `TrenchGenerator` (`trench_slope_job.rs`).
    pub(crate) trench_slope_cache: crate::trench_place::slope_job::TrenchSlopeCache,
    /// Synced projected coordinate-grid settings for `TrenchGridSnap` (`KaTrenchDialogPlan.cpp:43`).
    pub coord_grid_step_m: f64,
    pub coord_grid_rotation_deg: f64,
    pub coord_grid_origin: [f64; 2],
    pub coord_grid_is_geo: bool,
    /// 주변 거리 경계(C++ user:buffer_ring_<m>·user:buffer_label_<m> 레이어) — 거리(m)마다 경계선과 거리 글자 자리(작업 좌표계).
    pub distance_rings: BTreeMap<u32, DistanceRing>,
    /// 레이어(표 이름)마다 정한 모양 — 「조사구역 그리기 설정」의 선 색·채움·굵기(C++ ka_hgis/style_* 속성).
    pub(crate) layer_styles: BTreeMap<String, crate::survey_style::DomainStyle>,
    /// 레이어(layer_key)마다 메뉴로 바꾼 라벨 — 내용(replaceManagedContent)과 글자 크기(setLabelFontSize). 없으면 처음 모양.
    pub(crate) label_views: BTreeMap<String, LabelView>,
    pub cadastral_parcels: Vec<RealCadastralParcel>,
    pub heritage_polys: Vec<RealHeritagePoly>,
    pub layer_visible: BTreeMap<String, bool>,
    pub label_visible: BTreeMap<String, bool>,
    pub layer_opacity: f32,
    pub layer_brightness: f32,
    pub file_browser_dir: PathBuf,
    pub file_browser_entries: Vec<(String, PathBuf, bool)>,
    pub measure_area_tab: bool,
}

pub fn ring_area_m2(ring: &[[f64; 2]]) -> f64 {
    if ring.len() < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        s += ring[i][0] * ring[j][1] - ring[j][0] * ring[i][1];
    }
    0.5 * s.abs()
}

pub fn ring_perimeter_m(ring: &[[f64; 2]]) -> f64 {
    if ring.len() < 2 {
        return 0.0;
    }
    let mut p = 0.0;
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        let dx = ring[j][0] - ring[i][0];
        let dy = ring[j][1] - ring[i][1];
        p += (dx * dx + dy * dy).sqrt();
    }
    p
}

/// `KaLayerInformationPanel.cpp:74` (`m_size->setRange(1., 72.); m_size->setDecimals(1);`).
pub(crate) const MIN_LABEL_SIZE_PT: f64 = 1.0;
pub(crate) const MAX_LABEL_SIZE_PT: f64 = 72.0;
pub(crate) const MIN_LABEL_SIZE_TENTHS: u16 = 10;
pub(crate) const MAX_LABEL_SIZE_TENTHS: u16 = 720;

/// 레이어 메뉴 「라벨·명칭 속성」과 「표시 설정」이 바꾼 것
/// (C++ `LabelOps.cpp` `ka_hgis/label_font_size`·`label_color`·`label_halo`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct LabelView {
    pub(crate) rule: Option<crate::survey_style::LabelRule>,
    /// Tenths of a point in `10..=720` (`1.0..=72.0` pt, exact for Eq/Hash).
    pub(crate) size_tenths: Option<u16>,
    /// Optional per-layer label ink RGB (`LayerOps::setLabelColor`, `LabelOps.cpp:167-175`).
    pub(crate) color_rgb: Option<[u8; 3]>,
    /// Optional per-layer white halo toggle (`LayerOps::setLabelHalo`, `LabelOps.cpp:181-190`).
    pub(crate) halo: Option<bool>,
}

impl LabelView {
    /// Converts `pt` (`f64`) into clamped tenths `10..=720` (`1.0..=72.0` pt), rejecting non-finite or `<= 0`.
    pub(crate) fn size_tenths_from_pt(pt: f64) -> Option<u16> {
        if !pt.is_finite() || pt <= 0.0 {
            return None;
        }
        let tenths = (pt.clamp(MIN_LABEL_SIZE_PT, MAX_LABEL_SIZE_PT) * 10.0).round() as u16;
        Some(tenths.clamp(MIN_LABEL_SIZE_TENTHS, MAX_LABEL_SIZE_TENTHS))
    }

    /// Returns the stored label size in pt clamped to `1.0..=72.0`, or `default_pt` when unset.
    pub(crate) fn size_pt(&self, default_pt: f64) -> f64 {
        self.size_tenths.map_or(default_pt, |t| {
            f64::from(t.clamp(MIN_LABEL_SIZE_TENTHS, MAX_LABEL_SIZE_TENTHS)) / 10.0
        })
    }

    /// Updates `views[key].size_tenths` from `pt` (`1.0..=72.0`), returning `true` only when changed.
    pub(crate) fn set_size_pt(views: &mut BTreeMap<String, Self>, key: &str, pt: f64, default_pt: f64) -> bool {
        let Some(tenths) = Self::size_tenths_from_pt(pt) else { return false };
        let cur = views.get(key).and_then(|v| v.size_tenths).or_else(|| Self::size_tenths_from_pt(default_pt));
        if cur == Some(tenths) {
            return false;
        }
        views.entry(key.to_owned()).or_default().size_tenths = Some(tenths);
        true
    }

    /// Updates `views[key].color_rgb`, returning `true` only when changed from current or `default_rgb`.
    pub(crate) fn set_color_rgb(views: &mut BTreeMap<String, Self>, key: &str, rgb: [u8; 3], default_rgb: [u8; 3]) -> bool {
        if views.get(key).and_then(|v| v.color_rgb).unwrap_or(default_rgb) == rgb {
            return false;
        }
        views.entry(key.to_owned()).or_default().color_rgb = Some(rgb);
        true
    }

    /// Updates `views[key].halo`, returning `true` only when changed from current (default `true`).
    pub(crate) fn set_halo(views: &mut BTreeMap<String, Self>, key: &str, on: bool) -> bool {
        if views.get(key).and_then(|v| v.halo).unwrap_or(true) == on {
            return false;
        }
        views.entry(key.to_owned()).or_default().halo = Some(on);
        true
    }
}

pub(crate) const UNSELECTED_LABEL_TITLE: &str = "도면을 선택하면 표시 설정이 나옵니다.";
pub(crate) const HIDDEN_LABEL_REASON: &str = "도면 또는 상위 그룹이 꺼져 있습니다. 글자 설정은 기억합니다.";
pub(crate) const REF_LABEL_TOGGLE_REASON: &str = "참조 지도의 글자 표시 여부는 도면에서 관리합니다.";
pub(crate) const NO_LABEL_FIELD_REASON: &str = "표시할 이름이나 번호 항목이 없습니다.";

/// Snapshot of the selected layer's `표시 설정` card (`KaLayerInformationPanel.cpp:133-190`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LabelCardState {
    pub(crate) key: Option<String>,
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) toggle_label: String,
    pub(crate) toggle_checked: bool,
    pub(crate) toggle_enabled: bool,
    pub(crate) tristate: bool,
    pub(crate) reason: String,
    pub(crate) layer_visible: bool,
    pub(crate) is_ref_vector: bool,
    pub(crate) is_sheet_numbers: bool,
    pub(crate) needs_field: bool,
    pub(crate) field_editable: bool,
    pub(crate) area_editable: bool,
    pub(crate) show_area: bool,
    pub(crate) styled: bool,
    pub(crate) fields: Vec<String>,
    pub(crate) active_field: String,
    pub(crate) size_pt: f64,
    pub(crate) color_rgb: [u8; 3],
    pub(crate) halo: bool,
}

impl LabelCardState {
    pub(crate) fn unselected(default_pt: f64) -> Self {
        Self {
            title: UNSELECTED_LABEL_TITLE.to_owned(),
            toggle_label: "글자 표시".to_owned(),
            size_pt: default_pt,
            color_rgb: [31, 35, 40],
            halo: true,
            ..Self::default()
        }
    }

    pub(crate) fn for_sheet_numbers(key: String, name: String, vis: bool, checked: bool, default_pt: f64) -> Self {
        Self {
            key: Some(key),
            title: format!("{name} · 표시 설정"),
            name,
            toggle_label: "번호 표시".to_owned(),
            toggle_checked: checked,
            toggle_enabled: vis,
            reason: if vis { "번호만 켜고 끕니다. 도형은 유지됩니다." } else { HIDDEN_LABEL_REASON }.to_owned(),
            layer_visible: vis,
            is_sheet_numbers: true,
            size_pt: default_pt,
            color_rgb: [31, 35, 40],
            halo: true,
            ..Self::default()
        }
    }

    pub(crate) fn for_ref_label(
        key: String,
        name: String,
        vis: bool,
        caption: &str,
        ll: &crate::ref_vector::data::LabelLook,
    ) -> Self {
        Self {
            key: Some(key),
            title: format!("{name} · 표시 설정"),
            name,
            toggle_label: format!("{caption} 표시"),
            toggle_checked: true,
            reason: if vis { REF_LABEL_TOGGLE_REASON } else { HIDDEN_LABEL_REASON }.to_owned(),
            layer_visible: vis,
            is_ref_vector: true,
            styled: true,
            fields: vec![ll.column.to_owned()],
            active_field: ll.column.to_owned(),
            size_pt: f64::from(ll.size_pt).clamp(MIN_LABEL_SIZE_PT, MAX_LABEL_SIZE_PT),
            color_rgb: ll.ink,
            halo: ll.halo_mm > 0.0 && ll.halo[3] > 0,
            ..Self::default()
        }
    }

    pub(crate) fn from_menu_input(
        key: String,
        name: String,
        vis: bool,
        input: crate::layer_menu_model::LayerMenuInput,
        view: Option<&LabelView>,
        default_pt: f64,
        default_rgb: [u8; 3],
    ) -> Self {
        let supported = input.label.supported;
        let reason = if !vis {
            HIDDEN_LABEL_REASON.to_owned()
        } else if input.vector && input.label.needs_field && input.fields.is_empty() {
            NO_LABEL_FIELD_REASON.to_owned()
        } else if !input.label.reason.is_empty() {
            input.label.reason
        } else if supported {
            format!("{}만 켜고 끕니다. 도형은 유지됩니다.", input.label.caption)
        } else {
            String::new()
        };
        Self {
            key: Some(key), title: format!("{name} · 표시 설정"), name,
            toggle_label: if supported { format!("{} 표시", input.label.caption) } else { "글자 표시".to_owned() },
            toggle_checked: input.labels_visible, toggle_enabled: vis && supported, tristate: false,
            reason, layer_visible: vis, is_ref_vector: false, is_sheet_numbers: false,
            needs_field: input.label.needs_field,
            field_editable: input.vector && input.label.field_editable && !input.fields.is_empty(),
            area_editable: input.vector && input.label.area_editable,
            show_area: input.show_area, styled: input.vector && input.has_labeling && supported,
            fields: input.fields, active_field: input.label.field,
            size_pt: view.map_or(input.label_size_pt, |v| v.size_pt(default_pt)).clamp(MIN_LABEL_SIZE_PT, MAX_LABEL_SIZE_PT),
            color_rgb: view.and_then(|v| v.color_rgb).unwrap_or(default_rgb),
            halo: view.and_then(|v| v.halo).unwrap_or(true),
        }
    }
}
