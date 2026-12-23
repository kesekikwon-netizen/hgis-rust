//! 하단 7버튼 툴바 — C++ `KaDrawingStudio.cpp:1292-1323`.
//! 평상시 사각 테두리 없이 떠 있는 아이콘으로 그리고, 호버·누름·활성 시에만 둥근 프레임이 나타난다.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

use super::gui_tab_drawing_frame::SheetFrame;

fn paint_sheet_icon(p: &egui::Painter, i: usize, ic_c: Pos2, col: Color32) {
    let w = |base: f32| Stroke::new(base, col);
    match i {
        0 => {
            p.circle_stroke(ic_c, 4.5, w(1.4));
            p.circle_filled(ic_c, 1.5, col);
        }
        1 => {
            p.circle_stroke(ic_c, 5.0, w(1.3));
            p.line_segment([Pos2::new(ic_c.x - 6.5, ic_c.y), Pos2::new(ic_c.x + 6.5, ic_c.y)], w(1.2));
            p.line_segment([Pos2::new(ic_c.x, ic_c.y - 6.5), Pos2::new(ic_c.x, ic_c.y + 6.5)], w(1.2));
        }
        2 => {
            let r = Rect::from_center_size(ic_c, Vec2::new(11.0, 9.0));
            p.rect_stroke(r, 1.5, w(1.3), egui::StrokeKind::Inside);
            p.circle_filled(ic_c, 1.8, col);
        }
        3 => {
            let r = Rect::from_center_size(ic_c, Vec2::new(11.0, 9.0));
            p.rect_stroke(r, 1.5, w(1.3), egui::StrokeKind::Inside);
            p.rect_filled(r.shrink(2.8), 0.5, col);
        }
        4 => {
            p.line_segment([Pos2::new(ic_c.x - 5.5, ic_c.y), Pos2::new(ic_c.x + 5.5, ic_c.y)], w(1.4));
            p.line_segment([Pos2::new(ic_c.x, ic_c.y - 5.5), Pos2::new(ic_c.x, ic_c.y + 5.5)], w(1.4));
        }
        5 => {
            let r = Rect::from_center_size(ic_c, Vec2::new(9.0, 11.0));
            p.rect_stroke(r, 1.5, w(1.3), egui::StrokeKind::Inside);
        }
        _ => {
            for dy in [-3.5_f32, 0.0, 3.5] {
                p.line_segment([Pos2::new(ic_c.x - 5.5, ic_c.y + dy), Pos2::new(ic_c.x + 5.5, ic_c.y + dy)], w(1.4));
            }
        }
    }
}

