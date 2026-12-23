//! Builds structured Vector-PDF legend (`PdfLegendSpec`) and coordinate callouts (`PdfCoordCallout`)
//! from `StrataAppState` using the exact same pure-mm rules as screen preview.

use std::collections::{BTreeMap, BTreeSet};

use strata_layout::sheet_composer::DrawingSheet;
use strata_layout::sheet_geometry::SheetRectMm;
use strata_layout::sheet_legend_flow::{
    heritage_badge_diam_mm, heritage_kind_square_mm, legend_body_pt, legend_heading_mm,
    legend_row_height_mm, LEGEND_FONT_MAX_PT, LEGEND_FONT_MIN_PT, LEGEND_PAD_MM,
};
use strata_layout::sheet_legend_layout::{auto_size_legend_mm, estimate_text_width_mm, LegendLayoutItem};
use strata_layout::sheet_pdf_vector::{
    PdfCoordCallout, PdfDemRamp, PdfLegendRow, PdfLegendSpec, PdfSwatch,
};

use crate::app_state::StrataAppState;
use crate::gui_layer_panel::gui_layer_panel_paint::SwatchKind;
use crate::ref_vector::data::HeightRamp;
use crate::ref_vector::elevation::height_colour;
use crate::sheet_numbers::{legend_kinds, names_shown, Badge};
use crate::tab_drawing::DrawingTabState;
use crate::topo_download::dem::legend::{height_at, tick_text, ticks};

use super::super::gui_tab_drawing_legend::{
    heritage_kind_key_base, heritage_site_key_base, IndexedLegendRow, LegendRow,
};
use super::super::sheet_coord_points::{
    callout_shape, free_box_rect_in_paper, inside_map_frame, tag_for, xy_text, BoxMm,
};

/// Background-worker heritage badge refresh payload when PDF export misses the UI badge cache.
pub(super) struct PendingPdfBadges {
    pub(super) asked: crate::sheet_numbers::Asked,
    pub(super) read: Vec<crate::sheet_numbers::ReadSiteEntry>,
    pub(super) names: bool,
    pub(super) active_keys: Vec<String>,
    pub(super) hidden_rows: BTreeSet<String>,
    /// Present when the legend is auto-sized (`legend_size_mm == None`): `(map_frame, offset_mm)`.
    pub(super) auto_size_frame: Option<(SheetRectMm, [f32; 2])>,
}

fn swatch_to_pdf(symbol: SwatchKind) -> PdfSwatch {
    match symbol {
        SwatchKind::DomainLine { stroke, .. } => PdfSwatch::Line { stroke_rgba: stroke.to_srgba_unmultiplied() },
        SwatchKind::DomainMarker { fill, stroke, .. } => {
            PdfSwatch::Marker { fill_rgba: fill.to_srgba_unmultiplied(), stroke_rgba: stroke.to_srgba_unmultiplied() }
        }
        SwatchKind::DomainFill { fill, stroke, .. } => {
            PdfSwatch::Fill { fill_rgba: fill.to_srgba_unmultiplied(), stroke_rgba: stroke.to_srgba_unmultiplied() }
        }
        SwatchKind::BufferBand => PdfSwatch::Outline { stroke_rgba: [184, 58, 24, 255] },
        _ => PdfSwatch::Outline { stroke_rgba: [68, 66, 60, 255] },
    }
}

fn build_pdf_dem(ramp: HeightRamp) -> PdfDemRamp {
    let marks = ticks(ramp);
    let tick_labels = marks.iter().map(|m| tick_text(*m)).collect();
    let steps = 32usize;
    let mut colors_rgb = Vec::with_capacity(steps);
    for i in 0..steps {
        let place = 1.0 - i as f64 / (steps - 1) as f64;
        #[allow(clippy::cast_possible_truncation)]
        colors_rgb.push(height_colour(height_at(&marks, place) as f32, ramp));
    }
    PdfDemRamp {
        title: "해발높이 (m)".to_owned(),
        note: "비선형 눈금".to_owned(),
        ticks: tick_labels,
        colors_rgb,
    }
}

fn legend_rows_to_pdf(rows: &[IndexedLegendRow], badges: &[Badge]) -> Vec<PdfLegendRow> {
    rows.iter()
        .filter_map(|indexed| match &indexed.row {
            LegendRow::Layer(swatch, text) => {
                Some(PdfLegendRow::Layer { swatch: swatch_to_pdf(*swatch), text: text.clone() })
            }
            LegendRow::Category { fill, stroke, name, .. } => Some(PdfLegendRow::Layer {
                swatch: PdfSwatch::Fill { fill_rgba: *fill, stroke_rgba: *stroke },
                text: name.clone(),
            }),
            LegendRow::Kind(colour, name) => {
                Some(PdfLegendRow::HeritageKind { colour: *colour, text: (*name).to_owned() })
            }
            LegendRow::Site(i) => badges.get(*i).map(|b| PdfLegendRow::HeritageSite {
                number: b.number,
                colour: b.colour,
                text: b.name.clone(),
            }),
        })
        .collect()
}

