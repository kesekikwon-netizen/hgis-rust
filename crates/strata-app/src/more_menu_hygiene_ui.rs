//! Confirmation modal for stale staging cleanup (`MainWindowSession.cpp:1038-1064`).

use std::path::PathBuf;

use eframe::egui::{self, Color32};

use super::super::ui_state;
use super::{remove_stale_staging, stale_staging_near, StaleItem, REMOVE_MIN_AGE, SCAN_MIN_AGE};
use crate::app_state::StrataAppState;

#[derive(Debug, Clone)]
pub(crate) struct PendingHygiene {
    pub(crate) items: Vec<StaleItem>,
    pub(crate) protect: Vec<PathBuf>,
    pub(crate) total_bytes: u64,
}

pub(crate) fn open_dialog(app: &mut StrataAppState) {
    let Some(survey_path) = app.survey_path.clone() else {
        app.show_status_message(
            "조사 파일이 없습니다 — 먼저 조사를 연 뒤에 임시 자료를 정리하세요.".to_owned(),
        );
        return;
    };
    let mut protect = vec![survey_path.clone()];
    for entry in &app.left_layers.entries {
        if let Some(spec) = app.ref_vectors.spec_of(&entry.layer_key) {
            protect.push(spec.file.clone());
        }
    }
    for pic in &app.pictures.layers {
        protect.push(pic.file.clone());
    }
    let items = stale_staging_near(&survey_path, &protect, SCAN_MIN_AGE);
    if items.is_empty() {
        app.show_status_message(
            "정리할 임시 자료가 없습니다 — 조사 폴더에 남은 저장·내보내기 임시 자료가 없습니다."
                .to_owned(),
        );
        return;
    }
    let total_bytes = items.iter().fold(0_u64, |acc, i| acc.saturating_add(i.bytes));
    ui_state::set_hygiene(Some(PendingHygiene {
        items,
        protect,
        total_bytes,
    }));
}

pub(crate) fn render_dialog(app: &mut StrataAppState, ctx: &egui::Context) {
    let Some(pending) = ui_state::get_hygiene() else {
        return;
    };
    let mut action: Option<bool> = ctx
        .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        .then_some(false);
    let mb = pending.total_bytes as f64 / (1024.0 * 1024.0);
    egui::Modal::new(egui::Id::unique("ka_more_menu_hygiene_modal"))
        .backdrop_color(Color32::TRANSPARENT)
        .frame(egui::Frame::window(&ctx.global_style()))
        .show(ctx, |ui| {
            ui.set_min_width(360.0);
            ui.heading("임시 자료 정리");
            ui.add_space(4.0);
            ui.label(format!(
                "저장·내보내기 도중 끊겨 조사 폴더에 남은 임시 자료 {}개(약 {:.1} MB)를 지울까요?",
                pending.items.len(),
                mb
            ));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                for item in &pending.items {
                    let name = item.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    ui.label(format!("{} — {name}", item.kind));
                }
            });
            ui.add_space(4.0);
            ui.label("복구 사본과 저장 실패로 남긴 세대는 지우지 않습니다.");
            ui.horizontal(|ui| {
                if ui.button("예").clicked() {
                    action = Some(true);
                }
                if ui.button("아니오").clicked() {
                    action = Some(false);
                }
            });
        });
    if let Some(confirmed) = action {
        ui_state::set_hygiene(None);
        if confirmed {
            let (removed, failed) =
                remove_stale_staging(&pending.items, &pending.protect, REMOVE_MIN_AGE);
            if failed.is_empty() {
                app.show_status_message(format!("임시 자료 정리 — {removed}개를 지웠습니다."));
            } else {
                app.show_status_message(format!(
                    "임시 자료 정리 — {removed}개를 지웠습니다. 실패 {}개.",
                    failed.len()
                ));
            }
        }
    }
}
