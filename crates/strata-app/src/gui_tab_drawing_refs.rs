//! The reference layers in the map frame of a sheet: what is checked on the map (map sheets, soil, rivers,
//! the heritage rows …) is drawn on the sheet too, at the scale of the sheet, as the C++ sheet takes the
//! checked layers of the map (`target/cpp-ref/src/app/KaDrawingStudio.cpp:2121-2131`).

use eframe::egui::{Align2, Color32, FontFamily, FontId, Rect, Stroke};
use strata_canvas2d::viewport::ViewportTransform;

use super::gui_tab_drawing_frame::SheetFrame;
use crate::app_state::StrataAppState;
use crate::gui_tab_map::LABEL_FONT_FAMILY;
use crate::gui_tab_map::{paint_placed_labels, LabelDraw};
use crate::sheet_numbers::{badge_look, legend_site_rows, names_shown, Badge, SheetPaper, NAME_HALO_MM, NAME_MM};
use crate::survey_style::mm_to_points;

#[cfg(test)]
#[path = "gui_tab_drawing_refs_tests.rs"]
mod tests;

/// The map frame as a view of the map, and how many times the screen shows the paper enlarged.
pub(crate) fn sheet_reference_view(map_rect: Rect, centre: [f64; 2], px_per_meter: f64, px_per_mm: f32) -> (ViewportTransform, f32) {
    let view = ViewportTransform::new(centre, 1.0 / px_per_meter, [f64::from(map_rect.width()), f64::from(map_rect.height())]);
    (view, px_per_mm / mm_to_points(1.0))
}

/// Whether the letters of a reference row are written on a sheet. The names of the heritage sites are not:
/// on a sheet the numbers stand for them (`HeritageLayoutNumbers.cpp:744, 963-965`).
pub(crate) fn sheet_writes_labels_of(key: &str) -> bool {
    !key.starts_with(crate::heritage_run::KEY_PREFIX)
}

/// The names of the sites in place of their numbers: black letters of 2.2 mm with a white edge and no box,
/// each centred on its place (`HeritageLayoutNumbers.cpp:1066-1083`).
fn paint_site_names(f: &SheetFrame, badges: &[Badge]) {
    let font = FontId::new(NAME_MM * f.px_per_mm, FontFamily::Proportional);
    let draws: Vec<LabelDraw> = badges
        .iter()
        .map(|badge| {
            let galley = f.map_p.layout_no_wrap(badge.name.clone(), font.clone(), Color32::BLACK);
            let corner = f.w2m(badge.placed) - galley.size() * 0.5;
            LabelDraw { galley, ink: Color32::BLACK, angle: 0.0, origins: vec![corner] }
        })
        .collect();
    // The edge is a stroke of 0.5 mm along the letters: half of it lies outside them.
    paint_placed_labels(&f.map_p, &draws, &vec![Some(0); draws.len()], NAME_HALO_MM * 0.5 * f.px_per_mm, Color32::WHITE);
}

impl StrataAppState {
    /// Runs `paint` with `view` in the place of the map's view: the painters of the map then paint a map
    /// frame of a sheet, which the screen shows `paper_zoom` times enlarged.
    pub(crate) fn with_map_view(&mut self, view: ViewportTransform, paper_zoom: f32, paint: impl FnOnce(&mut Self)) {
        let of_the_map = std::mem::replace(&mut self.home_map.viewport, view);
        self.home_map.sheet_zoom = Some(paper_zoom);
        paint(self);
        self.home_map.sheet_zoom = None;
        self.home_map.viewport = of_the_map;
    }

    /// The base map, tile maps, cadastral tiles, and aligned user pictures (`MainWindowAlign.cpp:653-664`)
    /// checked on the map, clipped to the sheet map frame under the reference vector and survey layers.
    pub(super) fn paint_sheet_tile_layers(&mut self, f: &SheetFrame, view: ViewportTransform, paper_zoom: f32) {
        let ctx = f.map_p.ctx().clone();
        self.with_map_view(view, paper_zoom, |app| {
            app.paint_basemap_layer(&ctx, &f.map_p, f.map_rect);
            app.paint_reference_tile_layers(&ctx, &f.map_p, f.map_rect);
            app.paint_cadastral_layer(&ctx, &f.map_p, f.map_rect);
            app.paint_picture_layers(&ctx, &f.map_p, f.map_rect);
        });
    }

