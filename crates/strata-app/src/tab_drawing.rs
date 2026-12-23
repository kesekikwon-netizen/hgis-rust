use strata_check_export::checklist_engine::{ChecklistEngine, ChecklistFinding};
use strata_layout::sheet_composer::{DrawingSheet, SheetOrientation, SheetPaperSize};
use strata_types::crs::SubmitCrs;

#[derive(Debug, Clone)]
pub struct DrawingTabState {
    pub title_ko: String,
    pub sheet: DrawingSheet,
    pub last_findings: Vec<ChecklistFinding>,
    /// KaDrawingStudio.cpp:233-252 decorationSizePercent (75/100/125/150)
    pub decoration_size_percent: u32,
    /// KaDrawingStudio.cpp:822-838 m_adjustBar — 지도 조정 모드
    pub map_adjust_active: bool,
    /// True only during active pointer drag inside 「지도 조정」 (never stalls idle mode).
    pub(crate) map_adjust_dragging: bool,
    /// KaDrawingCoordCallout.cpp — 용지 위 좌표점 콜아웃
    pub coord_callout_mode: bool,
    pub coord_callouts: Vec<CoordCallout>,
    /// Sheet-only move and placement history (target/cpp-ref/src/app/KaDrawingStudio.cpp:3476-3507).
    pub(crate) undo: crate::gui_tab_drawing::gui_tab_drawing_undo::SheetUndo,
    /// Map-frame context menu anchor (target/cpp-ref/src/app/KaDrawingStudio.cpp:318-350).
    pub(crate) context_menu_pos: Option<eframe::egui::Pos2>,
    /// 도면 지도 칸의 가운데(작업 좌표계) — 없으면 지도 화면 가운데(C++ studioMapExtent), 「레이어를 가운데」가 정한다.
    pub sheet_center: Option<[f64; 2]>,
    /// Where the user put the items of the sheet: the way from where the sheet places them itself, in
    /// millimetres of paper.
    pub item_offsets_mm: std::collections::BTreeMap<SheetItem, [f32; 2]>,
    /// Manual legend dimensions in paper mm (target/cpp-ref/src/app/KaDrawingStudio.cpp:3370-3407).
    pub(crate) legend_size_mm: Option<[f32; 2]>,
    /// Last painted legend box size in paper mm (used as display seed for W/H controls before resize).
    pub(crate) last_legend_size_mm: Option<[f32; 2]>,
    /// Interactive Drawing Studio viewport zoom (1.0 = fit to desk; range 0.05..=40.0).
    pub sheet_view_zoom: f32,
    /// Interactive Drawing Studio viewport pan in logical screen points (unclamped).
    pub sheet_view_pan_px: [f32; 2],
    /// True while middle mouse button is actively panning the Drawing Studio desk.
    pub(crate) sheet_middle_panning: bool,
    /// True while Legend body or resize handle is actively being dragged on the canvas.
    pub(crate) canvas_legend_drag_active: bool,
    /// True while right-panel `범례 창 (mm)` DragValue is actively being dragged.
    pub(crate) panel_legend_drag_active: bool,
    /// Occurrence-indexed IDs of legend rows individually hidden by the user (auto-reflows remaining rows).
    pub hidden_legend_rows: std::collections::BTreeSet<String>,
    /// Screen rects of visible legend rows from the last interactive paint (for hover `×` click-delete).
    pub(crate) legend_row_rects: Vec<(String, eframe::egui::Rect)>,
    /// Paper-mm legend row rects relative to `leg_r.min` (zoom/pan-invariant hit-test).
    pub(crate) legend_row_rects_mm: Vec<(String, strata_layout::sheet_composer::SheetRectMm)>,
    /// Full `(row_id, display_label)` list of visible rows from the last paint (for right-panel item delete UI).
    pub(crate) last_legend_all_rows: Vec<(String, String)>,
    /// The items as they were painted last: where the sheet places each (screen points) and how far it is
    /// moved. For overlays and tests.
    pub(crate) item_rects: Vec<(SheetItem, eframe::egui::Rect, eframe::egui::Vec2)>,
    /// Base rects in paper millimetres (zoom/pan-invariant pre-paint hit projection).
    pub(crate) item_base_mm: Vec<(SheetItem, strata_layout::sheet_composer::SheetRectMm)>,
    /// The scale box (KaDrawingStudio.cpp:1061-1082): a number typed and not applied yet, with the sheet's
    /// scale it was typed against.
    pub(crate) scale_entry: Option<(u32, u32)>,
    /// The item the user clicked last (KaDrawingStudio's select tool), and the items Delete took off the paper
    /// (the legend and the title block are off while `sheet.legend_visible` / `title_block_visible` are false).
    pub(crate) selected_item: Option<SheetItem>,
    pub(crate) removed_items: std::collections::BTreeSet<SheetItem>,
    /// The last words the sheet gave while its tab was shown (C++ `kaLastStatus`), and the guide message as
    /// it was at the last frame, to see new words come.
    pub(crate) status: Option<String>,
    pub(crate) seen_guide: Option<String>,
    /// How many screen points one millimetre of paper had when the sheet was painted last.
    pub(crate) screen_px_per_mm: Option<f32>,
    /// The paper and its map frame on the screen when the sheet was painted last.
    pub(crate) paper_on_screen: Option<[eframe::egui::Rect; 2]>,
    /// What 「도면 목록」 asks now: a name, or whether to replace, open or take out a kept sheet.
    pub(crate) sheet_ask: Option<crate::gui_tab_drawing::gui_tab_drawing_sheets::SheetAsk>,
    /// The PDF of the sheet being made (「PDF 내보내기」).
    pub(crate) pdf: crate::gui_tab_drawing::gui_tab_drawing_print::SheetPdfSlot,
    /// KaDrawingSheetSet.cpp — 보관한 도면 목록
    pub stored_sheets: Vec<StoredSheet>,
    /// KaDrawingSheetSet.cpp:135 팝업 열림 상태
    pub sheet_set_menu_open: bool,
    /// KaTerrain3dLayoutStudio.cpp — 3D 입체지형 조판 모드
    pub terrain3d_layout_active: bool,
    /// Layer the drawing card adjusts (`KaDrawingStudio.cpp:2565` `m_railLayer`).
    pub(crate) rail_layer: Option<String>,
    /// This frame's card press, so the sheet map does not pan under it.
    pub(crate) rail_pointer_owns: bool,
    /// Layout map cache generation (`KaDrawingStudio.cpp:1211` `invalidateCache`).
    pub(crate) map_cache_epoch: u64,
    /// Brightness of a drawing raster that is not a picture row. Pictures keep theirs on the layer.
    pub(crate) rail_brightness: std::collections::BTreeMap<String, i32>,
    /// C++ `ka_hgis/user_composed` (`KaDrawingStudio.cpp:3637`, `LayoutService.cpp:1176-1178`).
    /// False until the user confirms paper setup or edits the active working sheet.
    pub user_composed: bool,
    /// Preserves an existing unreadable or future-version `.strata-sheets.json` on save until
    /// the user explicitly edits the drawing in this session.
    pub(crate) preserve_unreadable_sidecar: bool,
    /// Whether Drawing-tab `layout_labels` mode is active for `ref_heritage:*` layers
    /// (`target/cpp-ref/src/core/LayerLabelControls.cpp:98-102`, `HeritageLayoutNumbers.cpp:744`).
    pub(crate) layout_labels_active: bool,
    /// Last sheet heritage badges painted for the legend so `sheet_legend_pdf_names()`
    /// stays consistent with the painted legend (`HeritageLayoutNumbers.cpp:1237-1316`).
    pub(crate) legend_badges: std::sync::Arc<[crate::sheet_numbers::Badge]>,
}

