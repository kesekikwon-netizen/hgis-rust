//! 상단 검색창(PNU 조립·필지 확대) 및 4단계 행정경계 지역 선택 상태.
//!
//! C++ `KaAddressSearchService::buildPnuCode` / `zoomToParcelExtent` 1:1.
//! `ribbon.rs` 가 300줄 규칙에 맞춰 나눈 파일이다.

/// Drill-down level inside the interactive Korea administrative boundary selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegionMapLevel {
    #[default]
    Nation,
    Sido,
    Sigungu,
    Emd,
}

/// 기본값은 모두 빈칸 — C++ KaRegionLocator 는 시·도를 누르기 전에 시·도·시·군·구·동·번지가 비어 있다
/// (m_sido 기본값, openAddressPopup KaRegionLocator.cpp:205-211).
#[derive(Debug, Clone, Default)]
pub struct KaAppBarSearch {
    pub query: String,
    pub selected_sido: String,
    pub region_popup_open: bool,
    pub address_popup_open: bool,
    pub region_button_rect: Option<[f32; 4]>,
    pub city_input: String,
    pub dong_input: String,
    pub lot_input: String,
    pub search_results_modal: Vec<strata_net::address_search::LocationHit>,
    pub selected_hit_idx: usize,
    pub search_error_modal: Option<String>,
    /// `KaAppBar::focusSearch` (`KaAppBar.cpp:84-87`), armed by Ctrl+F.
    pub focus_search: bool,
    /// Current boundary map drill-down level (`전국` → `시·도` → `시·군·구` → `읍·면`).
    pub region_map_level: RegionMapLevel,
    /// Optional VWorld 2-digit province code (`ctprvn_cd`) for exact child district lookup.
    pub selected_sido_code: String,
    /// Optional VWorld 5-digit district code (`sig_cd`) for exact child dong/eup/myeon lookup.
    pub selected_sig_code: String,
    /// Selected parent `읍`/`면` name while viewing its child `리` boundaries (`RegionMapLevel::Emd`).
    pub selected_emd_name: String,
    /// Optional VWorld 8-digit `emd_cd` prefix for exact child `LT_C_ADRI_INFO` lookup.
    pub selected_emd_code: String,
    /// Verified 10-digit legal dong/ri code (`bjd10`) for authoritative Tier-0 19-digit PNU lookup.
    pub selected_bjd_code: String,
    /// `(canon_sido, city, dong)` that `selected_bjd_code` is bound to (prevents stale PNU codes).
    pub selected_bjd_binding: Option<(String, String, String)>,
    /// EPSG:4326 bounding box of the currently selected admin boundary for direct jump (no POI hijack).
    pub selected_admin_bbox: Option<[f64; 4]>,
    /// EPSG:4326 polygon rings of the currently selected admin boundary for main-map outline highlight.
    pub selected_admin_polygons: Vec<Vec<Vec<[f64; 2]>>>,
    /// Instant right-pane filter text for the current admin level list (cleared on level change).
    pub region_filter: String,
    /// Mountain (`산`) toggle paired with `lot_input` in the `지역` popup.
    pub lot_mountain: bool,
    /// Inline status/error displayed inside the `지역` popup (`Ok(info)` / `Err(message)`).
    pub region_search_status: Option<Result<String, String>>,
    /// Inline multi-hit candidates displayed inside the `지역` popup (never buried behind Foreground).
    pub region_inline_hits: Vec<strata_net::address_search::LocationHit>,
    /// Requests focus on the popup's jibun (`lot_input`) box after clicking a terminal dong/ri.
    pub focus_lot_input: bool,
}

