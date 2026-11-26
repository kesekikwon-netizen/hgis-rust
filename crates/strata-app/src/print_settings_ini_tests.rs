//! TDD tests for `D4-05` (`print_settings_ini` 6-key INI roundtrip, defaults, error handling).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use strata_layout::sheet_composer::{SheetOrientation, SheetPaperSize};

use super::*;
use crate::app_state::{MainTab, StrataAppState};

#[test]
fn print_settings_ini_roundtrips_all_six_keys_preserving_other_sections() {
    let dir = tempfile::tempdir().expect("tempdir");
    let ini = dir.path().join("strata.ini");
    std::fs::write(&ini, "[general]\nfoo=bar\n").expect("seed ini");

    let saved = PrintIniSettings {
        printer: "Office A3".to_owned(),
        sheet: 1,
        overlap: 15.0,
        dpi: 600,
        marks: false,
        overview: false,
    };
    save_print_settings(&ini, &saved).expect("save print ini");
    let loaded = load_print_settings(&ini).expect("load print ini");
    assert_eq!(loaded, saved);
    assert_eq!(loaded.paper_size(), SheetPaperSize::A3);

    let raw = std::fs::read_to_string(&ini).expect("read raw");
    assert!(raw.contains("[general]") && raw.contains("foo=bar"));
    assert!(raw.contains("[print]"));
}

#[test]
fn print_settings_default_mode_uses_fit_actual_size_for_a0_vs_a4() {
    let mut app = StrataAppState::new_startup();
    app.printing.paper = SheetPaperSize::A4;
    app.drawing
        .set_paper_and_orientation(SheetPaperSize::A0, SheetOrientation::Portrait);
    app.open_studio_tab(MainTab::Print);
    assert!(!app.printing.single_sheet, "A0 on A4 must default to tiled mode");

    app.drawing
        .set_paper_and_orientation(SheetPaperSize::A4, SheetOrientation::Portrait);
    app.open_studio_tab(MainTab::Print);
    assert!(app.printing.single_sheet, "A4 on A4 fits actual size -> single sheet");
}
