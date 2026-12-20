//! Shared real sheet scene for print/export, target/cpp-ref/src/app/KaDrawingStudio.cpp:3758-3855.
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Painter, Rect, Stroke};

use super::gui_tab_drawing_frame::SheetFrame;
use super::gui_tab_drawing_refs::{sheet_reference_view, sheet_writes_labels_of};
use crate::app_state::StrataAppState;
use crate::gui_tab_map::{paint_placed_labels, LabelDraw, LABEL_FONT_FAMILY};
use crate::sheet_numbers::{
    badge_look, legend_site_rows, names_shown, Badge, SheetPaper, NAME_HALO_MM, NAME_MM,
};

fn paint_backdrop_site_names(f: &SheetFrame, badges: &[Badge]) {
    let font = FontId::new(NAME_MM * f.px_per_mm, FontFamily::Proportional);
    let draws: Vec<LabelDraw> = badges
        .iter()
        .map(|badge| {
            let galley = f.map_p.layout_no_wrap(badge.name.clone(), font.clone(), Color32::BLACK);
            let corner = f.w2m(badge.placed) - galley.size() * 0.5;
            LabelDraw { galley, ink: Color32::BLACK, angle: 0.0, origins: vec![corner] }
        })
        .collect();
    paint_placed_labels(&f.map_p, &draws, &vec![Some(0); draws.len()], NAME_HALO_MM * 0.5 * f.px_per_mm, Color32::WHITE);
}

impl StrataAppState {
    // Scale the same scene typography as the output, rather than relayout at thumbnail font sizes.
    // target/cpp-ref/src/app/KaPrintDialog.cpp:74-81,455-456.
    pub(crate) fn paint_scaled_sheet(&mut self, mut painter: Painter, target: Rect) {
        use egui::{emath::TSTransform, layers::ShapeIdx, Pos2, Vec2};
        let design = self.drawing.screen_px_per_mm.unwrap_or(1.65);
        let source = Rect::from_min_size(Pos2::ZERO, Vec2::new(self.drawing.sheet.width_mm as f32, self.drawing.sheet.height_mm as f32) * design);
        let clip = painter.clip_rect();
        let (ctx, layer) = (painter.ctx().clone(), painter.layer_id());
        let start = ctx.graphics_mut(|layers| layers.entry(layer).next_idx());
        painter.set_clip_rect(source);
        self.paint_sheet_on(painter, source, design);
        let transform = TSTransform::new(target.min.to_vec2(), target.width() / source.width());
        ctx.graphics_mut(|layers| {
            let shapes = layers.entry(layer);
            let end = shapes.next_idx();
            shapes.transform_range(start, end, transform);
            for index in start.0..end.0 {
                shapes.mutate_shape(ShapeIdx(index), |shape| shape.clip_rect = shape.clip_rect.intersect(clip));
            }
        });
    }

    pub(crate) fn paint_sheet_for_print(&mut self, ctx: &egui::Context, paper: Rect, px_per_mm: f32) {
        self.paint_sheet_on(ctx.layer_painter(egui::LayerId::background()), paper, px_per_mm);
    }

    pub(crate) fn paint_sheet_on(&mut self, painter: Painter, paper: Rect, px_per_mm: f32) {
        painter.rect_filled(paper, 0.0, Color32::WHITE);
        let screen_items = std::mem::take(&mut self.drawing.item_rects);
        let f = self.sheet_frame_for(paper, paper, px_per_mm, painter, false);
        self.paint_sheet_map_layers(&f);
        self.paint_sheet_grid(&f);
        self.paint_sheet_legend(&f);
        self.paint_sheet_chrome(&f);
        self.paint_sheet_coord_points(&f);
        self.drawing.item_rects = screen_items;
    }

    /// Backdrop-only offscreen paint for vector PDF export (`PdfExportSettings.cpp:25`): renders
    /// basemap tiles, reference tile layers, cadastral WMS, downloaded reference vectors, and
    /// heritage site badges while excluding survey vectors, map border, grid, legend, and chrome
    /// so `VectorSheetPdf` draws crisp vector geometry and text without blurry duplicates underneath.
    pub(crate) fn paint_sheet_backdrop_for_pdf(&mut self, ctx: &egui::Context, paper: Rect, px_per_mm: f32) {
        self.paint_sheet_backdrop_on(ctx.layer_painter(egui::LayerId::background()), paper, px_per_mm);
    }

