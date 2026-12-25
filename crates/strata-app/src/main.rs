#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(
    unknown_lints,
    float_literal_f32_fallback,
    clippy::chunks_exact_to_as_chunks,
    clippy::drain_collect
)]
pub mod app_state;
pub mod cadastral_download_ui;
pub mod debug_control;
pub mod dem_download_ui;
pub mod dialogs_account;
pub mod dialogs_download_print;
pub mod dialogs_modal;
pub mod download_gauge;
pub mod download_jobs;
pub mod gui_layer_panel;
pub mod gui_ribbon_bar;
pub mod gui_shell;
pub mod gui_tab_drawing;
pub mod gui_tab_home;
pub mod gui_tab_map;
mod gui_tab_map_basemap;
pub mod gui_tab_terrain3d;
pub mod gui_theme_fonts;
pub mod left_layer_panel;
pub mod ngii_topographic_ui;
pub mod real_survey;
pub mod ribbon;
pub mod ribbon_icon_svg;
pub mod ribbon_icon_svg_part1;
pub mod ribbon_icon_svg_part2;
pub mod ribbon_icons;
pub mod right_inspector;
pub mod sound;
mod sound_output;
mod sound_synth;
pub mod svg_curve_flatten;
pub mod svg_path_paint;
pub mod svg_path_tokenize;
pub mod tab_drawing;
pub mod tabs_home_map;
pub mod verify_harness;

pub(crate) fn main_window_viewport(icon_data: std::sync::Arc<eframe::egui::IconData>, start_maximized: bool) -> eframe::egui::ViewportBuilder {
    eframe::egui::ViewportBuilder::default()
        .with_title("Strata").with_icon(icon_data).with_position([16.0, 16.0])
        .with_inner_size([1280.0, 900.0]).with_min_inner_size([480.0, 320.0])
        .with_active(true).with_visible(true).with_maximized(start_maximized).with_transparent(false)
}

struct MainThreadProjCacheGuard;
impl Drop for MainThreadProjCacheGuard {
    fn drop(&mut self) { strata_engine::clear_thread_transformer_cache(); }
}

