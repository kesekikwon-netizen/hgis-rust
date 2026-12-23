//! (1) 용지 범례 — `legend_visible` 토글 연동, `KaDrawingStudio::defaultItemRect(kIdLegend)`.
//!
//! Expands geology (`지질도`) into real formation names (`지층`/`기호`), soil (`토양도`) into
//! official terrain names (`soil_type_geo`), displays DEM elevation ramp (`해발높이 (m)`),
//! matches heritage legend text color to each heritage shape color, supports individual row
//! hiding with automatic upward reflow, and stays synchronized with Vector PDF output.

use std::sync::Arc;

use eframe::egui::{self, text::LayoutJob, text::TextFormat, Color32, FontFamily, FontId, Galley, Pos2, Stroke, Vec2};
use strata_layout::sheet_geometry::SheetRectMm;
use strata_layout::sheet_legend_flow::{
    legend_heading_mm, LEGEND_FONT_MAX_PT, LEGEND_FONT_MIN_PT, LEGEND_PAD_MM, MM_PER_PT,
};
use strata_layout::sheet_legend_layout::{auto_size_legend_mm, estimate_text_width_mm};
use strata_types::crs::CrsCode;

use crate::app_state::StrataAppState;
use crate::gui_layer_panel::gui_layer_panel_row_spec::layer_rows_for_context;
use crate::gui_tab_map::LABEL_FONT_FAMILY;
use crate::ref_vector::data::{HeightRamp, LayerLegendCategories};
use crate::sheet_numbers::{legend_kinds, names_shown, Badge};

use super::gui_tab_drawing_frame::SheetFrame;
use paint::{build_layout_items, paint_legend_body, SHEET_DEM_TOTAL_H_MM, SHEET_DEM_W_MM};
#[cfg(test)]
use paint::SHEET_DEM_HEADER;

#[path = "gui_tab_drawing_legend_paint.rs"]
mod paint;
#[path = "gui_tab_drawing_legend_rows.rs"]
mod rows;

pub(crate) use rows::{
    filter_visible_legend_rows, heritage_kind_key_base, heritage_site_key_base, index_legend_rows,
    legend_row_delete_rect, paint_legend_row_hover_delete, row_rects_to_mm,
    sheet_legend_omits_layer_name, IndexedLegendRow, LegendRow, ResolvedSheetLegend,
};

#[cfg(test)]
#[path = "gui_tab_drawing_legend_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "gui_tab_drawing_legend_tests_b.rs"]
mod tests_b;

impl StrataAppState {
    /// Layer, geology/soil category, kind, and numbered-site names for legacy legend tests.
    #[cfg(test)]
    pub(crate) fn sheet_legend_pdf_names(&self) -> Vec<String> {
        self.sheet_legend_pdf_names_for(&self.drawing.legend_badges)
    }

    /// Pure PDF legend text list matching `paint_sheet_legend` (respects `hidden_legend_rows`).
    #[cfg(test)]
    pub(crate) fn sheet_legend_pdf_names_for(&self, badges: &[Badge]) -> Vec<String> {
        let mut raw = self.sheet_legend_survey_rows();
        let active: Vec<(usize, &Badge)> = badges
            .iter()
            .enumerate()
            .filter(|(_, b)| self.is_active_heritage_badge_row(&b.layer_key))
            .collect();
        if !active.is_empty() {
            if names_shown(f64::from(self.drawing.sheet.scale_denominator), self.drawing.sheet.show_site_names_under_5000) {
                let active_owned: Vec<Badge> = active.iter().map(|(_, b)| (*b).clone()).collect();
                raw.extend(legend_kinds(&active_owned).into_iter().map(|(kind, colour)| LegendRow::Kind(colour, kind)));
            } else {
                raw.extend(active.into_iter().map(|(i, _)| LegendRow::Site(i)));
            }
        }
        let visible = filter_visible_legend_rows(index_legend_rows(raw, badges), &self.drawing.hidden_legend_rows);
        let mut out: Vec<String> = visible.into_iter().map(|r| r.display_label).collect();
        if self.sheet_legend_dem_ramp().is_some() {
            out.push(SHEET_DEM_HEADER.to_owned());
        }
        out
    }

