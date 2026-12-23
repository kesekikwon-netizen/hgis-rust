//! 오른쪽 「속성」 카드 — C++ `KaFeatureCard` 새 모양(KaFeatureCard.cpp:70-125 틀, KaFeatureCardPlate.cpp:22-110 머리판)과
//! 패널 문장(KaInspectorPanel.cpp:164-173). 값·고침은 feature_card.rs·app_state_feature_card.rs, 줄은 ri_attr_card_rows.rs.
//! 창(모달)이 열려 있으면 카드는 흐려 누를 수 없다(C++ 창 뒤의 카드).

use eframe::egui::{self, Color32, RichText, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::feature_card::{CardState, CardView};
use crate::gui_theme_fonts::ui_colors;
use crate::ri_attr_card_rows::{control_rows, ledger, period_band};

fn sentence(ui: &mut egui::Ui, text: &str) {
    ui.add_space(16.0);
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ui_colors::ink_muted())).wrap());
    ui.add_space(16.0);
}

// Inspector attribute-tab sentence for the four states present before read-only reference cards are wired
// (target/cpp-ref/src/app/KaInspectorPanel.cpp:162-174, target/cpp-ref/src/app/KaFeatureCardEditors.cpp:212-216).
fn attribute_panel_sentence(drawing: bool, has_card: bool) -> &'static str {
    match (drawing, has_card) {
        (true, false) => "도형을 다 그리면 그 기록이 여기에 나옵니다.",
        (true, true) => "그리는 중에도 여기서 바로 고칠 수 있습니다. 지도를 누르면 이어서 그립니다.",
        (false, false) => "지도에서 도형 하나를 고르면 기록이 여기에 나옵니다.",
        (false, true) => "",
    }
}

impl StrataAppState {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn render_ri_attribute_card(&mut self, ui: &mut egui::Ui) {
        self.drop_card_if_gone();
        let view = self.card_view_now();
        self.render_ri_attribute_card_with(ui, view);
    }