fn main() -> std::process::ExitCode {
    let _proj_cache_guard = MainThreadProjCacheGuard;
    let args: Vec<String> = std::env::args().collect();
    strata_net::network::apply_startup_args(&args);
    if args.iter().any(|a| a == "--smoke-quit" || a == "--smoke") {
        let app = app_state::StrataAppState::new_startup();
        println!("{}", app.smoke_summary());
        let (ok, report) = verify_harness::run_cpp_smoke_suite_report();
        println!("{report}");
        return if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE };
    }
    if args.iter().any(|a| a == "--diag-layout") {
        diag_layout::run();
        return std::process::ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--verify-all") {
        let gates = verify_harness::run_v1_to_v10_verification_harness();
        for g in &gates {
            println!(
                "[{}] {} — {}: {}",
                if g.passed { "PASS" } else { "FAIL" },
                g.gate_id,
                g.title_ko,
                g.detail
            );
        }
        if gates.iter().any(|g| !g.passed) {
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }
    // --snap <폴더> --snap-steps 액션:이름,액션:이름 이면 스스로 캡처하고 끝난다.
    let snap_dir = args
        .iter()
        .position(|a| a == "--snap")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let snap_steps = args
        .iter()
        .position(|a| a == "--snap-steps")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default();
    // SEC2 — 예전 Rust 판이 C++ 이 못 읽는 꼴로 쓴 계정 비밀번호를 진짜 DPAPI 로 한 번 바꾼다. 보통으로 켤 때만
    // (--snap·--smoke-quit·--verify-all·시험에서는 하지 않는다). 아래 창의 계정 읽기가 바뀐 파일을 읽는다.
    if snap_dir.is_none() {
        let config_dir = strata_secrets::accounts::AccountSettings::user_config_dir();
        let report = strata_secrets::account_migration::migrate_legacy_rust_passwords(&config_dir);
        if report.failed > 0 {
            eprintln!("[계정] 예전 꼴 비밀번호 {}개를 바꾸지 못했습니다(파일은 그대로)", report.failed);
        }
    }

    const APP_ICON_RGBA: &[u8] = include_bytes!("../../../data/theme/ka-hgis-app-paper-96.rgba");
    let icon_data = std::sync::Arc::new(eframe::egui::IconData {
        rgba: APP_ICON_RGBA.to_vec(),
        width: 96,
        height: 96,
    });
    // C++ `MainWindow.cpp:243,277` — `resize(1280, 900)` 뒤 `showMaximized()`.
    // 화면 배율이 200% 인 노트북에서는 논리 1600×860 이 실제 3200×1720 픽셀이 되어
    // 화면(1920×1080)을 넘고, 리본 오른쪽 절반이 화면 밖으로 나간다.
    // 최대화로 시작해 화면 안에 항상 들어오게 한다.
    let start_maximized = std::env::var("KA_HGIS_WINDOWED").is_err();
    let main_window = main_window_viewport(icon_data, start_maximized);
    // Owner directive (2026-12-20): launch directly on Home with no startup splash or double set_fonts.
    let options = eframe::NativeOptions { viewport: main_window, centered: false, renderer: eframe::Renderer::Glow, ..Default::default() };
    if let Err(err) = eframe::run_native(
        "Strata",
        options,
        Box::new(|cc| {
            let mut state = app_state::StrataAppState::new_startup();
            // C++ 앱과 같은 사용자 ini(최근 조사·마지막 폴더). --snap 은 읽기만 하고 임시 사본에 쓴다(S0).
            let ini = user_settings::user_settings_ini();
            if let Some(dir) = snap_dir.clone() {
                state.snap = Some(snap_shot::SnapRequest::parse(&dir, &snap_steps));
                state.attach_user_settings_for_snap(ini, &snap_shot_run::snap_temp_dir());
            } else {
                state.attach_user_settings_async(ini, Some(cc.egui_ctx.clone()));
                state.load_rust_startup_settings();
            }
            gui_theme_fonts::ui_colors::set_active_theme(state.display_options.app_theme);
            gui_theme_fonts::configure_korean_fonts_and_theme(&cc.egui_ctx, &state.theme);
            state.theme_dirty = false;
            Ok(Box::new(state))
        }),
    ) {
        eprintln!("Strata GUI 실행 오류: {err}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
#[cfg(test)]
#[path = "svg_path_paint_tests.rs"]
mod svg_path_paint_tests;

mod basemap_cadastral;
mod extent_history;
mod home_connection_model;
mod home_text;
mod ime_guard;
mod map_context_menu_model;
mod map_wheel_zoom;
mod status_bar_text;
mod edit_geometry_repair;
mod draw_sketch;
mod checklist_state;
mod checklist_state_fields;
mod checklist_state_geometry;
mod survey_measure;
mod feature_pick;
mod survey_area_setup;
mod dlg_survey_area;
mod feature_form;
mod feature_form_state;
mod app_state_feature_form;
mod dlg_feature_form;
mod feature_record;
mod app_state_feature_record;
mod dlg_feature_record;
mod dlg_feature_record_figure;
mod feature_card;
mod app_state_check_targets;
mod app_state_feature_card;
mod ri_attr_card_rows;
mod layer_menu_label;
mod snap_shot_steps;
mod layer_menu_model;
mod layer_menu_input;
mod menu_popup;
mod app_state_layer_menu;
mod dlg_rename_layer;
mod app_state_layer_remove;
mod app_state_home_facts;
mod rust_settings;
mod user_settings;
mod basemap_cadastral_jobs;
mod basemap_tile_key;
mod basemap_fetch;
mod basemap_mesh;
mod basemap_paint;
mod basemap_tiles;
mod ref_tile_layers;
mod ref_vector;
mod topo_download;
mod diag_layout;
mod snap_shot;
mod snap_shot_run;
mod shutdown_hub;
mod cad_crs_stated;
mod cad_crs_notice;
mod dlg_cad_import_notice;
mod dlg_cadastral_download;
mod dlg_drawing_print;
mod dlg_heritage_browser;
mod heritage_run;
mod heritage_receipt;
mod heritage_run_start;
mod sheet_numbers;
mod dlg_heritage_region_select;
mod dlg_new_survey;
mod dlg_pdf_preparing;
mod dlg_survey_contour;
mod dlg_topographic_import;
mod dlg_trench_generator;
mod trench_place;

#[cfg(test)]
#[path = "dialogs_download_print_tests.rs"]
mod dialogs_download_print_tests;
mod modal_control;
mod modal_export;
mod modal_export_footer;
mod modal_export_table;
mod submit_package_run;
mod modal_paper_account;
mod modal_reference;
mod modal_reference_data;
mod modal_style;
mod modal_style_demclass;
mod modal_survey;
mod modal_types;

#[cfg(test)]
#[path = "dialogs_modal_tests.rs"]
mod dialogs_modal_tests;
#[cfg(test)]
#[path = "dialogs_modal_tests_b.rs"]
mod dialogs_modal_tests_b;

mod modal_controller_state;
mod modal_controller_impl;
mod modal_topo_rows;

#[cfg(test)]
#[path = "dialogs_modal_tests_c.rs"]
mod dialogs_modal_tests_c;

mod shell_workspace;
mod shell_dialogs;
mod survey_style;
mod feature_style;
mod modal_vector_style;
mod survey_paint_layers;
mod survey_folder;
#[cfg(test)]
#[path = "gui_shell_tests_a.rs"]
mod gui_shell_tests_a;
#[cfg(test)]
#[path = "gui_shell_tests_b.rs"]
mod gui_shell_tests_b;
mod ri_body;
mod ri_body_cards;
mod ri_attr_card;
mod ri_layer_card;
mod ri_types;
#[cfg(test)]
#[path = "ri_tests.rs"]
mod ri_tests;
#[cfg(test)]
#[path = "ui_interaction_tests.rs"]
mod ui_interaction_tests;
#[cfg(test)]
#[path = "basemap_tests.rs"]
mod basemap_tests;
#[cfg(test)]
#[path = "basemap_mesh_tests.rs"]
mod basemap_mesh_tests;
#[cfg(test)]
#[path = "net0c_tests.rs"]
mod net0c_tests;
pub mod perf_bench;
pub mod perf_recorder;
pub mod perf_stats;
#[cfg(test)]
mod test_mods;