    pub(crate) fn is_active_heritage_badge_row(&self, layer_key: &str) -> bool {
        self.left_layers.entries.iter().any(|e| {
            e.layer_key == layer_key && e.visible && self.home_map.real_survey.is_layer_visible(&e.label_ko) && self.sheet_numbers_on(&e.label_ko)
        })
    }

    /// Active DEM height ramp when `ref_dem` is present and checked in the left panel.
    pub(crate) fn sheet_legend_dem_ramp(&self) -> Option<HeightRamp> {
        let visible = self.left_layers.entries.iter().any(|e| {
            e.layer_key == crate::topo_download::dem::DEM_KEY
                && e.visible
                && self.home_map.real_survey.is_layer_visible(&e.label_ko)
        });
        visible.then(|| self.dem_legend_ramp()).flatten()
    }

    #[cfg(test)]
    pub(crate) fn sheet_legend_layer_names(&self) -> Vec<String> {
        self.sheet_legend_survey_rows().into_iter().filter_map(|row| if let LegendRow::Layer(_, name) = row { Some(name) } else { None }).collect()
    }

    fn sheet_legend_omits_row(&self, key: &str, name: &str) -> bool {
        if key == "vworld_cadastral_wms" { return false; }
        if key == crate::topo_download::dem::DEM_KEY
            || key.starts_with(crate::heritage_run::KEY_PREFIX)
            || key.starts_with("user:buffer_label_")
            || sheet_legend_omits_layer_name(name)
        {
            return true;
        }
        self.survey_tables.iter().find(|t| t.table == key).is_some_and(|t| t.layer.features.is_empty())
    }

    fn legend_title_galley(&self, painter: &egui::Painter, size: f32, ink: Color32) -> Arc<Galley> {
        let bold = FontFamily::Name(LABEL_FONT_FAMILY.into());
        let family = if self.drawing.sheet.legend_bold && painter.ctx().fonts(|fonts| fonts.families().contains(&bold)) { bold } else { FontFamily::Proportional };
        let format = TextFormat { font_id: FontId::new(size, family), color: ink, italics: self.drawing.sheet.legend_italic, ..Default::default() };
        painter.layout_job(LayoutJob::single_section(self.drawing.sheet.legend_title.clone(), format))
    }

    #[cfg(test)]
    fn sheet_legend_survey_rows(&self) -> Vec<LegendRow> {
        layer_rows_for_context(&self.left_layers, Color32::BLACK, Color32::BLACK, true)
            .into_iter()
            .filter(|row| !row.off_context && self.home_map.real_survey.is_layer_visible(&row.name) && !self.sheet_legend_omits_row(&row.key, &row.name))
            .map(|row| LegendRow::Layer(row.swatch, row.name))
            .collect()
    }

    fn raw_legend_rows_for_box(&self, sheet_box: [f64; 4], badges: &[Badge], names: bool) -> Vec<LegendRow> {
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let mut rows = Vec::new();
        for row in layer_rows_for_context(&self.left_layers, Color32::BLACK, Color32::BLACK, true) {
            if row.off_context || !self.home_map.real_survey.is_layer_visible(&row.name) || self.sheet_legend_omits_row(&row.key, &row.name) {
                continue;
            }
            match self.ref_vectors.legend_categories_within(&row.key, work_epsg, sheet_box) {
                LayerLegendCategories::Categorized(cats) => {
                    for cat in cats {
                        if row.key == crate::ref_vector::map::GEOLOGY.key && sheet_legend_omits_layer_name(&cat.label) { continue; }
                        rows.push(LegendRow::Category {
                            layer_key: row.key.clone(),
                            fill: cat.fill,
                            stroke: cat.stroke,
                            name: cat.label,
                        });
                    }
                }
                LayerLegendCategories::Uncategorized { has_visible: false }
                    if crate::ref_vector::map::is_categorized_ref_key(&row.key) => {}
                LayerLegendCategories::NotReady | LayerLegendCategories::Uncategorized { .. } => {
                    rows.push(LegendRow::Layer(row.swatch, row.name));
                }
            }
        }
        let active: Vec<(usize, &Badge)> = badges.iter().enumerate().filter(|(_, b)| self.is_active_heritage_badge_row(&b.layer_key)).collect();
        if names {
            let active_owned: Vec<Badge> = active.iter().map(|(_, b)| (*b).clone()).collect();
            rows.extend(legend_kinds(&active_owned).into_iter().map(|(name, colour)| LegendRow::Kind(colour, name)));
        } else {
            rows.extend(active.into_iter().map(|(i, _)| LegendRow::Site(i)));
        }
        rows
    }

