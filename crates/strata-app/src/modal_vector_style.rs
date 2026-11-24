//! Vector dialog and live rollback, target/cpp-ref/src/app/MainWindowEditing.cpp:451-610.
use eframe::egui;

use crate::app_state::StrataAppState;
use crate::feature_style::StyleMode;
use crate::right_inspector::{
    apply_simple_vector_style, read_simple_vector_style, SimpleVectorStyle,
};
use crate::survey_style::{DomainStyle, GeomKind};

#[derive(Debug, Clone)]
pub(crate) struct VectorStyleSession {
    table: String,
    title: String,
    kind: GeomKind,
    original: Option<DomainStyle>,
    original_dirty: bool,
    draft: SimpleVectorStyle,
    pub(crate) mode: StyleMode,
    by_kind: bool,
    preset: bool,
}

impl StrataAppState {
    pub(crate) fn open_vector_style(&mut self, table: &str, title: &str, kind: GeomKind) {
        self.finish_vector_style(false);
        let original = self.home_map.real_survey.layer_styles.get(table).copied();
        let mut draft = read_simple_vector_style(table, &self.home_map.real_survey.layer_styles);
        if draft.fill[3] == 0 {
            draft.fill = [22, 163, 74, 160];
        }
        if draft.stroke[3] == 0 {
            draft.stroke = [21, 128, 61, 255];
        }
        // WU-15 follow-up: target/cpp-ref/src/app/KaInspectorStyle.cpp:131-133; Cancel keeps the original.
        if kind == GeomKind::Line {
            draft.no_stroke = false;
        }
        let fields = self
            .survey_tables
            .iter()
            .find(|t| t.table == table)
            .map(|t| &t.columns);
        self.modals.vector_style = Some(VectorStyleSession {
            table: table.to_owned(),
            title: title.to_owned(),
            kind,
            original,
            original_dirty: self.is_dirty,
            draft,
            mode: original.map_or(StyleMode::Single, |s| s.mode),
            by_kind: table == "feature_poly"
                && fields.is_some_and(|f| f.iter().any(|(n, _)| n == "kind" || n == "period")),
            preset: kind == GeomKind::Polygon
                && fields.is_some_and(|f| f.iter().any(|(n, _)| n == "kind")),
        });
        self.modals.active = Some(crate::dialogs_modal::ActiveModalDialog::VectorStyle);
    }

    pub(crate) fn preview_vector_style(&mut self) {
        let Some(session) = &self.modals.vector_style else {
            return;
        };
        let styles = &mut self.home_map.real_survey.layer_styles;
        let mut style = apply_simple_vector_style(&session.table, styles, session.draft);
        style.mode = session.mode;
        styles.insert(session.table.clone(), style);
    }

    pub(crate) fn finish_vector_style(&mut self, accept: bool) {
        if accept {
            self.preview_vector_style();
        }
        let Some(session) = self.modals.vector_style.take() else {
            return;
        };
        if accept {
            self.is_dirty = true;
            self.show_status_message(format!("면·선 색 적용: {}", session.title));
        } else {
            let styles = &mut self.home_map.real_survey.layer_styles;
            if let Some(style) = session.original {
                styles.insert(session.table, style);
            } else {
                styles.remove(&session.table);
            }
            self.is_dirty = session.original_dirty;
        }
        self.modals.active = None;
    }
}

