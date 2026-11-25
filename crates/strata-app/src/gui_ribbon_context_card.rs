//! Persistent connected tools, target/cpp-ref/src/app/MainWindowRibbon.cpp:768-812,841-951.
use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};

pub(super) const CONTROL_HEIGHT: f32 = 34.0;
/// Uniform width for every draw sub-toolbar text button so all controls align cleanly.
pub(super) const DRAW_BUTTON_WIDTH: f32 = 94.0;

pub(super) fn context_card(ui: &mut egui::Ui, origin: Rect, desired_width: f32, add_controls: impl FnOnce(&mut egui::Ui)) {
    // The owner requests connected cards; keep the C++ toolbar's reserved map space.
    let width = desired_width.min((ui.available_width() - 16.0).max(1.0));
    let left = origin.left().clamp(ui.max_rect().left() + 8.0, (ui.max_rect().right() - width - 8.0).max(ui.max_rect().left() + 8.0));
    ui.add_space(10.0);
    let edge = Stroke::new(1.0, ui.visuals().window_stroke().color);
    let fill = ui.visuals().window_fill();
    let mut card = Rect::NOTHING;
    let max_height = (ui.ctx().screen_rect().bottom() - ui.cursor().top() - 51.0 - 32.0 - 120.0 - 26.0).max(CONTROL_HEIGHT);
    ui.horizontal(|ui| {
        ui.add_space((left - ui.cursor().left()).max(0.0));
        ui.allocate_ui_with_layout(Vec2::new(width, max_height + 18.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            card = egui::Frame::NONE
                .fill(fill)
                .stroke(edge)
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((width - 22.0).max(1.0));
                    ui.spacing_mut().interact_size.y = CONTROL_HEIGHT;
                    ui.spacing_mut().button_padding = Vec2::new(10.0, 6.0);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    ui.style_mut().override_font_id = Some(egui::FontId::proportional(13.0));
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
    let a = Pos2::new(x - 8.0, card.top() + 1.0);
    let b = Pos2::new(x + 8.0, card.top() + 1.0);
    ui.painter().add(egui::Shape::convex_polygon(vec![tip, b, a], fill, Stroke::NONE));
    ui.painter().line_segment([a, tip], edge);
    ui.painter().line_segment([tip, b], edge);
    ui.add_space(8.0);
}

pub(super) fn tool_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(label).min_size(Vec2::new(0.0, CONTROL_HEIGHT)).corner_radius(8)
}

pub(crate) fn context_tool_id(icon: &str) -> egui::Id {
    egui::Id::new(("ka-context-tool", icon))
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let response = response.on_hover_text(tip);
    let visuals = ui.style().interact_selectable(&response, chosen);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = if !enabled {
        egui::Color32::from_rgb(0xF6, 0xF5, 0xF0)
    } else if chosen {
        ui.visuals().selection.bg_fill
    } else if pressed {
        egui::Color32::from_rgb(0xE3, 0xDF, 0xD4)
    } else if hovered {
        egui::Color32::from_rgb(0xEE, 0xEC, 0xE3)
    } else {
        egui::Color32::WHITE
    };
    let border = if !enabled {
        Stroke::new(1.0, egui::Color32::from_rgb(0xD8, 0xD5, 0xCC))
    } else if chosen {
        Stroke::new(1.2, egui::Color32::from_rgb(0xB5, 0x57, 0x3A))
    } else if hovered || pressed {
        Stroke::new(1.0, egui::Color32::from_rgb(0x9C, 0x98, 0x8C))
    } else {
        Stroke::new(1.0, egui::Color32::from_rgb(0xC6, 0xC3, 0xB8))
    };
    let ink = if enabled {
        visuals.fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter()
        .rect_stroke(rect, 8.0, border, egui::StrokeKind::Inside);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.0),
        ink,
    );
    response
}
