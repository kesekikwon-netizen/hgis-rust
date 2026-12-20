//! Select-tool right-click menu popup renderer (CM3),
//! `target/cpp-ref/src/app/KaFeatureSelectTool.cpp:352-406`.

use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};

use super::{SelectMenuAction, SelectMenuItem};
use crate::app_state::StrataAppState;

const ROW_W: f32 = 216.0;
const ROW_H: f32 = 22.0;

#[derive(Debug, Clone)]
struct OpenSelectMenu {
    pos: [f32; 2],
    items: Vec<SelectMenuItem>,
    just_opened: bool,
}

fn menu_id() -> egui::Id {
    egui::Id::new("ka_select_context_menu_state")
}

impl StrataAppState {
    pub(crate) fn store_select_context_menu(
        &self,
        ctx: &egui::Context,
        pos: [f32; 2],
        items: Vec<SelectMenuItem>,
    ) {
        ctx.data_mut(|d| {
            d.insert_temp(
                menu_id(),
                OpenSelectMenu {
                    pos,
                    items,
                    just_opened: true,
                },
            );
        });
    }

    pub(crate) fn render_select_context_menu(&mut self, ctx: &egui::Context) {
        let Some(mut open) = ctx.data(|d| d.get_temp::<OpenSelectMenu>(menu_id())) else {
            return;
        };
        let screen = ctx.screen_rect();
        let bounds = if screen.width() > 8.0 && screen.height() > 8.0 {
            screen.shrink(4.0)
        } else {
            screen
        };
        let mut chosen: Option<SelectMenuAction> = None;
        let area = egui::Area::new(egui::Id::new("ka_select_context_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(open.pos[0], open.pos[1]))
            .constrain_to(bounds)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(ROW_W);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for item in &open.items {
                        if item.separator_before {
                            ui.separator();
                        }
                        let btn = egui::Button::new(egui::RichText::new(item.label).size(12.0))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(ROW_W, ROW_H));
                        let mut resp = ui.add_enabled(item.enabled, btn);
                        if !item.tooltip.is_empty() {
                            resp = if item.enabled {
                                resp.on_hover_text(&item.tooltip)
                            } else {
                                resp.on_disabled_hover_text(&item.tooltip)
                            };
                        }
                        if item.enabled && resp.clicked() {
                            chosen = Some(item.action.clone());
                        }
                    }
                });
            });
        let mut close = chosen.is_some() || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if !open.just_opened
            && ctx.input(|i| {
                i.pointer.any_click()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !area.response.rect.contains(p))
            })
        {
            close = true;
        }
        if let Some(action) = chosen {
            match action {
                SelectMenuAction::DeleteVertex { index } => {
                    let _ = self.delete_vertex(index);
                }
                SelectMenuAction::InsertVertex { place } => {
                    let _ = self.insert_vertex_at(place);
                }
                SelectMenuAction::RemoveInnerPiece { piece, cut_hole } => {
                    let _ = self.remove_inner_piece(piece, cut_hole);
                }
                SelectMenuAction::EraseOverlap => self.erase_overlap_with_shape(),
            }
        }
        if close {
            ctx.data_mut(|d| d.remove::<OpenSelectMenu>(menu_id()));
        } else {
            open.just_opened = false;
            ctx.data_mut(|d| d.insert_temp(menu_id(), open));
        }
    }
}
