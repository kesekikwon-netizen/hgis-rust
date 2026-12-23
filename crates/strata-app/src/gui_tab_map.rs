//! `gui_tab_map` 은 지도 탭의 재수출 창구다.
//!
//! 원래 한 파일(2,286줄, `render_map_tab_ui` 한 함수가 808줄)이던 것을
//! 300줄 규칙(마스터플랜 Chapter 07)에 맞춰 나눴다.
//! 기존 `crate::gui_tab_map::<이름>` 경로는 그대로 동작한다 —
//! `gui_shell` 이 쓰는 `UX_MAP_*`·`ShellGridConfig`·`GRID_BAND_*`·`scale_bar_*`·`grid_*`,
//! `right_inspector` 가 쓰는 `UX_MAP_RIGHT_WIDTH` 를 모두 여기서 재수출한다.

#[path = "beveled_stroke.rs"]
pub(crate) mod beveled_stroke;
#[path = "gui_tab_map_canvas_overlay.rs"]
mod gui_tab_map_canvas_overlay;
#[path = "gui_tab_map_canvas.rs"]
mod gui_tab_map_canvas;
#[path = "gui_tab_map_capture.rs"]
mod gui_tab_map_capture;
#[path = "gui_tab_map_consts.rs"]
mod gui_tab_map_consts;
#[path = "gui_tab_map_context.rs"]
mod gui_tab_map_context;
#[path = "gui_tab_map_format.rs"]
mod gui_tab_map_format;
#[path = "gui_tab_map_geom.rs"]
mod gui_tab_map_geom;
#[path = "gui_tab_map_grid.rs"]
mod gui_tab_map_grid;
#[path = "gui_tab_map_gridctl.rs"]
mod gui_tab_map_gridctl;
#[path = "gui_tab_map_heritage.rs"]
mod gui_tab_map_heritage;
#[path = "gui_tab_map_hud.rs"]
mod gui_tab_map_hud;
#[path = "gui_tab_map_measure.rs"]
mod gui_tab_map_measure;
#[path = "gui_tab_map_opacity.rs"]
mod gui_tab_map_opacity;
#[path = "gui_tab_map_overlay.rs"]
mod gui_tab_map_overlay;
#[path = "gui_tab_map_search_highlight.rs"]
mod gui_tab_map_search_highlight;
#[path = "gui_tab_map_survey.rs"]
mod gui_tab_map_survey;
#[path = "survey_pattern.rs"]
mod survey_pattern;
#[path = "gui_tab_map_survey_labels.rs"]
mod gui_tab_map_survey_labels;

pub(crate) use gui_tab_map_survey::LABEL_FONT_FAMILY;
pub(crate) use gui_tab_map_survey_labels::{paint_placed_labels, LabelDraw};
#[path = "gui_tab_map_tab.rs"]
mod gui_tab_map_tab;
#[path = "gui_tab_map_vertex.rs"]
pub(crate) mod gui_tab_map_vertex;
#[path = "gui_tab_map_select_box.rs"]
pub(crate) mod gui_tab_map_select_box;
#[path = "gui_tab_map_undo.rs"]
mod gui_tab_map_undo;
#[path = "map_snap.rs"]
pub(crate) mod map_snap;
#[path = "status_bar_snap_chip.rs"]
mod status_bar_snap_chip;

pub use gui_tab_map_consts::*;
pub use gui_tab_map_format::*;
pub use gui_tab_map_geom::*;
pub use gui_tab_map_grid::paint_projected_grid;
#[cfg(test)]
pub(crate) use gui_tab_map_grid::nice_label_stride;

#[cfg(test)]
#[path = "gui_tab_map_tests.rs"]
mod tests_measure_hud;

#[cfg(test)]
#[path = "map_snap_tests.rs"]
mod map_snap_tests;

#[cfg(test)]
#[path = "status_bar_snap_render_tests.rs"]
mod status_bar_snap_render_tests;

#[cfg(test)]
#[path = "parcel_copy_tests.rs"]
mod parcel_copy_tests;

#[cfg(test)]
#[path = "map_ux_perf_tests.rs"]
mod map_ux_perf_tests;