impl StrataAppState {
    /// 일곱 단추(좌표점·가운데·지도조정·화면맞춤·항목이동·용지/방향·도면목록).
    pub(crate) fn paint_sheet_toolbar(&mut self, ui: &mut egui::Ui, f: &SheetFrame) {
        let rect = f.rect;
        let p = f.p.clone();
        let compact_v = f.compact_v;
        let bar_w = 504.0_f32.min((rect.width() - 12.0).max(210.0));
        let bar_h_px = if compact_v { 34.0 } else { 42.0 };
        let bar_cy = rect.bottom() - bar_h_px * 0.5 - 4.0;
        let bar_r = Rect::from_center_size(Pos2::new(rect.center().x, bar_cy), Vec2::new(bar_w, bar_h_px));
        // Paint a themed backdrop pill when zoomed/panned so toolbar icons stay crisp over white paper.
        let view_transformed = (self.drawing.sheet_view_zoom - 1.0).abs() > 1e-4
            || self.drawing.sheet_view_pan_px[0].abs() > 1e-3
            || self.drawing.sheet_view_pan_px[1].abs() > 1e-3;
        if view_transformed {
            p.rect(
                bar_r.expand2(Vec2::new(6.0, 2.0)),
                ui_colors::RADIUS_CARD,
                ui_colors::surface().gamma_multiply(0.94),
                Stroke::new(1.0, ui_colors::border_strong()),
                egui::StrokeKind::Inside,
            );
        }
        // KaDrawingStudio.cpp:1292-1323 — 7버튼 툴팁
        let btns: [(&str, &str); 7] = [
            ("좌표점", "용지에서 꼭짓점을 찍으면 화살표와 X·Y가 붙습니다"),
            ("레이어를 가운데", "축척은 두고, 고른 레이어를 용지 한가운데로 옮깁니다"),
            ("지도 조정", "지도 칸 안의 지도를 끌어 옮기고 휠로 확대합니다. 다시 누르면 끝냅니다"),
            ("화면 맞춤", "지도 화면과 같은 범위·축척으로 지도 칸을 다시 맞춥니다"),
            ("항목 이동", "범례·표제란·방위표·축척을 끌어 옮깁니다"),
            ("용지/방향", "용지 크기(A4/A3) 및 방향(가로/세로)을 전환합니다"),
            ("도면 목록", "지금 도면을 이름 붙여 보관하고, 보관한 도면을 다시 엽니다. 제출 PDF는 지금 열린 도면입니다"),
        ];
        let bw = bar_w / (btns.len() as f32);
        for (i, (lbl, tip)) in btns.iter().enumerate() {
            let x0 = bar_r.left() + bw * (i as f32);
            let cell_r = Rect::from_min_size(Pos2::new(x0, bar_r.top()), Vec2::new(bw, bar_h_px));
            // syncAdjustButton (KaDrawingStudio.cpp:3616-3621): the button reads 「조정 끝」 while the mode is on.
            let lbl = if i == 2 && self.drawing.map_adjust_active { "조정 끝" } else { *lbl };
            let cell_resp = ui
                .interact(cell_r, ui.scope_id().with(("drawing_toolbar_btn", i)), egui::Sense::click())
                .on_hover_text(*tip);
            cell_resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), lbl)
            });

            let active = (i == 0 && self.drawing.coord_callout_mode)
                || (i == 2 && self.drawing.map_adjust_active)
                || (i == 6 && self.drawing.sheet_set_menu_open);
            let hovered = cell_resp.hovered();
            let pressed = cell_resp.is_pointer_button_down_on();
            if active || hovered || pressed {
                let frame_r = cell_r.shrink2(Vec2::new(2.0, 1.0));
                let (fill, stroke) = if active {
                    let bg = if pressed {
                        ui_colors::gold_deep()
                    } else if hovered {
                        ui_colors::gold_hover()
                    } else {
                        ui_colors::gold_solid()
                    };
                    (bg, Stroke::new(1.5, ui_colors::gold_bright()))
                } else if pressed {
                    (ui_colors::gold_wash(), Stroke::new(1.0, ui_colors::gold_bright()))
                } else {
                    (ui_colors::tile(), Stroke::new(1.0, ui_colors::border_strong()))
                };
                p.rect(frame_r, ui_colors::RADIUS_CTRL, fill, stroke, egui::StrokeKind::Inside);
            }

            let lift_dy = if (hovered || active) && !pressed {
                -1.2
            } else if pressed {
                0.5
            } else {
                -0.3
            };
            let ic_base = Pos2::new(cell_r.center().x, cell_r.top() + bar_h_px * 0.30);
            // Both icon and label sit inside `frame_r`, so active gold tiles use dark `gold_ink()` (WCAG AAA 8.44:1).
            let ic_col = if active {
                ui_colors::gold_ink()
            } else if pressed {
                ui_colors::gold_bright()
            } else if hovered {
                ui_colors::ink()
            } else {
                ui_colors::glyph_idle()
            };
            paint_sheet_icon(&p, i, ic_base + Vec2::new(0.0, lift_dy), ic_col);
            p.text(
                Pos2::new(cell_r.center().x, cell_r.bottom() - bar_h_px * 0.24),
                egui::Align2::CENTER_CENTER,
                lbl,
                egui::FontId::proportional(if compact_v { 8.0 } else { 10.0 }),
                ic_col,
            );

            if i == 5 {
                crate::modal_paper_account::note_paper_trigger(
                    ui.ctx(),
                    crate::modal_paper_account::PaperTrigger::Sheet,
                    cell_r,
                    cell_resp.clicked(),
                );
            }
            if cell_resp.clicked() {
                match i {
                    0 => {
                        // beginPlaceCoordPoint (KaDrawingStudio.cpp:1662-1675): points are placed until 「항목 이동」.
                        self.begin_place_coord_point();
                    }
                    1 => {
                        self.center_layer_in_sheet();
                    }
                    2 => self.toggle_sheet_map_adjust(),
                    3 => {
                        self.reset_sheet_view_transform();
                        self.drawing.sheet.replace_sheet_chrome();
                        self.drawing.sheet.recover_orphaned_items();
                        self.fit_sheet_to_map_view();
                    }
                    4 => self.use_sheet_select_tool(),
                    5 => {
                        // target/cpp-ref/src/app/KaDrawingStudio.cpp:447-454, 1317-1319 — openPaperSettingsDialog()
                        self.modals.active =
                            Some(crate::dialogs_modal::ActiveModalDialog::PaperSetup);
                    }
                    _ => {
                        // KaDrawingSheetSet.cpp:135 — 도면 목록 팝업
                        self.drawing.sheet_set_menu_open = !self.drawing.sheet_set_menu_open;
                    }
                }
            }
        }
    }
}
