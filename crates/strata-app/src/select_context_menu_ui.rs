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
    egui::Id::unique("ka_select_context_menu_state")
}

impl StrataAppState {
    pub(crate) fn store_select_context_menu(
        &mut self,
        ctx: &egui::Context,
        pos: [f32; 2],
        items: Vec<SelectMenuItem>,
    ) {
        self.home_map.select_menu_open = true;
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
            self.home_map.select_menu_open = false;
            return;
        };
        if !self.home_map.select_menu_open {
            ctx.data_mut(|d| d.remove::<OpenSelectMenu>(menu_id()));
            return;
        }
        let screen = ctx.content_rect();
        let bounds = if screen.width() > 8.0 && screen.height() > 8.0 {
            screen.shrink(4.0)
        } else {
            screen
        };
        let mut chosen: Option<SelectMenuAction> = None;
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let area = egui::Area::new(egui::Id::unique("ka_select_context_menu"))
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
        let mut close = chosen.is_some() || escape;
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
            let before = self.status_left_message().to_owned();
            match action {
                SelectMenuAction::DeleteVertex { index } => {
                    if !self.delete_vertex(index) && self.status_left_message() == before {
                        self.show_status_message("점을 지우지 못했습니다.");
                    }
                }
                SelectMenuAction::InsertVertex { place } => {
                    if !self.insert_vertex_at_tol(place, super::SEGMENT_MENU_PX)
                        && self.status_left_message() == before
                    {
                        self.show_status_message("점을 넣지 못했습니다.");
                    }
                }
                SelectMenuAction::RemoveInnerPiece { piece, cut_hole } => {
                    if !self.remove_inner_piece(piece, cut_hole)
                        && self.status_left_message() == before
                    {
                        self.show_status_message(if cut_hole {
                            "안쪽 도형만큼 구멍을 내지 못했습니다."
                        } else {
                            "안쪽 도형을 지우지 못했습니다."
                        });
                    }
                }
                SelectMenuAction::EraseOverlap => self.erase_overlap_with_shape(),
            }
        }
        if close {
            ctx.data_mut(|d| d.remove::<OpenSelectMenu>(menu_id()));
            self.home_map.select_menu_open = false;
        } else {
            open.just_opened = false;
            ctx.data_mut(|d| d.insert_temp(menu_id(), open));
        }
    }
}
