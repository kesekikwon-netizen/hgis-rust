//! Interactive tile preview with click-to-skip & restore-all
//! (`target/cpp-ref/src/app/KaPrintDialog.cpp:189-201,327-333,443-446`).

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

use super::print_plan::{Page, PrintPlan};
use crate::app_state::StrataAppState;
use crate::gui_theme_fonts::ui_colors;

/// Matches the topmost (last-painted, highest-index) tile containing `pos` so overlap-strip
/// clicks follow visual Z-order (`0..N` paint order).
fn hit_test_tile(pages: &[Page], paper: Rect, px_per_mm: f32, pos: Pos2) -> Option<usize> {
    pages.iter().enumerate().rev().find_map(|(index, page)| {
        let [x, y, w, h] = page.source_mm.map(|v| v as f32 * px_per_mm);
        let tile = Rect::from_min_size(paper.min + Vec2::new(x, y), Vec2::new(w, h)).intersect(paper);
        tile.contains(pos).then_some(index)
    })
}

#[cfg(test)]
pub(crate) fn render_print_preview(app: &mut StrataAppState, ui: &mut egui::Ui, height: f32) {
    render_print_preview_with_plan(app, ui, height, None);
}

pub(crate) fn render_print_preview_with_plan(
    app: &mut StrataAppState,
    ui: &mut egui::Ui,
    height: f32,
    cached_plan: Option<&PrintPlan>,
) {
    let drawing = [app.drawing.sheet.width_mm, app.drawing.sheet.height_mm];
    let drawing_scale = f64::from(app.drawing.sheet.scale_denominator);
    let owned_plan = match cached_plan {
        Some(_) => None,
        None => app.printing.synced_plan(drawing, drawing_scale).ok(),
    };
    let plan = cached_plan.or(owned_plan.as_ref());
    let several_tiles = !app.printing.single_sheet
        && plan.is_some_and(|p| p.pages.len() > 1);
    let footer_h = if !several_tiles {
        0.0
    } else if ui.available_width() < 460.0 {
        56.0
    } else {
        36.0
    };
    let canvas_h = (height - footer_h).max(60.0);

    ui.vertical(|ui| {
        let size = Vec2::new(ui.available_width().max(1.0), canvas_h);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let painter = ui.painter_at(rect);
        // Dark Ash desk surrounds the preserved white printed sheet (§1.3).
        painter.rect_filled(rect, ui_colors::RADIUS_CARD, ui_colors::abyss());

        let dimensions = if let Some(p) = plan {
            if app.printing.single_sheet {
                p.paper_mm
            } else {
                [drawing[0] * p.ratio, drawing[1] * p.ratio]
            }
        } else {
            drawing
        };
        let [width, height_mm] = dimensions.map(|v| (v as f32).max(1.0));
        let room = rect.shrink(24.0);
        let px_per_mm = (room.width() / width).min(room.height() / height_mm).max(0.01);
        let paper = Rect::from_center_size(room.center(), Vec2::new(width, height_mm) * px_per_mm);
        painter.rect_filled(paper.translate(Vec2::new(3.0, 4.0)), 0.0, Color32::from_black_alpha(30));
        painter.rect_filled(paper, 0.0, Color32::WHITE);

        let target = if let Some(p) = plan {
            if app.printing.single_sheet {
                if let Some(first) = p.pages.first() {
                    let [x, y, w, h] = first.target_mm.map(|v| v as f32 * px_per_mm);
                    Rect::from_min_size(paper.min + Vec2::new(x, y), Vec2::new(w, h))
                } else {
                    paper
                }
            } else {
                paper
            }
        } else {
            paper
        };
        app.paint_scaled_sheet(painter.with_clip_rect(paper), target);

        let clicked_pos = response.clicked().then(|| response.interact_pointer_pos()).flatten();
        let mut toggle_idx: Option<(usize, usize)> = None;
        if let Some(p) = plan.filter(|_| !app.printing.single_sheet) {
            let total = p.pages.len();
            if let Some(pos) = clicked_pos {
                if let Some(index) = hit_test_tile(&p.pages, paper, px_per_mm, pos) {
                    toggle_idx = Some((index, total));
                }
            }
            let clipped = painter.with_clip_rect(paper);
            for (index, page) in p.pages.iter().enumerate() {
                let [x, y, w, h] = page.source_mm.map(|v| v as f32 * px_per_mm);
                let tile = Rect::from_min_size(paper.min + Vec2::new(x, y), Vec2::new(w, h)).intersect(paper);
                let is_skipped = app.printing.skipped.contains(&index);
                if is_skipped {
                    clipped.rect_filled(tile, 0.0, Color32::from_rgba_unmultiplied(110, 108, 102, 130));
                    draw_skip_hatch(&clipped, tile);
                    clipped.rect_stroke(tile, 0.0, Stroke::new(1.0, Color32::from_rgb(130, 128, 120)), egui::StrokeKind::Inside);
                } else {
                    clipped.rect_stroke(tile, 0.0, Stroke::new(1.0, Color32::from_rgb(181, 87, 58)), egui::StrokeKind::Inside);
                }
                let label_color = if is_skipped { Color32::from_rgb(95, 93, 88) } else { Color32::BLACK };
                clipped.text(
                    tile.left_top() + Vec2::splat(4.0),
                    egui::Align2::LEFT_TOP,
                    page.sheet_number.to_string(),
                    egui::FontId::proportional(12.0),
                    label_color,
                );
            }
        }
        if let Some((idx, total)) = toggle_idx {
            app.printing.toggle_sheet(idx, total);
        }
        painter.rect_stroke(paper, 0.0, Stroke::new(1.0, ui_colors::border_strong()), egui::StrokeKind::Outside);

        if several_tiles {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("미리보기에서 장을 누르면 이번 인쇄에서 빼거나 다시 넣습니다. 잘못 나온 장만 다시 찍을 때 쓰세요.")
                        .size(11.5)
                        .color(ui_colors::ink_muted()),
                );
                if !app.printing.skipped.is_empty() && ui.button("모두 다시 넣기").clicked() {
                    app.printing.restore_all_sheets();
                }
            });
        }
    });
}

fn draw_skip_hatch(painter: &egui::Painter, tile: Rect) {
    let step = 12.0_f32;
    let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(70, 68, 64, 160));
    let span = tile.width() + tile.height();
    let mut offset = step;
    while offset < span {
        let p0 = Pos2::new(tile.left() + (offset - tile.height()).max(0.0), tile.top() + offset.min(tile.height()));
        let p1 = Pos2::new(tile.left() + offset.min(tile.width()), tile.top() + (offset - tile.width()).max(0.0));
        painter.line_segment([p0, p1], stroke);
        offset += step;
    }
}
