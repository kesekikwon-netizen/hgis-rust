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
        sheet: Some(1),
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

fn a3_capable_printer() -> super::super::print_device::Printer {
    use super::super::print_device::Printer;
    use super::super::print_plan::DevicePaper;
    Printer {
        name: "Office A3".to_owned(),
        is_default: true,
        file_output: false,
        papers: vec![
            DevicePaper::default_with_margins(SheetPaperSize::A4),
            DevicePaper::default_with_margins(SheetPaperSize::A3),
        ],
    }
}

#[test]
fn print_settings_missing_sheet_key_allows_a3_auto_select_while_explicit_zero_keeps_a4() {
    let dir = tempfile::tempdir().expect("tempdir");
    let ini_no_sheet = dir.path().join("no_sheet.ini");
    std::fs::write(&ini_no_sheet, "[general]\nfoo=bar\n").expect("seed no_sheet");

    let mut app_first = StrataAppState::new_startup();
    app_first.settings_ini = Some(ini_no_sheet);
    app_first.open_studio_tab(MainTab::Print);
    app_first.printing.install_catalog(vec![a3_capable_printer()]);
    assert_eq!(
        app_first.printing.paper,
        SheetPaperSize::A3,
        "missing [print]/sheet key must allow A3 auto-selection on first run"
    );

    let ini_explicit_a4 = dir.path().join("explicit_a4.ini");
    std::fs::write(&ini_explicit_a4, "[print]\nsheet=0\n").expect("seed explicit_a4");

    let mut app_a4 = StrataAppState::new_startup();
    app_a4.settings_ini = Some(ini_explicit_a4);
    app_a4.open_studio_tab(MainTab::Print);
    app_a4.printing.install_catalog(vec![a3_capable_printer()]);
    assert_eq!(
        app_a4.printing.paper,
        SheetPaperSize::A4,
        "explicit [print]/sheet=0 must keep A4 even when printer supports A3"
    );
}

#[test]
fn print_settings_ini_roundtrips_unc_and_special_char_printer_names_via_qt_ini() {
    let dir = tempfile::tempdir().expect("tempdir");
    for printer in [
        r"\\server\HP LaserJet",
        "HP, Office; Print=1",
    ] {
        let ini = dir.path().join("printer_escape.ini");
        let _ = std::fs::remove_file(&ini);
        let saved = PrintIniSettings {
            printer: printer.to_owned(),
            ..PrintIniSettings::default()
        };
        save_print_settings(&ini, &saved).expect("save escaped printer");
        let raw = std::fs::read_to_string(&ini).expect("read raw ini");
        let expected_escaped = strata_storage::qt_ini::escaped_string(printer);
        assert!(
            raw.contains(&format!("printer={expected_escaped}")),
            "INI must write Qt6 escaped value for {printer:?}; raw={raw}"
        );
        let loaded = load_print_settings(&ini).expect("load escaped printer");
        assert_eq!(loaded.printer, printer, "roundtrip failed for {printer:?}");
    }
}

#[test]
fn print_tab_reopen_preserves_session_single_sheet_and_re_evaluates_on_async_a3_switch() {
    // 1) Reopening Print tab with the same drawing must not overwrite the session radio choice.
    let mut app = StrataAppState::new_startup();
    app.printing.paper = SheetPaperSize::A4;
    app.drawing
        .set_paper_and_orientation(SheetPaperSize::A0, SheetOrientation::Portrait);
    app.open_studio_tab(MainTab::Print);
    assert!(!app.printing.single_sheet, "A0 on A4 defaults to tiled");

    app.printing.single_sheet = true;
    app.close_studio_tab(MainTab::Print);
    app.open_studio_tab(MainTab::Print);
    assert!(
        app.printing.single_sheet,
        "reopening Print tab must not overwrite the user's session single_sheet selection"
    );

    // 2) Async catalog auto-switching paper A4->A3 re-evaluates single_sheet when user has not chosen.
    let dir = tempfile::tempdir().expect("tempdir");
    let ini = dir.path().join("fresh.ini");
    std::fs::write(&ini, "[general]\nfoo=bar\n").expect("seed fresh");

    let mut app_async = StrataAppState::new_startup();
    app_async.settings_ini = Some(ini);
    app_async
        .drawing
        .set_paper_and_orientation(SheetPaperSize::A3, SheetOrientation::Portrait);
    app_async.open_studio_tab(MainTab::Print);
    assert!(!app_async.printing.single_sheet, "before catalog: A3 drawing on default A4 -> tiled");
    app_async.printing.install_catalog(vec![a3_capable_printer()]);
    assert_eq!(app_async.printing.paper, SheetPaperSize::A3);
    assert!(
        app_async.printing.single_sheet,
        "after async A3 auto-switch: A3 drawing fits on A3 at 100% -> single_sheet"
    );
}
