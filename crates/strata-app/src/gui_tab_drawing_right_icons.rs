//! Crisp custom `egui::Painter` vector mini-icons and framed cards for the Drawing Studio right panel.
//!
//! Eliminates all tofu `□` glyphs (`⊞`, `✳`, `□`, `≡`) across Windows fonts while adapting
//! cleanly to Dark, White, and Gray themes.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use strata_layout::sheet_composer::{NorthArrowStyle, ScaleBarStyle};

use crate::gui_theme_fonts::ui_colors;

/// Framed section card in the Drawing Studio right panel.
pub(super) fn drawing_section_card(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(ui_colors::surface())
        .stroke(Stroke::new(1.0, ui_colors::border()))
        .corner_radius(ui_colors::RADIUS_CTRL)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(11.5)
                    .strong()
                    .color(ui_colors::gold_bright()),
            );
            ui.add_space(4.0);
            body(ui);
        });
}

/// Paints a sleek toggle card with a left or top custom vector icon + label (zero tofu glyphs).
pub(super) fn drawing_vector_card(
    ui: &mut egui::Ui,
    size: Vec2,
    selected: bool,
    label: &str,
    vertical: bool,
    paint_icon: impl FnOnce(&egui::Painter, Rect, Color32, Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let (fill, stroke, fg) = if !ui.is_enabled() {
        (
            ui_colors::disabled_surface(),
            Stroke::new(1.0, ui_colors::border()),
            ui_colors::ink_disabled(),
        )
    } else if selected {
        let sw = if hovered || pressed { 1.5 } else { 1.2 };
        let sc = if hovered || pressed { ui_colors::gold_bright() } else { ui_colors::gold_solid() };
        (ui_colors::gold_wash(), Stroke::new(sw, sc), ui_colors::gold_bright())
    } else if pressed {
        (ui_colors::gold_wash(), Stroke::new(1.2, ui_colors::gold_bright()), ui_colors::gold_bright())
    } else if hovered {
        (ui_colors::hover(), Stroke::new(1.0, ui_colors::border_hover()), ui_colors::ink())
    } else {
        (ui_colors::tile(), Stroke::new(1.0, ui_colors::border_strong()), ui_colors::ink())
    };
    let p = ui.painter_at(rect);
    p.rect(rect, ui_colors::RADIUS_CTRL, fill, stroke, egui::StrokeKind::Inside);
    let icon_bg = ui_colors::surface();
    if vertical {
        let icon_r = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + 14.0),
            Vec2::new((rect.width() - 12.0).clamp(16.0, 34.0), 16.0),
        );
        paint_icon(&p, icon_r, fg, icon_bg);
        p.text(
            Pos2::new(rect.center().x, rect.bottom() - 10.0),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(10.5),
            fg,
        );
    } else {
        let icon_r = Rect::from_center_size(
            Pos2::new(rect.left() + 18.0, rect.center().y),
            Vec2::new(15.0, 14.0),
        );
        paint_icon(&p, icon_r, fg, icon_bg);
        p.text(
            Pos2::new(rect.left() + 32.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.0),
            fg,
        );
    }
    resp
}

/// 3 aligned legend bullet + line rows.
pub(super) fn paint_legend_icon(p: &egui::Painter, r: Rect, fg: Color32, _bg: Color32) {
    let ys = [r.top() + 2.5, r.center().y, r.bottom() - 2.5];
    for y in ys {
        p.rect_filled(Rect::from_center_size(Pos2::new(r.left() + 2.2, y), Vec2::splat(3.0)), 0.5, fg);
        p.line_segment(
            [Pos2::new(r.left() + 5.8, y), Pos2::new(r.right() - 1.0, y)],
            Stroke::new(1.3, fg),
        );
    }
}

/// Title-block bordered grid icon.
pub(super) fn paint_title_block_icon(p: &egui::Painter, r: Rect, fg: Color32, _bg: Color32) {
    let box_r = r.shrink(1.0);
    let st = Stroke::new(1.2, fg);
    p.rect_stroke(box_r, 1.5, st, egui::StrokeKind::Inside);
    let header_y = box_r.top() + box_r.height() * 0.36;
    p.line_segment([Pos2::new(box_r.left(), header_y), Pos2::new(box_r.right(), header_y)], Stroke::new(1.0, fg));
    let mid_x = box_r.left() + box_r.width() * 0.42;
    p.line_segment([Pos2::new(mid_x, header_y), Pos2::new(mid_x, box_r.bottom())], Stroke::new(1.0, fg));
}

