//! 리본 우클릭 메뉴 열기와 DEM 메뉴 항목 실행.

use eframe::egui::{self, Pos2};

use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;

impl StrataAppState {
    /// MainWindowRibbon.cpp:390-711 —
    /// 리본 `DEM`/`토양`/`지적`/`수치지형`/`옛 지도`/`더보기` 팝업 메뉴.
    pub(crate) fn open_ribbon_context_menu(&mut self, label: &str, anchor: egui::Rect) {
        self.ribbon.dem_menu_open = false;
        self.ribbon.soil_menu_open = false;
        self.ribbon.cadastral_menu_open = false;
        self.ribbon.topo_menu_open = false;
        self.ribbon.old_map_menu_open = false;
        self.ribbon.more_menu_open = false;
        self.ribbon.context_menu_just_opened = true;
        self.ribbon.context_menu_anchor = Pos2::new(anchor.left(), anchor.bottom() + 2.0);
        match label {
            // 지질 is a plain button in the C++ (MainWindowRibbon.cpp:501-507): no menu.
            "DEM" => self.ribbon.dem_menu_open = true,
            "토양" => self.ribbon.soil_menu_open = true,
            "지적" => self.ribbon.cadastral_menu_open = true,
            "수치지형" => self.ribbon.topo_menu_open = true,
            "옛 지도" => self.ribbon.old_map_menu_open = true,
            "더보기" => {
                self.ribbon.context_menu_anchor =
                    Pos2::new((anchor.right() - 250.0).max(16.0), anchor.bottom() + 2.0);
                self.ribbon.more_menu_open = true;
            }
            _ => {}
        }
    }
    pub(crate) fn run_dem_menu_action(&mut self, item: &str) {
        if item.contains("계정 설정") {
            self.modals.active = Some(ActiveModalDialog::AccountSettings);
        } else if item.contains("DEM 불러오기") {
            self.pick_dem_file();
        } else if item.contains("DEM 표현") {
            self.open_dem_look_dialog();
        } else if item.contains("음영 만들기") {
            // target/cpp-ref/src/app/MainWindow.cpp:1707-1774 — DEM hillshade file dialog (not DemClass).
            self.active_tab = MainTab::Map;
            self.open_dem_hillshade_picker();
        } else if item.contains("등고선") {
            self.active_tab = MainTab::Map;
            self.modals.active = Some(ActiveModalDialog::SurveyContour);
        } else if item.contains("지형분류도") {
            self.start_dem_landform();
        }
    }
}