/// Applies heritage badges computed on the background PDF thread into `spec` without UI blocking,
/// honoring the same occurrence-indexed `hidden_rows` filter as screen preview.
pub(super) fn apply_worker_badges(spec: &mut PdfLegendSpec, pending: &PendingPdfBadges) {
    let computed = StrataAppState::compute_badges_for_worker(&pending.asked, &pending.read);
    let active: Vec<Badge> = computed
        .iter()
        .filter(|b| pending.active_keys.iter().any(|k| k == &b.layer_key))
        .cloned()
        .collect();
    spec.rows.retain(|r| matches!(r, PdfLegendRow::Layer { .. }));
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    if pending.names {
        for (kind, colour) in legend_kinds(&active) {
            let base = heritage_kind_key_base(colour, kind);
            let occ = counts.entry(base.clone()).or_insert(0);
            let id = format!("{base}#{}", *occ);
            *occ += 1;
            if !pending.hidden_rows.contains(&id) {
                spec.rows.push(PdfLegendRow::HeritageKind { colour, text: kind.to_owned() });
            }
        }
    } else {
        for b in active {
            let base = heritage_site_key_base(&b.layer_key, &b.name);
            let occ = counts.entry(base.clone()).or_insert(0);
            let id = format!("{base}#{}", *occ);
            *occ += 1;
            if !pending.hidden_rows.contains(&id) {
                spec.rows.push(PdfLegendRow::HeritageSite { number: b.number, colour: b.colour, text: b.name });
            }
        }
    }
    if let Some((map, off)) = pending.auto_size_frame {
        let (body_pt, h_pt) = (legend_body_pt(spec.font_pt), f64::from(spec.heritage_font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT)));
        let items: Vec<LegendLayoutItem> = spec.rows.iter().map(|row| match row {
            PdfLegendRow::Layer { text, .. } => LegendLayoutItem { icon_w_mm: 4.6, base_h_mm: legend_row_height_mm(spec.font_pt, spec.heritage_font_pt, false, None), font_pt: body_pt, text: text.clone() },
            PdfLegendRow::HeritageKind { text, .. } => LegendLayoutItem { icon_w_mm: heritage_kind_square_mm(spec.heritage_font_pt), base_h_mm: legend_row_height_mm(spec.font_pt, spec.heritage_font_pt, true, None), font_pt: h_pt, text: text.clone() },
            PdfLegendRow::HeritageSite { number, text, .. } => LegendLayoutItem { icon_w_mm: heritage_badge_diam_mm(*number, spec.heritage_font_pt), base_h_mm: legend_row_height_mm(spec.font_pt, spec.heritage_font_pt, true, Some(*number)), font_pt: h_pt, text: text.clone() },
        }).collect();
        let heading = legend_heading_mm(spec.font_pt);
        let title_w = estimate_text_width_mm(&spec.title, f64::from(spec.font_pt.clamp(LEGEND_FONT_MIN_PT, LEGEND_FONT_MAX_PT))) + 2.0 * LEGEND_PAD_MM + 4.0;
        let dem_wh = spec.dem.as_ref().map(|_| [24.0, 31.0]);
        let min_w = if dem_wh.is_some() { 24.0 + 2.0 * LEGEND_PAD_MM } else { 24.0 };
        let [w_mm, h_mm] = auto_size_legend_mm(&items, title_w, heading, (map.width_mm * 0.55).max(32.0), map.height_mm, min_w, dem_wh);
        let x_mm = (map.right() - w_mm - 3.0).max(map.x_mm + 2.0) + f64::from(off[0]);
        spec.rect_mm = SheetRectMm { x_mm, y_mm: spec.rect_mm.y_mm, width_mm: w_mm, height_mm: h_mm };
    }
}

/// Extracts display labels from a finalized `PdfLegendSpec` so `SheetPdfInputs.rows` stays in
/// strict parity with expanded categories and DEM ramp entries.
pub(super) fn pdf_legend_row_texts(spec: &PdfLegendSpec) -> Vec<String> {
    let mut out: Vec<String> = spec
        .rows
        .iter()
        .map(|row| match row {
            PdfLegendRow::Layer { text, .. } | PdfLegendRow::HeritageKind { text, .. } => text.clone(),
            PdfLegendRow::HeritageSite { number, text, .. } => format!("{number} {text}"),
        })
        .collect();
    if let Some(dem) = spec.dem.as_ref() {
        out.push(dem.title.clone());
    }
    out
}

