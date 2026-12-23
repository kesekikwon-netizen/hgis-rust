//! Test modules that belong to no single production file, kept out of `main.rs` for the 300-line rule.

#[path = "perf_tests.rs"]
mod perf_tests;
#[path = "sound_tests.rs"]
mod sound_tests;
#[path = "sound_tests_ui.rs"]
mod sound_tests_ui;
#[path = "ui_snapshot_support.rs"]
pub(crate) mod ui_snapshot_support;
#[path = "ui_workspace_tests.rs"]
mod ui_workspace_tests;
#[path = "ui_responsive_tests.rs"]
mod ui_responsive_tests;
#[path = "ui_responsive_actions_tests.rs"]
mod ui_responsive_actions_tests;

#[path = "vector_style_ui_tests.rs"]
mod vector_style_ui_tests;
#[path = "w1_perf_tests.rs"]
mod w1_perf_tests;
#[path = "w1_modal_ime_tests.rs"]
mod w1_modal_ime_tests;
#[path = "w1_modal_ime_tests_b.rs"]
mod w1_modal_ime_tests_b;
#[path = "w1_export_status_crs_tests.rs"]
mod w1_export_status_crs_tests;
#[path = "flicker_opt_tests.rs"]
mod flicker_opt_tests;
