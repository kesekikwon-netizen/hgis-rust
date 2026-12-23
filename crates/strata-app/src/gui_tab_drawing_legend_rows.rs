//! Stable occurrence-indexed legend row IDs, visibility filtering, omission rules,
//! and hover `×` delete affordance shared across `gui_tab_drawing_legend` and `gui_tab_drawing_items`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use strata_layout::sheet_geometry::SheetRectMm;

use crate::gui_layer_panel::gui_layer_panel_paint::SwatchKind;
use crate::ref_vector::data::HeightRamp;
use crate::sheet_numbers::Badge;

/// Single-pass per-frame resolved legend & heritage badge state shared across
/// `paint_sheet_heritage_badges_with` and `paint_sheet_legend_with` (zero duplicate scans).
pub(crate) struct ResolvedSheetLegend {
    pub(crate) sheet_box: [f64; 4],
    pub(crate) names: bool,
    pub(crate) numbered: Arc<[Badge]>,
    pub(crate) rows: Vec<IndexedLegendRow>,
    pub(crate) dem: Option<HeightRamp>,
    pub(crate) legend_rect_mm: Option<(SheetRectMm, [f32; 2])>,
}

/// Converts screen legend row rects into paper-mm rects relative to `leg_r.min` (pan/zoom-invariant).
pub(crate) fn row_rects_to_mm(row_rects: &[(String, Rect)], leg_r: Rect, px_per_mm: f32) -> Vec<(String, SheetRectMm)> {
    let inv_mm = 1.0 / f64::from(px_per_mm.max(1e-6));
    row_rects
        .iter()
        .map(|(id, r)| {
            (
                id.clone(),
                SheetRectMm {
                    x_mm: f64::from(r.left() - leg_r.left()) * inv_mm,
                    y_mm: f64::from(r.top() - leg_r.top()) * inv_mm,
                    width_mm: f64::from(r.width()) * inv_mm,
                    height_mm: f64::from(r.height()) * inv_mm,
                },
            )
        })
        .collect()
}

