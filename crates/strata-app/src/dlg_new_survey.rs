//! `dialogs_download_print` 에서 옮긴 「NewSurvey」 대화상자.
//!
//! 분할 전에는 `render_download_and_print_dialogs` 의 match arm 이었다.

use eframe::egui::{self, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::dialogs_modal::{primary_cta_button, render_strata_modal_header, secondary_modal_button};
use crate::gui_theme_fonts::ui_colors;
use strata_storage::gpkg::validate_survey_name_ko;
use strata_types::crs::WorkCrs;
use strata_types::error::StrataError;

#[path = "dlg_new_survey_ruler.rs"]
mod dlg_new_survey_ruler;

use dlg_new_survey_ruler::paint_longitude_ruler;

pub(crate) fn render_new_survey(app: &mut StrataAppState, ctx: &egui::Context, open: &mut bool) {
    egui::Window::new("ka_modal_new_survey")
        .title_bar(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .fixed_size([
            460.0_f32.min(ctx.content_rect().width() - 32.0),
            440.0_f32.min(ctx.content_rect().height() - 32.0),
        ])
        .frame(ui_colors::active_window_frame(&ctx.global_style()))
        .show(ctx, |ui| {
            render_strata_modal_header(ui, "새 조사 - Strata", open);
            ui.label(egui::RichText::new("조사명").strong().size(13.0));
            if ui
                .add_sized(
                    [440.0, 28.0],
                    egui::TextEdit::singleline(&mut app.modals.new_survey_name)
                        .hint_text("예: 병산동"),
                )
                .changed()
            {
                app.modals.new_survey_error = None;
            }
            // target/cpp-ref/src/app/KaNewSurveyDialog.cpp:166-171 — hide validation text while
            // the trimmed field is empty; keep 「다음」 disabled whenever nameProblem is non-empty.
            let name_problem = validate_survey_name_ko(&app.modals.new_survey_name);
            if !app.modals.new_survey_name.trim().is_empty() {
                if let Err(err_msg) = name_problem {
                    ui.label(
                        egui::RichText::new(err_msg)
                            .size(11.5)
                            .color(ui_colors::danger()),
                    );
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("작업 좌표계").strong().size(13.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("동경 128°를 경계로 나뉩니다")
                            .size(11.0)
                            .color(ui_colors::ink_muted()),
                    );
                });
            });
            // target/cpp-ref/src/app/MainWindowSession.cpp:681-685,
            // target/cpp-ref/src/app/KaNewSurveyDialog.cpp:124-135,172-179,205-212
            let map_lon = crate::tabs_home_map::canvas_center_longitude(
                Some(&app.home_map.viewport),
                app.work_crs.epsg_code(),
            );
            let suggested = suggested_work_crs(map_lon);
            paint_longitude_ruler(ui, map_lon);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for (crs_opt, title, sub) in [
                    (
                        WorkCrs::Epsg5186,
                        "5186 중부원점",
                        "경도 128° 서쪽 · 서울·대전·전주·광주",
                    ),
                    (
                        WorkCrs::Epsg5187,
                        "5187 동부원점",
                        "경도 128° 동쪽 · 강릉·대구·경주·부산",
                    ),
                ] {
                    let selected = app.modals.new_survey_crs == crs_opt;
                    let fill = if selected {
                        ui_colors::gold_wash()
                    } else {
                        ui_colors::tile()
                    };
                    let stroke = if selected {
                        Stroke::new(1.5, ui_colors::gold_bright())
                    } else {
                        Stroke::new(1.0, ui_colors::border_strong())
                    };
                    let text_col = if selected {
                        ui_colors::gold_bright()
                    } else {
                        ui_colors::ink()
                    };
                    let lbl = if suggested == Some(crs_opt) {
                        format!("{title}  추천\n{sub}")
                    } else {
                        format!("{title}\n{sub}")
                    };
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(lbl).size(11.5).color(text_col))
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(ui_colors::RADIUS_CTRL)
                                .min_size(Vec2::new(214.0, 42.0)),
                        )
                        .clicked()
                    {
                        app.modals.new_survey_crs = crs_opt;
                    }
                }
            });
            // target/cpp-ref/src/app/KaNewSurveyDialog.cpp:37-40,172-179 — shown only when
            // suggestedWorkCrs yields an origin; paper look ends after this sentence.
            if let (Some(lon), Some(sug)) = (map_lon, suggested) {
                let zone = match sug {
                    WorkCrs::Epsg5186 => "중부원점(5186)",
                    WorkCrs::Epsg5187 => "동부원점(5187)",
                };
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "지금 지도 중심(동경 {lon:.1}°)은 {zone} 구역입니다."
                    ))
                    .size(11.5)
                    .strong()
                    .color(ui_colors::ink()),
                );
            }
            ui.label(
                egui::RichText::new(
                    "경계 가까운 곳은 발주처·측량 성과의 원점을 따르세요.",
                )
                .size(11.0)
                .color(ui_colors::ink_muted()),
            );
            ui.label(
                egui::RichText::new(
                    "작업 좌표계는 나중에 화면 아래에서 바꿀 수 있습니다.",
                )
                .size(11.0)
                .color(ui_colors::ink_muted()),
            );
            ui.label(
                egui::RichText::new("제출 파일은 언제나 5179로 바뀝니다.")
                    .size(11.0)
                    .color(ui_colors::ink_muted()),
            );
            // 새 조사 파일을 만들지 못한 까닭(같은 이름 파일 등) — 창은 닫지 않는다.
            if let Some(err_msg) = &app.modals.new_survey_error {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(err_msg)
                        .size(11.5)
                        .color(ui_colors::danger()),
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_sized([68.0, 30.0], secondary_modal_button(egui::RichText::new("취소")))
                        .clicked()
                    {
                        app.modals.new_survey_error = None;
                        app.modals.active = None;
                    }
                    let valid = name_problem.is_ok();
                    let start_btn = primary_cta_button(egui::RichText::new("다음"))
                        .min_size(Vec2::new(104.0, 30.0));
                    if ui.add_enabled(valid, start_btn).clicked() {
                        // C++ `MainWindowSession.cpp:690‑701` — 이름 확인 뒤 저장 폴더를
                        // 고르고, 그 폴더에 새 .gpkg 를 만든다. 폴더 선택을 취소하면
                        // 아무 것도 바꾸지 않는다(현재 조사를 그대로 둔다).
                        let dir = rfd::FileDialog::new()
                            .set_title("저장 폴더")
                            .set_directory(app.preferred_survey_dir())
                            .pick_folder();
                        if let Some(dir) = dir {
                            let name = app.modals.new_survey_name.trim().to_owned();
                            let path = dir.join(format!("{name}.gpkg"));
                            let crs = app.modals.new_survey_crs;
                            match strata_storage::gpkg::GpkgRepository::create_new_survey(
                                &path, crs,
                            ) {
                                Ok(_) => {
                                    app.start_new_survey_project_with_path(&name, &path, crs);
                                    app.modals.new_survey_error = None;
                                    app.modals.active = None;
                                }
                                Err(e) => {
                                    app.modals.new_survey_error = Some(new_survey_error_text(&e));
                                }
                            }
                        }
                    }
                });
            });
        });
}

/// 새 조사 파일을 만들지 못했을 때 창에 보일 문구. 같은 이름 거절(`InvalidInput`)과 파일
/// 만들기 오류(`Storage`)는 C++ `SurveyProjectFactory.cpp` errorOut 문구를 앞말 없이 그대로 보인다.
pub(crate) fn new_survey_error_text(e: &StrataError) -> String {
    match e {
        StrataError::InvalidInput(msg) | StrataError::Storage(msg) => msg.clone(),
        other => format!("새 조사를 만들지 못했습니다: {other}"),
    }
}

/// Suggested origin for a WGS84 longitude (`target/cpp-ref/src/app/KaNewSurveyDialog.cpp:205-212`).
#[must_use]
pub(crate) fn suggested_work_crs(longitude: Option<f64>) -> Option<WorkCrs> {
    let lon = longitude?;
    if !lon.is_finite() {
        None
    } else if (126.0..128.0).contains(&lon) {
        Some(WorkCrs::Epsg5186)
    } else if (128.0..130.0).contains(&lon) {
        Some(WorkCrs::Epsg5187)
    } else {
        None
    }
}

#[cfg(test)]
#[path = "dlg_new_survey_tests.rs"]
mod tests;