/// Crisp vector preview of each `NorthArrowStyle`.
pub(super) fn paint_north_arrow_preview(p: &egui::Painter, r: Rect, style: NorthArrowStyle, fg: Color32, bg: Color32) {
    let c = r.center();
    let rad = (r.height() * 0.46).min(7.5);
    match style {
        NorthArrowStyle::LetterOnly => {
            let tri = vec![
                Pos2::new(c.x, r.top() + 1.0),
                Pos2::new(c.x + 4.2, c.y - 0.5),
                Pos2::new(c.x - 4.2, c.y - 0.5),
            ];
            p.add(egui::Shape::convex_polygon(tri, fg, Stroke::NONE));
            p.text(Pos2::new(c.x, r.bottom() - 3.5), egui::Align2::CENTER_CENTER, "N", egui::FontId::proportional(8.5), fg);
        }
        NorthArrowStyle::SingleArrow => {
            let tip = Pos2::new(c.x, r.top() + 1.0);
            let tail = Pos2::new(c.x, r.bottom() - 3.5);
            let wy = r.bottom() - 1.0;
            let hw = 4.8;
            p.add(egui::Shape::convex_polygon(vec![tip, Pos2::new(c.x - hw, wy), tail], fg, Stroke::new(0.8, fg)));
            p.add(egui::Shape::convex_polygon(vec![tip, tail, Pos2::new(c.x + hw, wy)], bg, Stroke::new(0.8, fg)));
        }
        NorthArrowStyle::CompassRose => {
            p.circle_stroke(Pos2::new(c.x, c.y + 1.0), rad * 0.85, Stroke::new(1.1, fg));
            p.circle_stroke(Pos2::new(c.x, c.y + 1.0), rad * 0.42, Stroke::new(0.8, fg));
            let tri = vec![
                Pos2::new(c.x, r.top() + 0.5),
                Pos2::new(c.x + 2.6, c.y - 1.5),
                Pos2::new(c.x - 2.6, c.y - 1.5),
            ];
            p.add(egui::Shape::convex_polygon(tri, fg, Stroke::NONE));
        }
        NorthArrowStyle::WindRose => {
            let v = vec![
                Pos2::new(c.x, r.top() + 1.0),
                Pos2::new(c.x + 2.4, c.y),
                Pos2::new(c.x, r.bottom() - 1.0),
                Pos2::new(c.x - 2.4, c.y),
            ];
            let h = vec![
                Pos2::new(c.x - rad, c.y),
                Pos2::new(c.x, c.y - 2.2),
                Pos2::new(c.x + rad, c.y),
                Pos2::new(c.x, c.y + 2.2),
            ];
            p.add(egui::Shape::convex_polygon(h, fg.gamma_multiply(0.55), Stroke::NONE));
            p.add(egui::Shape::convex_polygon(v, fg, Stroke::NONE));
        }
    }
}

/// Crisp vector preview of each `ScaleBarStyle`.
pub(super) fn paint_scale_bar_preview(p: &egui::Painter, r: Rect, style: ScaleBarStyle, fg: Color32, bg: Color32) {
    let w = r.width().min(28.0);
    let bar = Rect::from_center_size(r.center(), Vec2::new(w, 7.0));
    let seg_w = bar.width() / 4.0;
    match style {
        ScaleBarStyle::DoubleBox => {
            let hh = bar.height() * 0.5;
            for row in 0..2 {
                for i in 0..4 {
                    let cell = Rect::from_min_size(
                        Pos2::new(bar.left() + i as f32 * seg_w, bar.top() + row as f32 * hh),
                        Vec2::new(seg_w, hh),
                    );
                    p.rect_filled(cell, 0.0, if (i + row) % 2 == 0 { fg } else { bg });
                    p.rect_stroke(cell, 0.0, Stroke::new(0.7, fg), egui::StrokeKind::Middle);
                }
            }
        }
        ScaleBarStyle::SingleBox => {
            for i in 0..4 {
                let cell = Rect::from_min_size(
                    Pos2::new(bar.left() + i as f32 * seg_w, bar.top() + 1.0),
                    Vec2::new(seg_w, bar.height() - 2.0),
                );
                p.rect_filled(cell, 0.0, if i % 2 == 0 { fg } else { bg });
                p.rect_stroke(cell, 0.0, Stroke::new(0.8, fg), egui::StrokeKind::Middle);
            }
        }
        ScaleBarStyle::SteppedTicks => {
            let by = bar.bottom() - 1.0;
            p.line_segment([Pos2::new(bar.left(), by), Pos2::new(bar.right(), by)], Stroke::new(1.2, fg));
            for i in 0..=4 {
                let x = bar.left() + i as f32 * seg_w;
                let top = if i % 2 == 0 { bar.top() } else { bar.center().y };
                p.line_segment([Pos2::new(x, by), Pos2::new(x, top)], Stroke::new(1.0, fg));
            }
        }
    }
}
