//! Sheet layout checks for `checklist_state.rs`
//! (`target/cpp-ref/src/core/ProjectStateBuilder.cpp:13,89-139`,
//! `target/cpp-ref/src/core/ChecklistStateSheets.cpp:52-108`).

use serde_json::{json, Map, Value};
use strata_types::crs::WorkCrs;

use super::{layers_for, DomainLayer, Offenders};
use crate::app_state::StrataAppState;
use crate::tab_drawing::SheetItem;

/// `ProjectStateBuilder.cpp:13` — largest scale denominator that qualifies as 개별유구실측도.
const FEATURE_DETAIL_MAX_SCALE: f64 = 200.0;

/// Active composed working sheet snapshot evaluated against target extents.
pub(super) struct ComposedSheetSnapshot {
    /// Ground map extent `[min_x, min_y, max_x, max_y]` in work CRS metres (EPSG:5186 or EPSG:5187).
    pub(super) map_ext: [f64; 4],
    pub(super) scale_denom: f64,
    pub(super) work_crs: WorkCrs,
    pub(super) missing_elements: Vec<&'static str>,
}

pub(super) fn snapshot_for(app: &StrataAppState) -> Option<ComposedSheetSnapshot> {
    if !app.has_composed_working_sheet() {
        return None;
    }
    let s = &app.drawing.sheet;
    if !s.map_frame.is_valid() {
        return None;
    }
    let scale_denom = f64::from(s.scale_denominator);
    let center = app
        .drawing
        .sheet_center
        .or_else(|| app.reference_circle_centre())
        .unwrap_or(app.home_map.viewport.center_xy);
    if !center[0].is_finite() || !center[1].is_finite() {
        return None;
    }
    let half_w = scale_denom * (s.map_frame.width_mm / 1000.0) * 0.5;
    let half_h = scale_denom * (s.map_frame.height_mm / 1000.0) * 0.5;
    let map_ext = [
        center[0] - half_w,
        center[1] - half_h,
        center[0] + half_w,
        center[1] + half_h,
    ];
    // ChecklistStateSheets.cpp:87-108 (`missingSheetElements`): either scale bar or scale label satisfies scale.
    let mut missing_elements = Vec::new();
    if !app.sheet_item_on(SheetItem::NorthArrow) {
        missing_elements.push("방위");
    }
    if !app.sheet_item_on(SheetItem::ScaleBar) && !app.sheet_item_on(SheetItem::ScaleText) {
        missing_elements.push("축척");
    }
    if !app.sheet_item_on(SheetItem::Legend) {
        missing_elements.push("범례");
    }
    Some(ComposedSheetSnapshot {
        map_ext,
        scale_denom,
        work_crs: app.work_crs,
        missing_elements,
    })
}

fn union_extent(extents: impl Iterator<Item = [f64; 4]>) -> Option<[f64; 4]> {
    let mut acc: Option<[f64; 4]> = None;
    for b in extents {
        if !b.iter().all(|v| v.is_finite()) {
            continue;
        }
        acc = Some(match acc {
            None => b,
            Some(c) => [c[0].min(b[0]), c[1].min(b[1]), c[2].max(b[2]), c[3].max(b[3])],
        });
    }
    acc
}

/// Evaluates whether `sheet_ext` shows and/or covers `target` (`ChecklistStateSheets.cpp:74-82`).
/// Both boxes are in work CRS metres (EPSG:5186 or EPSG:5187). Uses closed-interval box
/// intersection uniformly for 0D points, 1D axis-aligned lines, and 2D boxes.
fn sheet_view(sheet_ext: [f64; 4], target: Option<[f64; 4]>) -> (bool, bool) {
    let Some(t) = target else {
        return (false, false);
    };
    if !t.iter().all(|v| v.is_finite()) || !sheet_ext.iter().all(|v| v.is_finite()) {
        return (false, false);
    }
    let overlaps = sheet_ext[0] <= t[2]
        && sheet_ext[2] >= t[0]
        && sheet_ext[1] <= t[3]
        && sheet_ext[3] >= t[1];
    if !overlaps {
        return (false, false);
    }
    // `ChecklistStateSheets.cpp:79-81` — half a percent of the frame absorbs rounding.
    let pad = 0.005 * (sheet_ext[2] - sheet_ext[0]).max(sheet_ext[3] - sheet_ext[1]);
    let covers = t[0] >= sheet_ext[0] - pad
        && t[2] <= sheet_ext[2] + pad
        && t[1] >= sheet_ext[1] - pad
        && t[3] <= sheet_ext[3] + pad;
    (true, covers)
}

pub(super) fn apply_sheet_checks(
    sheet: &ComposedSheetSnapshot,
    layers: &[DomainLayer<'_>],
    is_visible: &dyn Fn(&str) -> bool,
    counts: (usize, bool),
    st: &mut Map<String, Value>,
    off: &mut Offenders,
) {
    let (sa_count, has_features) = counts;
    let survey_ext = union_extent(
        layers_for(layers, "survey_area")
            .filter(|l| is_visible(&l.name))
            .filter_map(|l| crate::survey_paint_layers::table_extent_in(l.table, sheet.work_crs)),
    );
    let features_ext = union_extent(
        layers_for(layers, "feature_poly")
            .chain(layers_for(layers, "feature_line"))
            .filter(|l| is_visible(&l.name))
            .filter_map(|l| crate::survey_paint_layers::table_extent_in(l.table, sheet.work_crs)),
    );
    let (survey_shows, survey_covers) = sheet_view(sheet.map_ext, survey_ext);
    let (features_shows, features_covers) = sheet_view(sheet.map_ext, features_ext);

    // ProjectStateBuilder.cpp:105-117
    st.insert("layout_exists:site_location".to_owned(), json!(sa_count > 0 && survey_shows));
    st.insert("layout_exists:feature_plan".to_owned(), json!(has_features && features_shows));
    st.insert("layout_exists:survey_area_map".to_owned(), json!(sa_count > 0 && survey_shows));
    st.insert(
        "layout_exists:feature_detail".to_owned(),
        json!(has_features && features_shows && sheet.scale_denom <= FEATURE_DETAIL_MAX_SCALE),
    );

    // ProjectStateBuilder.cpp:120-137
    let mut cut: Vec<&'static str> = Vec::new();
    if survey_ext.is_some() && !survey_covers {
        cut.push("조사구역");
    }
    if features_ext.is_some() && !features_covers {
        cut.push("유구");
    }
    let covers = cut.is_empty();
    st.insert("sheet_covers_targets".to_owned(), json!(covers));
    if !covers {
        off.note("sheet_covers_targets", format!("잘린 것: {}", cut.join("·")));
    }
    let has_elements = sheet.missing_elements.is_empty();
    st.insert("sheet_has_elements".to_owned(), json!(has_elements));
    if !has_elements {
        off.note("sheet_has_elements", format!("빠진 것: {}", sheet.missing_elements.join("·")));
    }
}
