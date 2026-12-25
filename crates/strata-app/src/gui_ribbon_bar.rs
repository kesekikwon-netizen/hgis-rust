//! `gui_ribbon_bar` 는 리본(상단 7그룹)·앱바·스튜디오 탭바·우클릭 메뉴·지역 찾기의
//! 재수출 창구다.
//!
//! 원래 한 파일(2,892줄, 가장 큰 `render_cpp_top_bars` 가 710줄)이던 것을
//! 300줄 규칙(마스터플랜 Chapter 07)에 맞춰 나눴다.
//! Re-exports `AlignSessionState` (`app_state`, `app_state_lifecycle`) and the ribbon layout
//! constants (`UX_RIBBON_GROUPS`, `UX_RIBBON_*`, `ux_ribbon_group_*`, `REGION_*`;
//! target/cpp-ref/src/app/MainWindowRibbon.cpp:248-254) for `gui_shell`, `diag_layout`, and tests.
//!
//! 본문은 이름 하나 바뀌지 않았다. 300줄을 넘던 함수들은 연속 구간으로 잘라
//! `&mut self` 메서드로 옮겼고, 각 메서드 머리의 alias 줄이 원래 지역변수 이름을
//! 되살린다.

#[path = "align_map_input.rs"]
mod align_map_input;
#[path = "align_snap.rs"]
mod align_snap;
#[path = "align_snap_sources.rs"]
mod align_snap_sources;
#[path = "align_snap_worker.rs"]
mod align_snap_worker;
#[path = "align_picker.rs"]
pub(crate) mod align_picker;
#[path = "align_source_pane.rs"]
mod align_source_pane;
#[path = "gui_ribbon_align.rs"]
mod gui_ribbon_align;
#[path = "gui_ribbon_align_actions.rs"]
mod gui_ribbon_align_actions;
#[path = "gui_ribbon_appbar.rs"]
mod gui_ribbon_appbar;
#[path = "gui_ribbon_click_a.rs"]
mod gui_ribbon_click_a;
#[path = "gui_ribbon_click_b.rs"]
mod gui_ribbon_click_b;
#[path = "gui_ribbon_compact.rs"]
mod gui_ribbon_compact;
#[path = "gui_ribbon_consts.rs"]
mod gui_ribbon_consts;
#[path = "gui_ribbon_context_card.rs"]
mod gui_ribbon_context_card;
#[path = "gui_ribbon_draw.rs"]
mod gui_ribbon_draw;
#[path = "gui_ribbon_draw_row.rs"]
mod gui_ribbon_draw_row;
#[path = "gui_ribbon_draw_snap.rs"]
mod gui_ribbon_draw_snap;
#[path = "gui_ribbon_menu_actions.rs"]
mod gui_ribbon_menu_actions;
#[path = "gui_ribbon_menus_a.rs"]
pub(crate) mod gui_ribbon_menus_a;
#[path = "gui_ribbon_menus_b.rs"]
mod gui_ribbon_menus_b;
#[path = "region_map_paint.rs"]
pub(crate) mod region_map_paint;
#[path = "region_map_worker.rs"]
mod region_map_worker;
#[path = "gui_ribbon_region.rs"]
mod gui_ribbon_region;
#[path = "gui_ribbon_region_actions.rs"]
mod gui_ribbon_region_actions;
#[path = "gui_ribbon_region_b.rs"]
mod gui_ribbon_region_b;
#[path = "gui_ribbon_region_modals.rs"]
mod gui_ribbon_region_modals;
#[path = "gui_ribbon_search.rs"]
mod gui_ribbon_search;
#[path = "gui_ribbon_search_zoom.rs"]
mod gui_ribbon_search_zoom;
#[path = "gui_ribbon_snap_assist.rs"]
mod gui_ribbon_snap_assist;
#[path = "gui_ribbon_subtoolbar.rs"]
mod gui_ribbon_subtoolbar;
#[path = "gui_ribbon_tabbar.rs"]
mod gui_ribbon_tabbar;
#[path = "gui_ribbon_tabs.rs"]
mod gui_ribbon_tabs;
#[path = "gui_ribbon_top.rs"]
mod gui_ribbon_top;

pub use gui_ribbon_align::*;
pub use gui_ribbon_consts::*;

#[cfg(test)]
pub(crate) use gui_ribbon_context_card::context_tool_id;

#[cfg(test)]
#[path = "gui_ribbon_tests_align.rs"]
mod tests_align;
#[cfg(test)]
#[path = "gui_ribbon_tests_overlay.rs"]
mod tests_overlay_toggles;
#[cfg(test)]
#[path = "gui_ribbon_ui_polish_tests.rs"]
mod tests_ui_polish;
#[cfg(test)]
#[path = "region_map_tests.rs"]
mod tests_region_map;
#[cfg(test)]
#[path = "region_map_builtin_tests.rs"]
mod tests_region_map_builtin;
