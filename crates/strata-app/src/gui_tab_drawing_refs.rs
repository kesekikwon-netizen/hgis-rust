//! The reference layers in the map frame of a sheet: what is checked on the map (map sheets, soil, rivers,
//! the heritage rows …) is drawn on the sheet too, at the scale of the sheet, as the C++ sheet takes the
//! checked layers of the map (`target/cpp-ref/src/app/KaDrawingStudio.cpp:2121-2131`).

use eframe::egui::{Align2, Color32, FontFamily, FontId, Rect, Stroke};
use strata_canvas2d::viewport::ViewportTransform;

use super::gui_tab_drawing_frame::SheetFrame;
use super::gui_tab_drawing_legend::ResolvedSheetLegend;
use crate::app_state::StrataAppState;
use crate::gui_tab_map::LABEL_FONT_FAMILY;
use crate::gui_tab_map::{paint_placed_labels, LabelDraw};
use crate::sheet_numbers::{badge_look, names_shown, Badge, BadgePlaceMode, SheetPaper, NAME_HALO_MM, NAME_MM};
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
    let font = FontId::new(f.font_px(NAME_MM * f.px_per_mm), FontFamily::Proportional);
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
    /// checked on the map, clipped to `target_rect` inside the sheet map frame.
    pub(super) fn paint_sheet_tile_layers(
        &mut self,
        f: &SheetFrame,
        target_rect: Rect,
        view: ViewportTransform,
        paper_zoom: f32,
    ) {
        let ctx = f.map_p.ctx().clone();
        self.with_map_view(view, paper_zoom, |app| {
            app.paint_basemap_layer(&ctx, &f.map_p, target_rect);
            app.paint_reference_tile_layers(&ctx, &f.map_p, target_rect);
            app.paint_cadastral_layer(&ctx, &f.map_p, target_rect);
            app.paint_picture_layers(&ctx, &f.map_p, target_rect);
        });
    }

    /// Draws what is checked on the map into the map frame: the tile maps, the reference rows, and over them the survey's
    /// own layers (survey area, trenches, features, the distance rings), as the map draws them.
    #[allow(dead_code)]
    pub(crate) fn paint_sheet_reference_layers(&mut self, f: &SheetFrame) {
        self.paint_sheet_reference_layers_with(f, None);
    }

    pub(crate) fn paint_sheet_reference_layers_with(&mut self, f: &SheetFrame, resolved: Option<&ResolvedSheetLegend>) {
        // Intersect with visible desk viewport so zooming in deeply never blows the 256-tile cap
        // or blurs rasterized reference vectors, while heritage badge numbering stays invariant over full `map_rect`.
        let vis_map = f.map_rect.intersect(f.rect);
        if vis_map.width() > 1.0 && vis_map.height() > 1.0 {
            let (view, paper_zoom) =
                sheet_reference_view(vis_map, f.m2w(vis_map.center()), f.px_per_meter, f.px_per_mm);
            self.paint_sheet_tile_layers(f, vis_map, view, paper_zoom);
            let ctx = f.map_p.ctx().clone();
            let pt_per_mm = f64::from(mm_to_points(1.0));
            let label_view = strata_mapengine::ViewBox {
                centre: [f.scx, f.scy],
                metres_per_point: (f.scale_denom / 1000.0) / pt_per_mm,
                width_pt: f.map_frame.width_mm * pt_per_mm,
                height_pt: f.map_frame.height_mm * pt_per_mm,
            };
            self.paint_reference_vector_layers_sheet(
                &ctx, &f.map_p, vis_map, &view, paper_zoom, sheet_writes_labels_of, label_view, f.interactive,
            );
            self.paint_survey_tables_in(&ctx, &f.map_p, vis_map, &view, paper_zoom);
        }
        self.paint_sheet_heritage_badges_with(f, resolved);
    }

    /// The numbers of the heritage sites near the survey area, each on its site: a circle in the colour
    /// of the kind with the number in it, and no line to it (`HeritageLayoutNumbers.cpp:1027-1110`).
    pub(super) fn paint_sheet_heritage_badges(&mut self, f: &SheetFrame) {
        self.paint_sheet_heritage_badges_with(f, None);
    }

    pub(super) fn paint_sheet_heritage_badges_with(&mut self, f: &SheetFrame, resolved: Option<&ResolvedSheetLegend>) {
        // Pure-f64 paper-mm bounds: bit-for-bit invariant across interactive sheet pan/zoom!
        let sheet_box = resolved.map_or_else(|| f.sheet_world_box_mm(), |r| r.sheet_box);
        let names = resolved.map_or_else(
            || names_shown(f.scale_denom, self.drawing.sheet.show_site_names_under_5000),
            |r| r.names,
        );
        let ctx = f.map_p.ctx().clone();
        let numbered = match resolved {
            Some(r) => std::sync::Arc::clone(&r.numbered),
            None => {
                let b = self.sheet_heritage_badges_async(&ctx, sheet_box);
                self.drawing.legend_badges = std::sync::Arc::clone(&b);
                b
            }
        };
        // Measure site name width at resident 12 pt (cached by epaint's built-in GalleyCache)
        // instead of rasterizing throwaway 100 pt CJK bitmaps into the 16k GlyphAtlas.
        let letters_mm = |name: &str| {
            f64::from(
                ctx.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(name.to_owned(), FontId::new(12.0, FontFamily::Proportional), Color32::BLACK)
                })
                .size()
                .x / 12.0
                    * NAME_MM,
            )
        };
        let letters: Option<Vec<f64>> = names.then(|| numbered.iter().map(|badge| letters_mm(&badge.name)).collect());
        let frame = f.map_frame_bounds_mm();
        let to_paper = f.to_paper_mm();
        let legend_rect_mm = match resolved {
            Some(r) => r.legend_rect_mm,
            None => {
                let rows = self.sheet_legend_rows_for_box(sheet_box, &numbered, names);
                let has_dem = self.sheet_legend_dem_ramp().is_some();
                self.sheet_legend_rect_mm(&rows, &numbered, has_dem)
            }
        };
        let blocks: Vec<[f64; 4]> = legend_rect_mm
            .map(|(base, off)| {
                let x0 = base.x_mm + f64::from(off[0]);
                let y0 = base.y_mm + f64::from(off[1]);
                [x0, y0, x0 + base.width_mm, y0 + base.height_mm]
            })
            .filter(|b| b[0] < frame[2] && b[2] > frame[0] && b[1] < frame[3] && b[3] > frame[1])
            .into_iter()
            .collect();
        let paper = SheetPaper { to_paper, frame, blocks, scale: f.scale_denom, names: letters };
        let mode = if f.interactive {
            let dragging = self.drawing.canvas_legend_drag_active
                || self.drawing.panel_legend_drag_active
                || self.drawing.map_adjust_dragging;
            BadgePlaceMode::Interactive { dragging }
        } else {
            BadgePlaceMode::Immediate
        };
        let badges = self.sheet_heritage_badges_placed_with_numbered(&ctx, numbered, paper, mode);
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
            f.map_p.text(at, Align2::CENTER_CENTER, badge.number.to_string(), FontId::new(f.font_px(look.letter), family.clone()), Color32::from_rgb(ink_red, ink_green, ink_blue));
        }
    }
}
