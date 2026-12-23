//! Tab body dispatch for the right inspector (`속성` vs `스타일`).
//! Wraps both tabs in vertical scroll areas (`target/cpp-ref/src/app/KaInspectorPanel.cpp:96-104`).
use eframe::egui;
use crate::app_state::StrataAppState;
use crate::feature_card::CardView;

impl StrataAppState {
    pub(crate) fn render_ri_body_cards(&mut self, ui: &mut egui::Ui, is_attr: bool, card_view: Option<CardView>) {
        let max_h = ui.available_height().max(80.0);
        let no_drag = egui::scroll_area::ScrollSource {
            drag: egui::scroll_area::DragScroll::Never,
            ..Default::default()
        };
        if is_attr {
            egui::ScrollArea::vertical()
                .id_salt("inspector_attr_scroll")
                .scroll_source(no_drag)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .auto_shrink([false, false])
                .max_height(max_h)
                .show(ui, |ui| self.render_ri_attribute_card_with(ui, card_view));
        } else {
            egui::ScrollArea::vertical()
                .id_salt("inspector_style_scroll")
                .scroll_source(no_drag)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .auto_shrink([false, false])
                .max_height(max_h)
                .show(ui, |ui| self.render_ri_layer_card(ui));
        }
    }
}