/// A single row of the print-layout legend.
#[derive(Clone)]
pub(crate) enum LegendRow {
    /// Checked survey/reference layer with its panel swatch and display name.
    Layer(SwatchKind, String),
    /// Geology formation (`지층`/`기호`), soil (`soil_type_geo`/VWorld), or DEM landform unit inside the map frame.
    /// Raw unmultiplied `[r, g, b, a]` preserves exact color parity across screen preview and Vector PDF.
    Category { layer_key: String, fill: [u8; 4], stroke: [u8; 4], name: String },
    /// Index into the shared `Arc<[Badge]>` slice (numbered heritage site).
    Site(usize),
    /// Unique heritage dataset kind shown when site names stand on the map (`<= 1:5,000`).
    Kind([u8; 3], &'static str),
}

/// Legend row paired with its stable occurrence-indexed hide ID and human label.
#[derive(Clone)]
pub(crate) struct IndexedLegendRow {
    pub(crate) id: String,
    pub(crate) display_label: String,
    pub(crate) row: LegendRow,
}

/// Right-edge `×` hit rect for one legend row (inset so it never covers `leg_r.center()`).
pub(crate) fn legend_row_delete_rect(row_r: Rect, leg_r: Rect) -> Option<Rect> {
    let side = (row_r.height() - 2.0).clamp(10.0, 14.0);
    if row_r.width() < side + 18.0 {
        return None;
    }
    let btn = Rect::from_center_size(
        Pos2::new(row_r.right() - side * 0.5 - 2.0, row_r.center().y),
        Vec2::splat(side),
    );
    (!btn.contains(leg_r.center())).then_some(btn)
}

/// Paints subtle row hover highlight and the right-edge `×` delete badge on interactive sheets.
pub(crate) fn paint_legend_row_hover_delete(
    clip: &egui::Painter,
    row_rects: &[(String, Rect)],
    leg_r: Rect,
    hover_pos: Pos2,
) {
    for (_, rr) in row_rects {
        if rr.contains(hover_pos) {
            if let Some(btn) = legend_row_delete_rect(*rr, leg_r) {
                let over = btn.contains(hover_pos);
                clip.rect_filled(*rr, 2.0, Color32::from_rgba_unmultiplied(212, 168, 75, 36));
                let bg = if over {
                    Color32::from_rgb(220, 38, 38)
                } else {
                    Color32::from_rgba_unmultiplied(185, 28, 28, 230)
                };
                clip.rect_filled(btn, 3.0, bg);
                let c = btn.center();
                let d = (btn.width() * 0.26).max(2.2);
                let st = Stroke::new(1.4, Color32::WHITE);
                clip.line_segment([c + Vec2::new(-d, -d), c + Vec2::new(d, d)], st);
                clip.line_segment([c + Vec2::new(-d, d), c + Vec2::new(d, -d)], st);
            }
            break;
        }
    }
}

/// C++ `LayoutService::sheetLegendOmitsLayerName` (`LayoutService.cpp:1369-1379`),
/// `GeologyMapService::omitFromSheetLegend` (`GeologyMapService.cpp:358-362`),
/// `BasemapOps.cpp:2087` (`지형 음영`), and `KaDrawingStudio.cpp:2662` (`layout_blank`).
#[must_use]
pub(crate) fn sheet_legend_omits_layer_name(name: &str) -> bool {
    const OMIT_CONTAINS: [&str; 8] = ["흙토람 그림", "VWorld 위성", "지적 본번", "지적 부번", "부정합", "주향경사", "지질경계", "단층추정"];
    const OMIT_PREFIXES: [&str; 3] = ["Google 위성", "위성지도", "지적"];
    let n = name.trim();
    n.is_empty()
        || matches!(n, "layout_blank" | "도면번호" | "지질 음영" | "지형 음영" | "위성")
        || OMIT_PREFIXES.iter().any(|p| n.starts_with(p))
        || OMIT_CONTAINS.iter().any(|t| n.contains(t))
}

/// Stable occurrence key prefix for a heritage site row (excludes volatile `badge.number`).
pub(crate) fn heritage_site_key_base(layer_key: &str, name: &str) -> String {
    format!("site:{layer_key}:{name}")
}

/// Stable occurrence key prefix for a heritage kind row.
pub(crate) fn heritage_kind_key_base([r, g, b]: [u8; 3], label: &str) -> String {
    format!("kind:{r},{g},{b}:{label}")
}

fn row_key_and_label(row: &LegendRow, badges: &[Badge]) -> (String, String) {
    match row {
        LegendRow::Layer(_, name) => (format!("layer:{name}"), name.clone()),
        LegendRow::Category { layer_key, name, .. } => (format!("cat:{layer_key}:{name}"), name.clone()),
        LegendRow::Kind(rgb, name) => (heritage_kind_key_base(*rgb, name), (*name).to_owned()),
        LegendRow::Site(i) => match badges.get(*i) {
            Some(b) => (heritage_site_key_base(&b.layer_key, &b.name), format!("{} {}", b.number, b.name)),
            None => (format!("site:missing:{i}"), String::new()),
        },
    }
}

/// Assigns stable `#occ` IDs to every raw legend row in visual order (before hiding).
pub(crate) fn index_legend_rows(raw: Vec<LegendRow>, badges: &[Badge]) -> Vec<IndexedLegendRow> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = Vec::with_capacity(raw.len());
    for row in raw {
        let (base, display_label) = row_key_and_label(&row, badges);
        let occ = counts.entry(base.clone()).or_insert(0);
        let id = format!("{base}#{}", *occ);
        *occ += 1;
        out.push(IndexedLegendRow { id, display_label, row });
    }
    out
}

/// Filters indexed rows by `hidden` while preserving exact visual order for automatic upward reflow.
pub(crate) fn filter_visible_legend_rows(
    indexed: Vec<IndexedLegendRow>,
    hidden: &BTreeSet<String>,
) -> Vec<IndexedLegendRow> {
    if hidden.is_empty() {
        return indexed;
    }
    indexed.into_iter().filter(|r| !hidden.contains(&r.id)).collect()
}