pub(super) fn build_pdf_legend_and_callouts(
    app: &mut StrataAppState,
    sheet: &DrawingSheet,
    center: [f64; 2],
) -> (PdfLegendSpec, Vec<PdfCoordCallout>, Option<PendingPdfBadges>) {
    let map_frame = if sheet.map_frame.is_valid() {
        sheet.map_frame
    } else {
        sheet.standard_chrome().map
    };
    let (sheet_box, _) = DrawingTabState::sync_map_extent_to_frame(
        center,
        f64::from(sheet.scale_denominator),
        map_frame.width_mm,
        map_frame.height_mm,
        true,
    );
    let names = names_shown(f64::from(sheet.scale_denominator), sheet.show_site_names_under_5000);
    let (badges, pending) = if let Some(cached) = app.cached_sheet_heritage_badges(sheet_box) {
        app.drawing.legend_badges = std::sync::Arc::clone(&cached);
        (cached, None)
    } else {
        let auto_size_frame = app.drawing.legend_size_mm.is_none().then(|| {
            let off = app.drawing.item_offsets_mm.get(&crate::tab_drawing::SheetItem::Legend).copied().unwrap_or([0.0, 0.0]);
            (map_frame, off)
        });
        let pending = app.sheet_badges_worker_inputs(sheet_box).map(|(asked, read)| {
            let active_keys = asked.rows.iter().map(|(k, _)| k.clone()).collect();
            PendingPdfBadges {
                asked,
                read,
                names,
                active_keys,
                hidden_rows: app.drawing.hidden_legend_rows.clone(),
                auto_size_frame,
            }
        });
        (std::sync::Arc::clone(&app.drawing.legend_badges), pending)
    };
    let rows = app.sheet_legend_rows_for_box(sheet_box, &badges, names);
    let dem = app.sheet_legend_dem_ramp();
    let rect_mm = app
        .sheet_legend_rect_mm(&rows, &badges, dem.is_some())
        .map_or(sheet.legend_rect, |(base, off)| SheetRectMm {
            x_mm: base.x_mm + f64::from(off[0]),
            y_mm: base.y_mm + f64::from(off[1]),
            width_mm: base.width_mm,
            height_mm: base.height_mm,
        });
    let spec = PdfLegendSpec {
        visible: sheet.legend_visible,
        rect_mm,
        title: sheet.legend_title.clone(),
        font_pt: sheet.legend_font_pt,
        heritage_font_pt: sheet.legend_heritage_font_pt,
        rows: legend_rows_to_pdf(&rows, &badges),
        dem: dem.map(build_pdf_dem),
    };
    let callouts = build_pdf_coord_callouts(app, sheet, center);
    (spec, callouts, pending)
}

fn build_pdf_coord_callouts(app: &StrataAppState, sheet: &DrawingSheet, center: [f64; 2]) -> Vec<PdfCoordCallout> {
    if app.drawing.coord_callouts.is_empty() {
        return Vec::new();
    }
    let map_frame = BoxMm {
        x: sheet.map_frame.x_mm,
        y: sheet.map_frame.y_mm,
        w: sheet.map_frame.width_mm,
        h: sheet.map_frame.height_mm,
    };
    let paper_wh = [sheet.width_mm, sheet.height_mm];
    let mut used = Vec::new();
    let mut out = Vec::new();
    for (index, point) in app.drawing.coord_callouts.iter().enumerate() {
        let tip = sheet.world_to_sheet_mm(center, point.ground);
        if !tip[0].is_finite() || !tip[1].is_finite() || !inside_map_frame(tip, map_frame) {
            continue;
        }
        let box_mm = free_box_rect_in_paper(tip, &used, paper_wh);
        used.push(box_mm);
        let shape = callout_shape(tip, box_mm);
        let text = xy_text(point.ground[0], point.ground[1]);
        let (line_x, line_y) = text.split_once('\n').unwrap_or((&text, ""));
        out.push(PdfCoordCallout {
            shaft_mm: shape.shaft,
            head_mm: shape.head,
            box_mm: [box_mm.x, box_mm.y, box_mm.w, box_mm.h],
            letter_box_mm: [shape.letter.x, shape.letter.y, shape.letter.w, shape.letter.h],
            tag: tag_for(index),
            line_x: line_x.to_owned(),
            line_y: line_y.to_owned(),
        });
    }
    out
}