/// An item of a sheet that the user can take with the mouse and put somewhere else on the paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SheetItem {
    Legend,
    TitleBlock,
    NorthArrow,
    ScaleBar,
    ScaleText,
    CrsLabel,
}

/// KaDrawingCoordCallout.cpp — 용지 위 좌표점 하나
#[derive(Debug, Clone)]
pub struct CoordCallout {
    /// Its place on the ground in the work CRS: easting, northing. The point is drawn where this is on the
    /// sheet now (KaDrawingStudio.cpp:1796, `m_coordMapPts`); its letter comes from its order (A, B, C …).
    pub ground: [f64; 2],
}

/// A kept sheet of 「도면 목록」 (KaDrawingSheetSet.cpp:51-129): the whole working sheet as it was — paper, scale,
/// items, the middle of its map, its coordinate points, its title — with the layer set of the same name
/// (KaDrawingLayerSets.cpp:42-60: which rows of the legend were checked).
#[derive(Debug, Clone)]
pub struct StoredSheet {
    pub title: String,
    pub sheet: DrawingSheet,
    pub drawing_title: String,
    pub sheet_center: Option<[f64; 2]>,
    pub item_offsets_mm: std::collections::BTreeMap<SheetItem, [f32; 2]>,
    pub(crate) legend_size_mm: Option<[f32; 2]>,
    pub removed_items: std::collections::BTreeSet<SheetItem>,
    pub hidden_legend_rows: std::collections::BTreeSet<String>,
    pub coord_callouts: Vec<CoordCallout>,
}