pub(crate) fn render_vector_style(app: &mut StrataAppState, ctx: &egui::Context, open: &mut bool) {
    let Some(mut session) = app.modals.vector_style.take() else {
        app.modals.active = None;
        return;
    };
    let before = (session.draft, session.mode);
    let (mut accept, mut cancel) = (false, false);
    let frame = egui::Frame::popup(&ctx.style())
        .corner_radius(10)
        .inner_margin(12);
    let response = egui::Modal::new(egui::Id::new("ka_vector_style"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 60.0).clamp(200.0, 400.0));
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            crate::dialogs_modal::render_strata_modal_header(ui, "도형 색", open);
            ui.label(egui::RichText::new(&session.title).size(12.5).color(
                egui::Color32::from_rgba_unmultiplied(
                    app.theme.ink_muted[0],
                    app.theme.ink_muted[1],
                    app.theme.ink_muted[2],
                    app.theme.ink_muted[3],
                ),
            ));
            egui::ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() - 190.0).max(100.0))
                .show(ui, |ui| {
                    let s = &mut session.draft;
                    if session.kind != GeomKind::Line {
                        if ui
                            .checkbox(&mut s.no_fill, "채우기 없음 (외곽선만)")
                            .changed()
                            && s.no_fill
                        {
                            s.no_stroke = false;
                        }
                        if !s.no_fill {
                            color_row(ui, "면 색", &mut s.fill);
                        }
                    }
                    if session.kind != GeomKind::Line
                        && ui.checkbox(&mut s.no_stroke, "외곽선 없음").changed()
                        && s.no_stroke
                    {
                        s.no_fill = false;
                    }
                    if !s.no_stroke {
                        if session.kind != GeomKind::Point {
                            ui.checkbox(&mut s.dashed, "점선");
                        }
                        color_row(
                            ui,
                            if session.kind == GeomKind::Line {
                                "선 색"
                            } else {
                                "외곽선 색"
                            },
                            &mut s.stroke,
                        );
                        ui.horizontal(|ui| {
                            ui.label(if session.kind == GeomKind::Line {
                                "선 굵기"
                            } else {
                                "외곽선 굵기"
                            });
                            ui.add(
                                egui::DragValue::new(&mut s.stroke_width_mm)
                                    .range(0.2..=12.0)
                                    .speed(0.2)
                                    .fixed_decimals(1)
                                    .suffix(" mm"),
                            );
                        });
                    }
                    if session.kind == GeomKind::Point {
                        ui.horizontal(|ui| {
                            ui.label("점 크기");
                            ui.add(
                                egui::DragValue::new(&mut s.marker_size_mm)
                                    .range(1.0..=20.0)
                                    .speed(0.5)
                                    .fixed_decimals(1)
                                    .suffix(" mm"),
                            );
                        });
                    }
                    if session.by_kind {
                        mode_check(ui, &mut session.mode, StyleMode::ByKind, "종류별 자동 색");
                    }
                    if session.preset {
                        mode_check(ui, &mut session.mode, StyleMode::Preset, "시대색·종류 무늬");
                    }
                });
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let size = egui::vec2(100.0, 40.0);
                cancel = ui
                    .add_sized(
                        size,
                        egui::Button::new(egui::RichText::new("취소").size(14.0)).corner_radius(8),
                    )
                    .clicked();
                let [r, g, b, a] = app.theme.primary;
                let [tr, tg, tb, ta] = app.theme.primary_text;
                accept = ui
                    .add_sized(
                        size,
                        egui::Button::new(
                            egui::RichText::new("적용")
                                .size(14.0)
                                .color(egui::Color32::from_rgba_unmultiplied(tr, tg, tb, ta)),
                        )
                        .corner_radius(8)
                        .fill(egui::Color32::from_rgba_unmultiplied(r, g, b, a))
                        .stroke(egui::Stroke::NONE),
                    )
                    .clicked();
            });
        });
    let changed = before != (session.draft, session.mode);
    app.modals.vector_style = Some(session);
    if changed {
        app.preview_vector_style();
    }
    let escape = response.is_top_modal
        && !response.any_popup_open
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if accept {
        app.finish_vector_style(true);
    } else if cancel || !*open || escape {
        app.finish_vector_style(false);
    }
}

fn mode_check(ui: &mut egui::Ui, mode: &mut StyleMode, value: StyleMode, label: &str) {
    let mut on = *mode == value;
    if ui.checkbox(&mut on, label).changed() {
        *mode = if on { value } else { StyleMode::Single };
    }
}

fn color_row(ui: &mut egui::Ui, label: &str, rgba: &mut [u8; 4]) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.color_edit_button_srgba_unmultiplied(rgba);
    });
}
