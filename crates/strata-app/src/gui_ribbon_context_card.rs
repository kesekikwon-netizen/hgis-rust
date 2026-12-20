//! Persistent connected tools, target/cpp-ref/src/app/MainWindowRibbon.cpp:768-812,841-951.
use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};

use crate::gui_theme_fonts::ui_colors;

pub(super) const CONTROL_HEIGHT: f32 = 34.0;
/// Uniform width for every draw sub-toolbar text button so all controls align cleanly.
pub(super) const DRAW_BUTTON_WIDTH: f32 = 94.0;

pub(super) fn context_card(ui: &mut egui::Ui, origin: Rect, desired_width: f32, add_controls: impl FnOnce(&mut egui::Ui)) {
    // The owner requests connected cards; keep the C++ toolbar's reserved map space.
    let width = desired_width.min((ui.available_width() - 16.0).max(1.0));
    let left = origin.left().clamp(ui.max_rect().left() + 8.0, (ui.max_rect().right() - width - 8.0).max(ui.max_rect().left() + 8.0)).round();
    ui.add_space(10.0);
    let edge = ui_colors::active_window_stroke();
    let fill = ui_colors::surface();
    let mut card = Rect::NOTHING;
    let max_height = (ui.ctx().content_rect().bottom() - ui.cursor().top() - 51.0 - 32.0 - 120.0 - 26.0).max(CONTROL_HEIGHT);
    ui.horizontal(|ui| {
        ui.add_space((left - ui.cursor().left()).max(0.0));
        ui.allocate_ui_with_layout(Vec2::new(width, max_height + 18.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            card = egui::Frame::NONE
                .fill(fill)
                .stroke(edge)
                .corner_radius(ui_colors::RADIUS_MODAL)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((width - 22.0).max(1.0));
                    ui.spacing_mut().interact_size.y = CONTROL_HEIGHT;
                    ui.spacing_mut().button_padding = Vec2::new(10.0, 6.0);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    ui.style_mut().override_font_id = Some(egui::FontId::proportional(ui_colors::TYPE_BODY));
                    // Reserve tabs, status and a usable map, even when the controls need scrolling.
                    egui::ScrollArea::vertical().id_salt("context-tools-scroll").max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
                        ui.horizontal_wrapped(add_controls);
                    });
                })
                .response
                .rect;
        });
    });
    let x = origin.center().x.clamp(card.left() + 18.0, card.right() - 18.0);
    let tip = Pos2::new(x, card.top() - 8.0);
    let base_fill_y = card.top() + edge.width;
    let base_stroke_y = card.top() + edge.width * 0.5;
    ui.painter().add(egui::Shape::convex_polygon(
        vec![tip, Pos2::new(x + 8.0, base_fill_y), Pos2::new(x - 8.0, base_fill_y)],
        fill,
        Stroke::NONE,
    ));
    ui.painter().add(egui::Shape::line(
        vec![Pos2::new(x - 8.0, base_stroke_y), tip, Pos2::new(x + 8.0, base_stroke_y)],
        edge,
    ));
    ui.add_space(8.0);
}

pub(super) fn tool_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(label).min_size(Vec2::new(0.0, CONTROL_HEIGHT)).corner_radius(ui_colors::RADIUS_CARD)
}

pub(crate) fn context_tool_id(icon: &str) -> egui::Id {
    egui::Id::unique(("ka-context-tool", icon))
}

/// Uniform-size text button for the draw sub-toolbar, keeping `context_tool_id` stable.
pub(super) fn draw_text_button(
    ui: &mut egui::Ui,
    id_key: &str,
    label: &str,
    chosen: bool,
    enabled: bool,
    tip: &str,
) -> egui::Response {
    // Allocate directly on `ui` (never inside a child `add_enabled_ui`) so `horizontal_wrapped`
    // packs buttons side by side across rows instead of forcing one button per line.
    let (_, rect) = ui.allocate_space(Vec2::new(DRAW_BUTTON_WIDTH, CONTROL_HEIGHT));
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let response = ui.interact(rect, context_tool_id(id_key), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let response = response.on_hover_text(tip);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill, border, ink) = if !enabled {
        (ui_colors::disabled_surface(), Stroke::new(1.0, ui_colors::border()), ui_colors::ink_disabled())
    } else if chosen {
        let bg = if pressed {
            ui_colors::gold_deep()
        } else if hovered {
            ui_colors::gold_hover()
        } else {
            ui_colors::gold_solid()
        };
        (bg, Stroke::new(1.5, ui_colors::gold_bright()), ui_colors::gold_ink())
    } else if pressed {
        (ui_colors::gold_wash(), Stroke::new(1.5, ui_colors::gold_bright()), ui_colors::gold_bright())
    } else if hovered {
        (ui_colors::hover(), Stroke::new(1.0, ui_colors::border_hover()), ui_colors::ink())
    } else {
        (ui_colors::tile(), Stroke::new(1.0, ui_colors::border_strong()), ui_colors::ink())
    };
    ui.painter()
        .rect(rect, ui_colors::RADIUS_CARD, fill, border, egui::StrokeKind::Inside);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(ui_colors::TYPE_BODY),
        ink,
    );
    response
}