    pub(crate) fn paint_sheet_backdrop_on(&mut self, painter: Painter, paper: Rect, px_per_mm: f32) {
        painter.rect_filled(paper, 0.0, Color32::WHITE);
        let screen_items = std::mem::take(&mut self.drawing.item_rects);
        let f = self.sheet_frame_for(paper, paper, px_per_mm, painter, false);
        let (view, paper_zoom) =
            sheet_reference_view(f.map_rect, f.m2w(f.map_rect.center()), f.px_per_meter, f.px_per_mm);
        let ctx = f.map_p.ctx().clone();
        self.with_map_view(view, paper_zoom, |app| {
            app.paint_basemap_layer(&ctx, &f.map_p, f.map_rect);
            app.paint_reference_tile_layers(&ctx, &f.map_p, f.map_rect);
            app.paint_cadastral_layer(&ctx, &f.map_p, f.map_rect);
        });
        self.paint_reference_vector_layers_in(&ctx, &f.map_p, f.map_rect, &view, paper_zoom, sheet_writes_labels_of);
        self.paint_backdrop_heritage_badges(&f);
        self.drawing.item_rects = screen_items;
    }

    /// Heritage number badges or site names on the PDF backdrop (`HeritageLayoutNumbers.cpp:1027-1110`),
    /// avoiding the vector legend footprint without painting the egui legend card itself.
    fn paint_backdrop_heritage_badges(&mut self, f: &SheetFrame) {
        let (north_west, south_east) = (f.m2w(f.map_rect.left_top()), f.m2w(f.map_rect.right_bottom()));
        let sheet_box = [north_west[0], south_east[1], south_east[0], north_west[1]];
        let names = names_shown(f.scale_denom, self.drawing.sheet.show_site_names_under_5000);
        let ctx = f.map_p.ctx().clone();
        let numbered = self.sheet_heritage_badges_async(&ctx, sheet_box);
        let letters_mm = |name: &str| {
            f64::from(
                ctx.fonts(|fonts| {
                    fonts.layout_no_wrap(name.to_owned(), FontId::new(100.0, FontFamily::Proportional), Color32::BLACK)
                })
                .size()
                .x / 100.0 * NAME_MM,
            )
        };
        let letters: Option<Vec<f64>> = names.then(|| numbered.iter().map(|b| letters_mm(&b.name)).collect());
        let numbered_rows = legend_site_rows(&numbered, names);
        let (per_mm, corner) = (f64::from(f.px_per_mm), f.sheet_rect.min);
        let mm = |r: Rect| [
            f64::from(r.left() - corner.x) / per_mm,
            f64::from(r.top() - corner.y) / per_mm,
            f64::from(r.right() - corner.x) / per_mm,
            f64::from(r.bottom() - corner.y) / per_mm,
        ];
        let per_metre = f.px_per_meter / per_mm;
        let to_paper = strata_layout::badge_rings::ToPaper {
            scale: [per_metre, -per_metre],
            shift: [
                f64::from(f.mc.x - corner.x) / per_mm - f.scx * per_metre,
                f64::from(f.mc.y - corner.y) / per_mm + f.scy * per_metre,
            ],
        };
        let card = self.sheet_legend_card(f, numbered_rows).map(|c| c.rect).filter(|r| r.intersects(f.map_rect));
        let paper = SheetPaper { to_paper, frame: mm(f.map_rect), blocks: card.map(mm).into_iter().collect(), scale: f.scale_denom, names: letters };
        let badges = self.sheet_heritage_badges_placed_async(&ctx, sheet_box, paper);
        if names {
            return paint_backdrop_site_names(f, &badges);
        }
        let bold = FontFamily::Name(LABEL_FONT_FAMILY.into());
        let family = if f.map_p.ctx().fonts(|fonts| fonts.families().contains(&bold)) { bold } else { FontFamily::Proportional };
        for badge in badges.iter() {
            let look = badge_look(badge.number, badge.colour, f.px_per_mm);
            let (at, [red, green, blue], [ink_r, ink_g, ink_b]) = (f.w2m(badge.placed), badge.colour, look.ink);
            f.map_p.circle(at, look.diameter * 0.5, Color32::from_rgb(red, green, blue), Stroke::new(0.15 * f.px_per_mm, Color32::BLACK));
            f.map_p.text(at, Align2::CENTER_CENTER, badge.number.to_string(), FontId::new(look.letter, family.clone()), Color32::from_rgb(ink_r, ink_g, ink_b));
        }
    }
}
