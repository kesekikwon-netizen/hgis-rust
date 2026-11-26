//! R7 — ribbon 「GeoTIFF」 is active on the Map tab and muted with `mapTabOnlyReason()` on other tabs
//! (`target/cpp-ref/src/app/MainWindowRibbon.cpp:566-573`, `MainWindowExport.cpp:57-98`).

use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;

#[test]
fn geotiff_chip_is_map_tab_only_and_enabled_on_map_tab() {
    use super::super::gui_ribbon_draw::{deferred_ribbon_tooltip, map_tab_only_ribbon_tooltip, MAP_TAB_ONLY_TOOLTIP};
    assert_eq!(deferred_ribbon_tooltip("GeoTIFF"), None);
    assert_eq!(map_tab_only_ribbon_tooltip("GeoTIFF", MainTab::Map), None);
    assert_eq!(map_tab_only_ribbon_tooltip("GeoTIFF", MainTab::Drawing), Some(MAP_TAB_ONLY_TOOLTIP));
    assert_eq!(map_tab_only_ribbon_tooltip("GeoTIFF", MainTab::Home), Some(MAP_TAB_ONLY_TOOLTIP));

    // Off the Map tab, a click does nothing.
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Drawing;
    app.handle_ribbon_click("GeoTIFF");
    assert_eq!(app.home_map.draw_guide_message, None, "no message off map tab");
    assert!(app.modals.active.is_none(), "no dialog off map tab");
    assert_eq!(app.active_tab, MainTab::Drawing, "tab unchanged");

    // On the Map tab with no layers, C++ reports the empty-map message instead of opening a save dialog.
    let mut map_app = StrataAppState::new_startup();
    map_app.active_tab = MainTab::Map;
    map_app.handle_ribbon_click("GeoTIFF");
    assert_eq!(
        map_app.home_map.draw_guide_message.as_deref(),
        Some("내보낼 지도 레이어가 없습니다.")
    );
    assert!(map_app.modals.active.is_none());
}

/// MainWindowRibbon.cpp:709-711 — 「더보기」 is an InstantPopup. This arm used to open AccountSettings.
#[test]
fn more_ribbon_click_opens_the_menu_and_not_account_settings() {
    let mut app = StrataAppState::new_startup();
    app.handle_ribbon_click("더보기");
    assert!(app.ribbon.more_menu_open, "더보기 did not open its menu");
    assert_ne!(app.modals.active, Some(ActiveModalDialog::AccountSettings));
    assert!(app.modals.active.is_none());
}