/// Stable id of the address field so Ctrl+F can focus it (`MainWindowRibbon.cpp:240-244`).
pub fn search_edit_id() -> eframe::egui::Id {
    eframe::egui::Id::unique("ka_app_bar_search")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PnuBuildError {
    InvalidBjdCode,
    InvalidBunNumber,
}

impl KaAppBarSearch {
    pub const HGIS_PNU_TOTAL_LENGTH: usize = 19;
    pub const HGIS_BUN_PADDING_WIDTH: usize = 4;
    pub const HGIS_PARCEL_ZOOM_MARGIN_M: f64 = 50.0;

    /// Clears the bound 10-digit legal dong/ri code so manual edits never pass a stale PNU.
    pub fn clear_bjd_binding(&mut self) {
        self.selected_bjd_code.clear();
        self.selected_bjd_binding = None;
    }

    /// Binds a verified 10-digit legal code to `(canon_sido, city, dong)`.
    pub fn set_bjd_binding(&mut self, canon_sido: &str, city: &str, dong: &str, bjd10: &str) {
        let code = bjd10.trim();
        if code.len() == 10 && code.chars().all(|c| c.is_ascii_digit()) {
            self.selected_bjd_code = code.to_owned();
            self.selected_bjd_binding = Some((
                canon_sido.trim().to_owned(),
                city.trim().to_owned(),
                dong.trim().to_owned(),
            ));
        } else {
            self.clear_bjd_binding();
        }
    }

    /// Returns the 10-digit legal code ONLY when it is still bound to `(canon_sido, city, dong)`.
    #[must_use]
    pub fn verified_bjd_code_for(&self, canon_sido: &str, city: &str, dong: &str) -> Option<&str> {
        let code = self.selected_bjd_code.trim();
        if code.len() != 10 || !code.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let (s, c, d) = self.selected_bjd_binding.as_ref()?;
        (s == canon_sido.trim() && c == city.trim() && d == dong.trim()).then_some(code)
    }

    /// Combines `lot_mountain` checkbox and `lot_input`, deduplicating a leading `산`.
    #[must_use]
    pub fn effective_lot_string(&self) -> String {
        let norm = strata_net::address_search::normalize_parcel_input(&self.lot_input);
        if norm.is_empty() {
            return String::new();
        }
        if self.lot_mountain && !norm.starts_with('산') {
            format!("산 {norm}")
        } else {
            norm
        }
    }

    /// C++ `KaAddressSearchService::buildPnuCode` — 10자리 법정동코드 + 산 여부('1'/'2') + 4자리 0패딩 본번 + 4자리 0패딩 부번으로 19자리 표준 PNU 조합
    pub fn build_pnu_code(
        bjd_code10: &str,
        is_mountain: bool,
        main_bun: i32,
        sub_bun: i32,
    ) -> Result<String, (PnuBuildError, String)> {
        let trimmed = bjd_code10.trim();
        if trimmed.len() != 10 || !trimmed.chars().all(|c| c.is_ascii_digit()) {
            return Err((
                PnuBuildError::InvalidBjdCode,
                "법정동 코드는 10자리 숫자여야 합니다.".to_owned(),
            ));
        }
        if !(1..=9999).contains(&main_bun) || !(0..=9999).contains(&sub_bun) {
            return Err((
                PnuBuildError::InvalidBunNumber,
                "본번은 1 이상의 정수여야 합니다.".to_owned(),
            ));
        }
        let m_char = if is_mountain { '2' } else { '1' };
        let pnu = format!("{trimmed}{m_char}{main_bun:04}{sub_bun:04}");
        debug_assert_eq!(pnu.len(), Self::HGIS_PNU_TOTAL_LENGTH);
        Ok(pnu)
    }

    /// C++ `KaAddressSearchService::zoomToParcelExtent` — 필지 외곽 경계 사각형 전 방향에 50.0m 여백 가산
    #[must_use]
    pub fn zoom_to_parcel_extent(parcel_bbox: [f64; 4]) -> [f64; 4] {
        let m = Self::HGIS_PARCEL_ZOOM_MARGIN_M;
        [
            parcel_bbox[0] - m,
            parcel_bbox[1] - m,
            parcel_bbox[2] + m,
            parcel_bbox[3] + m,
        ]
    }
}