impl Default for DrawingTabState {
    fn default() -> Self {
        let sheet = DrawingSheet::new(SheetPaperSize::A4, SheetOrientation::Portrait);
        let last_findings = ChecklistEngine::evaluate_sheet(&sheet, SubmitCrs::Epsg5179, true);
        Self {
            title_ko: "조사도면".to_owned(),
            sheet,
            last_findings,
            decoration_size_percent: 100,
            map_adjust_active: false,
            map_adjust_dragging: false,
            coord_callout_mode: false,
            coord_callouts: Vec::new(),
            undo: Default::default(),
            context_menu_pos: None,
            sheet_center: None,
            item_offsets_mm: std::collections::BTreeMap::new(),
            legend_size_mm: None,
            last_legend_size_mm: None,
            sheet_view_zoom: 1.0,
            sheet_view_pan_px: [0.0, 0.0],
            sheet_middle_panning: false,
            canvas_legend_drag_active: false,
            panel_legend_drag_active: false,
            hidden_legend_rows: std::collections::BTreeSet::new(),
            legend_row_rects: Vec::new(),
            legend_row_rects_mm: Vec::new(),
            last_legend_all_rows: Vec::new(),
            item_rects: Vec::new(),
            item_base_mm: Vec::new(),
            scale_entry: None,
            selected_item: None,
            removed_items: std::collections::BTreeSet::new(),
            status: None,
            seen_guide: None,
            screen_px_per_mm: None,
            paper_on_screen: None,
            sheet_ask: None,
            pdf: crate::gui_tab_drawing::gui_tab_drawing_print::SheetPdfSlot::default(),
            stored_sheets: Vec::new(),
            sheet_set_menu_open: false,
            terrain3d_layout_active: false,
            rail_layer: None,
            rail_pointer_owns: false,
            map_cache_epoch: 0,
            rail_brightness: std::collections::BTreeMap::new(),
            user_composed: false,
            preserve_unreadable_sidecar: false,
            layout_labels_active: false,
            legend_badges: std::sync::Arc::from([]),
        }
    }
}

impl DrawingTabState {
    /// Marks the active working sheet as user-composed (`KaDrawingStudio::markUserComposed`, `:3637`).
    pub fn mark_user_composed(&mut self) {
        self.user_composed = true;
    }

    pub fn set_paper_and_orientation(&mut self, size: SheetPaperSize, ori: SheetOrientation) {
        self.sheet.change_paper(size, ori);
        self.last_findings = ChecklistEngine::evaluate_sheet(&self.sheet, SubmitCrs::Epsg5179, true);
    }

    pub const HGIS_DPI_DRAFT: i32 = 150;
    pub const HGIS_DPI_STANDARD: i32 = 300;
    pub const HGIS_DPI_HIGH: i32 = 600;

    /// C++ `KaDrawingStudio::validateExportDpi` — 150 / 300 / 600 DPI 표준 규격 검증 및 클램핑 1:1
    #[must_use]
    pub const fn validate_export_dpi(requested_dpi: i32) -> i32 {
        if requested_dpi <= 175 {
            Self::HGIS_DPI_DRAFT
        } else if requested_dpi <= 450 {
            Self::HGIS_DPI_STANDARD
        } else {
            Self::HGIS_DPI_HIGH
        }
    }

    /// C++ `KaDrawingStudio::syncMapExtentToFrame(preserveScale)` — 축척 고정 잠금 시 프레임 크기 기준으로 지상 BBOX 재계산 1:1
    #[must_use]
    pub fn sync_map_extent_to_frame(center_xy: [f64; 2], current_scale_denom: f64, frame_w_mm: f64, frame_h_mm: f64, preserve_scale: bool) -> ([f64; 4], f64) {
        let scale = if preserve_scale && current_scale_denom > 0.0 { current_scale_denom } else { 1_000.0 };
        let half_w_m = scale * (frame_w_mm.max(1.0) / 1000.0) * 0.5;
        let half_h_m = scale * (frame_h_mm.max(1.0) / 1000.0) * 0.5;
        ([center_xy[0] - half_w_m, center_xy[1] - half_h_m, center_xy[0] + half_w_m, center_xy[1] + half_h_m], scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_drawing_studio_dpi_validation_72_200_1200_and_preserve_scale_sync() {
        assert_eq!(DrawingTabState::validate_export_dpi(72), 150);
        assert_eq!(DrawingTabState::validate_export_dpi(200), 300);
        assert_eq!(DrawingTabState::validate_export_dpi(1200), 600);

        let (bbox, scale) = DrawingTabState::sync_map_extent_to_frame([200_000.0, 500_000.0], 2_500.0, 200.0, 100.0, true);
        assert!((scale - 2_500.0).abs() < 1e-6);
        assert!((bbox[2] - bbox[0] - 500.0).abs() < 1e-6);
        assert!((bbox[3] - bbox[1] - 250.0).abs() < 1e-6);
    }
}