    /// Draws what is checked on the map into the map frame: the tile maps, the reference rows, and over them the survey's
    /// own layers (survey area, trenches, features, the distance rings), as the map draws them.
    pub(crate) fn paint_sheet_reference_layers(&mut self, f: &SheetFrame) {
        let (view, paper_zoom) = sheet_reference_view(f.map_rect, f.m2w(f.map_rect.center()), f.px_per_meter, f.px_per_mm);
        self.paint_sheet_tile_layers(f, view, paper_zoom);
        let ctx = f.map_p.ctx().clone();
        self.paint_reference_vector_layers_in(&ctx, &f.map_p, f.map_rect, &view, paper_zoom, sheet_writes_labels_of);
        self.paint_survey_tables_in(&ctx, &f.map_p, f.map_rect, &view, paper_zoom);
        self.paint_sheet_heritage_badges(f);
    }

    /// The numbers of the heritage sites near the survey area, each on its site: a circle in the colour
    /// of the kind with the number in it, and no line to it (`HeritageLayoutNumbers.cpp:1027-1110`).
    pub(super) fn paint_sheet_heritage_badges(&mut self, f: &SheetFrame) {
        let (north_west, south_east) = (f.m2w(f.map_rect.left_top()), f.m2w(f.map_rect.right_bottom()));
        let sheet_box = [north_west[0], south_east[1], south_east[0], north_west[1]];
        // At 1:5,000 and larger a sheet that asks for it writes the names in place of the numbers (`:630-632`).
        let names = names_shown(f.scale_denom, self.drawing.sheet.show_site_names_under_5000);
        let ctx = f.map_p.ctx().clone();
        let numbered = self.sheet_heritage_badges_async(&ctx, sheet_box);
        // The letters of a name, measured at a size of 100 and carried to 2.2 mm (`nameBoxMm`, `:117-123`).
        let letters_mm = |name: &str| f64::from(ctx.fonts_mut(|fonts| fonts.layout_no_wrap(name.to_owned(), FontId::new(100.0, FontFamily::Proportional), Color32::BLACK)).size().x / 100.0 * NAME_MM);
        let letters: Option<Vec<f64>> = names.then(|| numbered.iter().map(|badge| letters_mm(&badge.name)).collect());
        // The paper in millimetres from the sheet's corner: the map frame, and the legend card over it.
        let numbered = legend_site_rows(&numbered, names);
        let (per_mm, corner) = (f64::from(f.px_per_mm), f.sheet_rect.min);
        let mm = |rect: Rect| [f64::from(rect.left() - corner.x) / per_mm, f64::from(rect.top() - corner.y) / per_mm, f64::from(rect.right() - corner.x) / per_mm, f64::from(rect.bottom() - corner.y) / per_mm];
        let per_metre = f.px_per_meter / per_mm;
        let to_paper = strata_layout::badge_rings::ToPaper { scale: [per_metre, -per_metre], shift: [f64::from(f.mc.x - corner.x) / per_mm - f.scx * per_metre, f64::from(f.mc.y - corner.y) / per_mm + f.scy * per_metre] };
        let card = self.sheet_legend_card(f, numbered).map(|card| card.rect).filter(|card| card.intersects(f.map_rect));
        let paper = SheetPaper { to_paper, frame: mm(f.map_rect), blocks: card.map(mm).into_iter().collect(), scale: f.scale_denom, names: letters };
        let badges = self.sheet_heritage_badges_placed_async(&ctx, sheet_box, paper);
        if names {
            return paint_site_names(f, &badges);
        }
        let bold = FontFamily::Name(LABEL_FONT_FAMILY.into());
        let family = if f.map_p.ctx().fonts(|fonts| fonts.families().contains(&bold)) { bold } else { FontFamily::Proportional };
        for badge in badges.iter() {
            let look = badge_look(badge.number, badge.colour, f.px_per_mm);
            let (at, [red, green, blue], [ink_red, ink_green, ink_blue]) = (f.w2m(badge.placed), badge.colour, look.ink);
            // The circle has a black edge of 0.15 mm (`:1046-1050`).
            f.map_p.circle(at, look.diameter * 0.5, Color32::from_rgb(red, green, blue), Stroke::new(0.15 * f.px_per_mm, Color32::BLACK));
            f.map_p.text(at, Align2::CENTER_CENTER, badge.number.to_string(), FontId::new(look.letter, family.clone()), Color32::from_rgb(ink_red, ink_green, ink_blue));
        }
    }
}