    /// Builds visible indexed legend rows for `sheet_box` (filtering out `hidden_legend_rows`).
    pub(crate) fn sheet_legend_rows_for_box(&self, sheet_box: [f64; 4], badges: &[Badge], names: bool) -> Vec<IndexedLegendRow> {
        let indexed = index_legend_rows(self.raw_legend_rows_for_box(sheet_box, badges, names), badges);
        filter_visible_legend_rows(indexed, &self.drawing.hidden_legend_rows)
    }

    /// Deterministic pure-mm legend base rect + user offset shared across screen preview,
    /// `BadgePlacer`, and Vector PDF export.
    pub(crate) fn sheet_legend_rect_mm(&self, rows: &[IndexedLegendRow], badges: &[Badge], has_dem: bool) -> Option<(SheetRectMm, [f32; 2])> {
        if !self.drawing.sheet.legend_visible {
            return None;
        }
        let sheet = &self.drawing.sheet;
        let offset = self.drawing.item_offsets_mm.get(&crate::tab_drawing::SheetItem::Legend).copied().unwrap_or([0.0, 0.0]);
        if let Some([w_mm, h_mm]) = self.drawing.legend_size_mm {
            let base = SheetRectMm {
                x_mm: sheet.legend_rect.x_mm,
                y_mm: sheet.legend_rect.y_mm,
                width_mm: f64::from(w_mm.max(16.0)),
                height_mm: f64::from(h_mm.max(12.0)),
            };
            return Some((base, offset));
        }
        let map = sheet.map_frame;
        let font_pt = sheet.legend_font_pt;
        let heritage_pt = sheet.legend_heritage_font_pt;
        let heading_mm = legend_heading_mm(font_pt);
        let title_w = estimate_text_width_mm(
            &sheet.legend_title,
            f64::from(font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)),
        ) + 2.0 * LEGEND_PAD_MM
            + 4.0;
        let items = build_layout_items(rows, badges, font_pt, heritage_pt);
        let max_w = (map.width_mm * 0.55).max(32.0);
        let min_w = if has_dem { SHEET_DEM_W_MM + 2.0 * LEGEND_PAD_MM } else { 24.0 };
        let dem_wh = has_dem.then_some([SHEET_DEM_W_MM, SHEET_DEM_TOTAL_H_MM]);
        let [w_mm, h_mm] = auto_size_legend_mm(&items, title_w, heading_mm, max_w, map.height_mm, min_w, dem_wh);
        let x_mm = (map.right() - w_mm - 3.0).max(map.x_mm + 2.0);
        let base = SheetRectMm { x_mm, y_mm: sheet.legend_rect.y_mm, width_mm: w_mm, height_mm: h_mm };
        Some((base, offset))
    }

    /// Resolves pure-mm `sheet_box`, heritage badges, visible legend rows, DEM ramp, and legend
    /// box placement ONCE per frame for both badge avoidance and legend painting.
    pub(crate) fn resolve_sheet_legend(&mut self, f: &SheetFrame) -> ResolvedSheetLegend {
        let sheet_box = f.sheet_world_box_mm();
        let numbered = self.sheet_heritage_badges_async(f.sheet_p.ctx(), sheet_box);
        self.drawing.legend_badges = Arc::clone(&numbered);
        let names = names_shown(f.scale_denom, self.drawing.sheet.show_site_names_under_5000);
        let rows = self.sheet_legend_rows_for_box(sheet_box, &numbered, names);
        let dem = self.sheet_legend_dem_ramp();
        let legend_rect_mm = self.sheet_legend_rect_mm(&rows, &numbered, dem.is_some());
        ResolvedSheetLegend { sheet_box, names, numbered, rows, dem, legend_rect_mm }
    }

    /// 범례 상자와 항목들 (단일 패스 `ResolvedSheetLegend` 재사용).
    pub(crate) fn paint_sheet_legend_with(&mut self, f: &SheetFrame, resolved: Option<&ResolvedSheetLegend>) {
        let owned;
        let res = match resolved {
            Some(r) => r,
            None => {
                owned = self.resolve_sheet_legend(f);
                &owned
            }
        };
        if f.interactive {
            self.drawing.last_legend_all_rows = res.rows.iter().map(|r| (r.id.clone(), r.display_label.clone())).collect();
        }
        let Some((base_mm, offset_mm)) = res.legend_rect_mm else {
            return;
        };
        let base_r = f.mm_to_rect(base_mm);
        let moved = Vec2::new(offset_mm[0], offset_mm[1]) * f.px_per_mm;
        let leg_r = base_r.translate(moved);
        #[allow(clippy::cast_possible_truncation)]
        {
            self.drawing.last_legend_size_mm = Some([base_mm.width_mm as f32, base_mm.height_mm as f32]);
        }
        self.record_sheet_item_rect(f, crate::tab_drawing::SheetItem::Legend, base_r, moved);

        let sheet_p = f.sheet_p.clone();
        let ink = f.ink;
        let mm = f.px_per_mm;
        let font_pt = self.drawing.sheet.legend_font_pt;
        let heritage_pt = self.drawing.sheet.legend_heritage_font_pt;
        let heading_px = legend_heading_mm(font_pt) as f32 * mm;
        // Owner UI10 rounded-frame decision; content follows target/cpp-ref/src/app/KaDrawingStudio.cpp:2364-2390.
        sheet_p.rect_filled(leg_r, 6.0, Color32::from_rgba_unmultiplied(255, 255, 255, 245));
        sheet_p.rect_stroke(leg_r, 6.0, Stroke::new(0.9, ink), egui::StrokeKind::Middle);
        let title_clip = sheet_p.with_clip_rect(leg_r.intersect(f.rect));
        let title_px = f.font_px((f64::from(font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)) * MM_PER_PT) as f32 * mm);
        let title = self.legend_title_galley(&title_clip, title_px, ink);
        title_clip.galley(Pos2::new(leg_r.left() + LEGEND_PAD_MM as f32 * mm, leg_r.top() + heading_px * 0.5 - title.size().y * 0.5), title, ink);
        title_clip.line_segment(
            [Pos2::new(leg_r.left() + 1.4 * mm, leg_r.top() + heading_px - 0.5 * mm), Pos2::new(leg_r.right() - 1.4 * mm, leg_r.top() + heading_px - 0.5 * mm)],
            Stroke::new(0.5, Color32::from_rgb(200, 198, 190)),
        );
        let row_rects = paint_legend_body(&sheet_p, f.rect, leg_r, mm, ink, font_pt, heritage_pt, &res.rows, &res.numbered, res.dem, f.interactive);
        if f.interactive {
            let hover_pos = sheet_p.ctx().input(|i| (!i.pointer.primary_down()).then(|| i.pointer.hover_pos()).flatten());
            if let Some(hp) = hover_pos.filter(|p| {
                f.interact_rect.contains(*p)
                    && !self.drawing.map_adjust_active
                    && !self.drawing.coord_callout_mode
                    && !self.drawing.rail_pointer_owns
                    && !self.drawing.sheet_middle_panning
                    && self.drawing.context_menu_pos.is_none()
            }) {
                paint_legend_row_hover_delete(&title_clip, &row_rects, leg_r, hp);
            }
            self.drawing.legend_row_rects_mm = row_rects_to_mm(&row_rects, leg_r, mm);
            self.drawing.legend_row_rects = row_rects;
        }
    }
}