    pub(crate) fn render_ri_attribute_card_with(&mut self, ui: &mut egui::Ui, view: Option<CardView>) {
        // Drawing covers polygon, line, and point capture (target/cpp-ref/src/app/MainWindowFeatureCard.cpp:60,72).
        let drawing = Self::is_capture_tool(self.active_tool);
        let selected_layer = self.selected_layer_entry_cloned();
        let enabled = !self.modal_window_open();

        if let Some(view) = view {
            let msg = attribute_panel_sentence(drawing, true);
            if !msg.is_empty() {
                sentence(ui, msg);
            }
            ui.add_enabled_ui(enabled, |ui| self.render_card_body(ui, &view));
            if let Some(entry) = selected_layer {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(4.0);
                egui::CollapsingHeader::new(
                    RichText::new(format!("선택한 레이어 설정 · {}", entry.label_ko))
                        .size(12.0)
                        .strong()
                        .color(ui_colors::ink()),
                )
                .id_salt("ri_selected_layer_section")
                .default_open(false)
                .show(ui, |ui| {
                    ui.add_enabled_ui(enabled, |ui| self.render_ri_layer_properties(ui, &entry));
                });
            }
            return;
        }

        if drawing {
            sentence(ui, attribute_panel_sentence(true, false));
            if let Some(entry) = selected_layer {
                ui.separator();
                ui.add_space(4.0);
                ui.add_enabled_ui(enabled, |ui| self.render_ri_layer_properties(ui, &entry));
            }
            return;
        }

        if let Some(entry) = selected_layer {
            ui.add_enabled_ui(enabled, |ui| self.render_ri_layer_properties(ui, &entry));
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(attribute_panel_sentence(false, false))
                        .size(10.5)
                        .color(ui_colors::ink_muted()),
                )
                .wrap(),
            );
        } else {
            sentence(ui, attribute_panel_sentence(false, false));
            ui.add(
                egui::Label::new(
                    RichText::new("왼쪽 목록에서 레이어를 클릭하면 레이어 정보와 설정이 여기에 모두 나타납니다.")
                        .size(11.5)
                        .color(ui_colors::ink_muted()),
                )
                .wrap(),
            );
        }
    }

    fn render_card_body(&mut self, ui: &mut egui::Ui, v: &CardView) {
        ui.spacing_mut().item_spacing.y = 8.0;
        // 머리판 — 도형 모양 견본 28×20(1 px 먹 테두리), 이름 20 px, 아랫줄 12 px.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (r, _) = ui.allocate_exact_size(Vec2::new(28.0, 20.0), egui::Sense::hover());
            let style = self.card_swatch_style();
            let rgba = |c: [u8; 4]| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
            ui.painter().rect_filled(r.shrink(3.0), 0.0, rgba(style.fill));
            ui.painter().rect_stroke(r.shrink(3.0), 0.0, Stroke::new(1.5, rgba(style.stroke)), egui::StrokeKind::Middle);
            ui.painter().rect_stroke(r, 0.0, Stroke::new(1.0, ui_colors::border_strong()), egui::StrokeKind::Inside);
            ui.add(egui::Label::new(RichText::new(&v.header).size(20.0).color(ui_colors::ink())).truncate());
        });
        if !v.sub_line.is_empty() {
            ui.label(RichText::new(&v.sub_line).size(12.0).color(ui_colors::ink_muted()));
        }
        if let Some(c) = &v.control {
            control_rows(ui, c);
        }
        ledger(ui, v);
        self.card_number_row(ui, v);
        for (field, word, value) in &v.name_rows {
            self.card_text_row(ui, field, word, value, "");
        }
        if v.has_kind || v.has_period {
            let table = self.home_map.card.as_ref().map(|c| c.table.clone()).unwrap_or_default();
            let items = |field: &str| self.survey_tables.iter().find(|t| t.table == table).map(|t| crate::feature_form::choices(t, field)).unwrap_or_default();
            let (kinds, periods) = (items("kind"), items("period"));
            if v.has_kind {
                self.card_choice_row(ui, "kind", "종류", &v.kind, &kinds);
            }
            if v.has_period {
                self.card_choice_row(ui, "period", "시대", &v.period, &periods);
                period_band(ui, &v.period);
            }
        }
        for (field, word, value) in &v.work_rows {
            let hint = if *field == "surv_date" { "예: 2026-10-03" } else { "" };
            self.card_text_row(ui, field, word, value, hint);
        }
        if v.has_note {
            self.card_memo(ui, &v.note);
        }
        // 상태 칩 — 저장됨은 흐린 글만, 저장 안 됨은 진흙색 점 + 먹 글, 못 바꿈은 ⊗ + 빨강.
        let (dot, words, color) = match &v.state {
            CardState::Saved => (None, v.state.text(), ui_colors::ink_muted()),
            CardState::Changed => (Some(ui_colors::gold_bright()), v.state.text(), ui_colors::ink()),
            CardState::Failed(_) => (Some(ui_colors::danger()), v.state.text(), ui_colors::danger()),
        };
        let chip = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(c) = dot {
                let (r, _) = ui.allocate_exact_size(Vec2::new(6.0, 22.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 3.0, c);
            }
            ui.label(RichText::new(words).size(12.0).color(color));
        });
        if v.state != CardState::Saved {
            chip.response.on_hover_text("「저장」 Ctrl+S로 파일에 씁니다.");
        }
        let open = egui::Button::new(
            RichText::new("조사카드 열기").size(12.0).strong().color(ui_colors::gold_ink()),
        )
        .corner_radius(ui_colors::RADIUS_CTRL)
        .min_size(Vec2::new(ui.available_width(), 36.0));
        let open_resp = ui
            .scope(|ui| {
                let w = &mut ui.visuals_mut().widgets;
                for (v, fill, sw) in [
                    (&mut w.inactive, ui_colors::gold_solid(), 1.0),
                    (&mut w.hovered, ui_colors::gold_hover(), 1.0),
                    (&mut w.active, ui_colors::gold_deep(), 1.5),
                ] {
                    v.bg_fill = fill;
                    v.weak_bg_fill = fill;
                    v.bg_stroke = Stroke::new(sw, ui_colors::gold_bright());
                    v.fg_stroke.color = ui_colors::gold_ink();
                }
                ui.add(open)
            })
            .inner;
        if open_resp.on_hover_text("이 도형의 전체 조사카드(모든 칸)를 창으로 엽니다.").clicked() {
            // MainWindowFeatureCard.cpp:65-67 formRequested → 「도형 속성」.
            if let Some(c) = self.home_map.card.clone() {
                self.open_feature_record(&c.table, c.fid);
            }
        }
    }

    /// 견본 모양 — 그 레이어에 정한 모양(조사구역 그리기 설정), 없으면 레이어 키의 기본 모양.
    fn card_swatch_style(&self) -> crate::survey_style::DomainStyle {
        let table = self.home_map.card.as_ref().map(|c| c.table.as_str()).unwrap_or_default();
        let key = if crate::survey_area_setup::is_survey_area_key(table) { "survey_area" } else { table };
        self.home_map.real_survey.layer_styles.get(table).cloned().unwrap_or_else(|| crate::survey_style::domain_style_for_key(key))
    }
}

#[cfg(test)]
#[path = "ri_attr_card_tests.rs"]
mod tests;
