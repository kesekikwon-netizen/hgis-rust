//! Unit tests for `sheet_legend_layout`: unclipped multi-column packing, water-filling,
//! word-preserving line wrapping, empty-item safety, and DEM coordination.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn item(text: &str, font_pt: f64, icon_w_mm: f64, base_h_mm: f64) -> LegendLayoutItem {
    LegendLayoutItem { icon_w_mm, base_h_mm, font_pt, text: text.to_owned() }
}

#[test]
fn empty_and_degenerate_boxes_never_panic() {
    let empty = plan_legend_layout(&[], 200.0, 100.0, 2.0);
    assert!(empty.placements.is_empty());
    assert_eq!(empty.col_count, 1);

    let tiny = plan_legend_layout(&[item("대구 동촌 유적추정지", 24.0, 6.0, 8.0)], 6.0, 8.0, 2.0);
    assert_eq!(tiny.placements.len(), 1);
    let joined: String = tiny.placements[0].lines.concat();
    assert_eq!(joined, "대구 동촌 유적추정지", "wrapping in tiny box must never drop characters");
}

#[test]
fn wide_card_uses_full_height_and_natural_column_widths_without_clipping() {
    // Reproduces screenshot scenario: ~120 Korean heritage items at 6 pt inside a 400 x 180 mm card.
    let items: Vec<LegendLayoutItem> = (1..=120)
        .map(|i| item(&format!("대구 동촌유원지 조성사업부지내 문화재 지표조사 {i}"), 6.0, 4.2, 4.4))
        .collect();
    let plan = plan_legend_layout(&items, 396.0, 175.0, 2.0);
    assert_eq!(plan.placements.len(), 120);
    // 175 / 4.4 = 39 rows per column -> 4 columns (NOT 18 narrow 21mm columns!).
    assert!(plan.col_count <= 5, "should fill height into ~4 wide columns, got {}", plan.col_count);
    for p in &plan.placements {
        assert_eq!(p.lines.len(), 1, "each row must fit unwrapped in its wide column: {:?}", p.lines);
        let text_w = p.width_mm - items[p.item_index].icon_w_mm - LEGEND_ICON_GAP_MM;
        assert!(estimate_text_width_mm(&p.lines[0], 6.0) <= text_w + 0.5, "row clipped: col_w={}", p.width_mm);
    }
    // Verify bottom of first column uses most of the available height instead of leaving 40% blank.
    let col0_max_y = plan.placements.iter().filter(|p| p.col == 0).map(|p| p.y_mm + p.height_mm).fold(0.0, f64::max);
    assert!(col0_max_y >= 165.0, "column 0 must fill card height before starting column 1: {col0_max_y}");
}

#[test]
fn narrow_card_wraps_long_korean_names_preserving_all_characters_and_spaces() {
    let long_name = "대구 동촌유원지 조성사업부지내 문화재 지표조사";
    let items = vec![item("조사구역", 9.0, 4.6, 4.8), item(long_name, 9.0, 5.0, 5.4)];
    let plan = plan_legend_layout(&items, 42.0, 80.0, 2.0);
    assert_eq!(plan.col_count, 1);
    assert_eq!(plan.placements[0].lines, vec!["조사구역"]);
    assert!(plan.placements[1].lines.len() >= 2, "long name must wrap inside 42mm card");
    assert_eq!(plan.placements[1].lines.concat(), long_name, "word-wrapping must preserve every character and space");
    assert!(plan.placements[1].height_mm > items[1].base_h_mm, "wrapped row height must grow for multiple lines");
}

#[test]
fn pass1_expands_column_width_to_fill_available_card_width_for_hover_delete() {
    let items = vec![item("조사구역", 6.0, 4.6, 3.2), item("유구 (면)", 6.0, 4.6, 3.2)];
    let plan = plan_legend_layout(&items, 44.0, 40.0, 2.0);
    assert_eq!(plan.col_count, 1);
    assert!((plan.placements[0].width_mm - 44.0).abs() < 1e-6, "single column must span full avail_w");
}

#[test]
fn pdf_14pt_heritage_title_stays_single_line_inside_62mm_card() {
    // Matches sheet_pdf_legend_tests.rs: rect_mm.width_mm=62.0 -> avail_w=58.0, 14pt badge diam=6.82mm.
    let items = vec![item("대구 동촌 유적추정지", 14.0, 6.82, 7.7)];
    let plan = plan_legend_layout(&items, 58.0, 90.0, 2.0);
    assert_eq!(plan.placements[0].lines, vec!["대구 동촌 유적추정지"]);
}

#[test]
fn dem_stacks_below_when_room_exists_and_moves_to_side_when_rows_are_tall() {
    let short = vec![item("조사구역", 8.0, 4.6, 4.2)];
    let (_, side_short, pos_short) = plan_legend_with_dem(&short, 65.0, 90.0, 5.0, Some([24.0, 31.0]));
    assert!(!side_short);
    assert!(pos_short.unwrap()[1] < 20.0);

    // 20 longer rows inside 60×60 mm cannot fit above the 31 mm DEM bar even with multi-column wrap,
    // so DEM moves cleanly to the right side (`box_w = 60 >= 24 + 24 = 48`).
    let tall: Vec<LegendLayoutItem> = (1..=20).map(|i| item(&format!("대구 동촌유원지 유적 {i}"), 8.0, 4.8, 5.0)).collect();
    let (_, side_tall, pos_tall) = plan_legend_with_dem(&tall, 60.0, 60.0, 5.0, Some([24.0, 31.0]));
    assert!(side_tall, "tall rows must push DEM to the right side instead of clipping it");
    assert!(pos_tall.unwrap()[0] > 30.0);
}
