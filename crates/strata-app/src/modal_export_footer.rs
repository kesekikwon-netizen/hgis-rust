//! `render_export_submit_package` 의 하단 안내·버튼 구간.
//!
//! `modal_export.rs` 가 300줄을 넘어 한 함수의 구간을 옮겼다.
//! 실행 순서는 호출부가 보장한다.
use crate::app_state::StrataAppState;
use crate::submit_package_run::convert_layer_tooltip;
use eframe::egui::{self, Color32, Stroke, Vec2};

const PAPER_INK: Color32 = Color32::from_rgb(30, 30, 28);
const PAPER_MUTED_INK: Color32 = Color32::from_rgb(142, 139, 132);
const PAPER_BORDER: Color32 = Color32::from_rgb(194, 192, 182);
const PAPER_DISABLED_FILL: Color32 = Color32::from_rgb(240, 238, 230);
const PRIMARY_FILL: Color32 = Color32::from_rgb(181, 87, 58);

fn secondary_button(label: &str, min_w: f32, enabled: bool) -> egui::Button<'_> {
    let (fg, fill) = if enabled {
        (PAPER_INK, Color32::WHITE)
    } else {
        (PAPER_MUTED_INK, PAPER_DISABLED_FILL)
    };
    egui::Button::new(egui::RichText::new(label).size(12.5).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0, PAPER_BORDER))
        .corner_radius(6.0)
        .min_size(Vec2::new(min_w, 32.0))
}

pub(crate) fn paint_export_submit_footer(
    app: &mut StrataAppState,
    ui: &mut egui::Ui,
    _open: &mut bool,
    status_txt: &str,
) {
    crate::submit_package_run::paint_submit_phase(app, ui);
    // KaSubmitDialog.cpp:85-105 — 하단 버튼 행 (다시 검수 / 레이어 5179 변환… / 제출 꾸러미 만들기… / 닫기)
    ui.horizontal(|ui| {
        if ui.add(secondary_button("다시 검수", 82.0, true)).clicked() {
            app.modals.checklist_recheck_nonce = app.modals.checklist_recheck_nonce.wrapping_add(1);
            app.modals.submit_result_banner = None;
            let refreshed = crate::modal_export::cached_checklist_snapshot(app);
            app.home_map.draw_guide_message = Some(refreshed.status_txt.clone());
        }
        let _ = status_txt;
        // KaSubmitDialog.cpp:89-91, 139-145 — 선택된 벡터 레이어만 PROJ로 EPSG:5179 SHP 저장.
        let convert_layer = app.convert_layer_name();
        let convert_enabled = convert_layer.is_some();
        let tip = convert_layer_tooltip(convert_layer.as_deref());
        let convert_btn = ui.add_enabled(
            convert_enabled,
            secondary_button("레이어 5179 변환…", 132.0, convert_enabled),
        );
        let convert_btn = if convert_enabled {
            convert_btn.on_hover_text(tip)
        } else {
            convert_btn.on_disabled_hover_text(tip)
        };
        if convert_btn.clicked() {
            match app.convert_selected_to_5179() {
                Ok(_) => app.modals.active = None,
                Err(err) if !err.is_empty() => app.modals.active = None,
                Err(_) => {}
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(secondary_button("닫기", 68.0, true)).clicked() {
                app.submit_phase = None;
                app.modals.submit_result_banner = None;
                app.modals.active = None;
            }
            let export_btn = egui::Button::new(
                egui::RichText::new("제출 꾸러미 만들기…")
                    .color(Color32::WHITE)
                    .strong()
                    .size(13.0),
            )
            .fill(PRIMARY_FILL)
            .stroke(Stroke::NONE)
            .corner_radius(6.0)
            .min_size(Vec2::new(160.0, 32.0));
            // KaSubmitFlow.cpp:81 — the real package (submit_builder), not the placeholder square.
            if ui.add(export_btn).clicked() {
                app.begin_submit_package();
            }
        });
    });
}

#[cfg(test)]
#[path = "modal_export_footer_tests.rs"]
mod tests;
