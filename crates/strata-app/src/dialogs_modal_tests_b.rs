//! `dialogs_modal` 회귀 시험.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::app_state::StrataAppState;
use crate::dialogs_modal::*;
use strata_layout::sheet_composer::SheetPaperSize;
use strata_layout::sheet_composer::SheetOrientation;


// D8 KaNewSurveyDialog / KaLongitudeRuler / KaLayerInformationPanel
// D16 KaLineColorDialog / KaSurveyAreaDialog / KaSubmitDialog
// D19 KaTrenchDialog 하단 버튼·개별편집 + KaDrawingStudio SpinBox 범위

#[test]
fn test_d5_account_dialog_half_filled_validation() {
    let mut st = crate::dialogs_account::AccountDialogState::default();

    // half filled (ID only) -> blocked
    st.ngii_creds.username = "user1".to_owned();
    st.ngii_creds.password = String::new();
    assert!(!st.validate_credentials());
    assert_eq!(
        st.validation_error.as_deref(),
        Some("아이디와 비밀번호를 모두 입력하거나 두 항목을 모두 비워 주세요.")
    );

    // password only also blocked
    st.ngii_creds.username = String::new();
    st.ngii_creds.password = "secret".to_owned();
    assert!(!st.validate_credentials());
    assert!(st.validation_error.is_some());

    // both empty -> allowed
    st.ngii_creds.username = String::new();
    st.ngii_creds.password = String::new();
    assert!(st.validate_credentials());
    assert_eq!(st.validation_error, None);

    // both filled -> allowed
    st.ngii_creds.username = "user1".to_owned();
    st.ngii_creds.password = "secret".to_owned();
    assert!(st.validate_credentials());
    assert_eq!(st.validation_error, None);
}

// S3-2 (WU-09): ActiveModalDialog excludes the legacy NGII topographic browser modal
// (15 blocking, 8 modeless) while ngii_topographic_ui re-exports from ngii_topographic_geo remain intact.
#[test]
fn test_s3_2_active_modals_exclude_ngii_topo_and_preserve_geo_reexports() {
    let blocking = [
        ActiveModalDialog::NewSurvey,
        ActiveModalDialog::SurveyContour,
        ActiveModalDialog::AccountSettings,
        ActiveModalDialog::ExportSubmitPackage,
        ActiveModalDialog::PaperSetup,
        ActiveModalDialog::HeritageRegionSelect,
        ActiveModalDialog::PdfPreparing,
        ActiveModalDialog::ControlPoint,
        ActiveModalDialog::SurveyArea,
        ActiveModalDialog::LineColor,
        ActiveModalDialog::VectorStyle,
        ActiveModalDialog::CadastralStyle,
        ActiveModalDialog::GeoTiffExporting,
        ActiveModalDialog::DemHillshade,
        ActiveModalDialog::About,
    ];
    let modeless = [
        ActiveModalDialog::HeritageBrowser,
        ActiveModalDialog::CadastralDownload,
        ActiveModalDialog::DemDownload,
        ActiveModalDialog::DemClass,
        ActiveModalDialog::ReferenceStatus,
        ActiveModalDialog::TrenchGenerator,
        ActiveModalDialog::TopographicImport,
        ActiveModalDialog::CadImportNotice,
    ];
    assert_eq!(blocking.len(), 15);
    assert_eq!(modeless.len(), 8);
    // Exhaustive match proves at compile time that only the 23 valid modal variants exist.
    let expected_blocking = |modal: ActiveModalDialog| match modal {
        ActiveModalDialog::NewSurvey
        | ActiveModalDialog::SurveyContour
        | ActiveModalDialog::AccountSettings
        | ActiveModalDialog::ExportSubmitPackage
        | ActiveModalDialog::PaperSetup
        | ActiveModalDialog::HeritageRegionSelect
        | ActiveModalDialog::PdfPreparing
        | ActiveModalDialog::ControlPoint
        | ActiveModalDialog::SurveyArea
        | ActiveModalDialog::LineColor
        | ActiveModalDialog::VectorStyle
        | ActiveModalDialog::CadastralStyle
        | ActiveModalDialog::GeoTiffExporting
        | ActiveModalDialog::DemHillshade
        | ActiveModalDialog::About => true,
        ActiveModalDialog::HeritageBrowser
        | ActiveModalDialog::CadastralDownload
        | ActiveModalDialog::DemDownload
        | ActiveModalDialog::DemClass
        | ActiveModalDialog::ReferenceStatus
        | ActiveModalDialog::TrenchGenerator
        | ActiveModalDialog::TopographicImport
        | ActiveModalDialog::CadImportNotice => false,
    };
    for modal in blocking {
        assert!(modal.is_blocking_modal(), "{modal:?} must be blocking");
        assert!(expected_blocking(modal), "{modal:?}");
    }
    for modal in modeless {
        assert!(!modal.is_blocking_modal(), "{modal:?} must be modeless");
        assert!(!expected_blocking(modal), "{modal:?}");
    }
    // Preserved ngii_topographic_geo re-exports through crate::ngii_topographic_ui:
    // work CRS EPSG:5187 -> submission/portal EPSG:5179 and EPSG:4326 [lon, lat].
    let work_xy = [220_000.0_f64, 360_000.0_f64];
    let portal_5179 =
        crate::ngii_topographic_ui::portal_center(work_xy, strata_types::crs::WorkCrs::Epsg5187)
            .expect("EPSG:5187 -> EPSG:5179 conversion");
    assert!(portal_5179[0].is_finite() && portal_5179[1].is_finite());
    let wgs84 =
        crate::ngii_topographic_ui::center_wgs84(work_xy, strata_types::crs::WorkCrs::Epsg5187)
            .expect("EPSG:5187 -> EPSG:4326 conversion");
    let sheets = crate::ngii_topographic_ui::nearby_sheet_numbers(wgs84);
    assert!(
        !sheets.is_empty() && sheets.iter().all(|s| s.len() == 6),
        "sheets={sheets:?}"
    );
}

#[test]
fn test_modal_exclusive_guard_blocks_duplicate_popup_and_dirty_reject_confirmation() {
    let mut ctrl = ModalDialogController::default();
    assert!(ctrl.show_exclusive_modal(ActiveModalDialog::PaperSetup));
    assert_eq!(ctrl.active, Some(ActiveModalDialog::PaperSetup));

    // 이미 모달이 떠 있는 상태에서 다른 모달 실행 시 차단
    assert!(!ctrl.show_exclusive_modal(ActiveModalDialog::DemDownload));
    assert_eq!(ctrl.active, Some(ActiveModalDialog::PaperSetup));

    // 미저장 변경사항이 있고 사용자가 아직 확인하지 않은 경우 닫기 거부
    let err = ctrl
        .try_reject_active_modal(true, true, false)
        .expect_err("dirty modal must ask confirmation");
    assert_eq!(err, "저장되지 않은 변경사항이 있습니다. 닫으시겠습니까?");
    assert_eq!(ctrl.active, Some(ActiveModalDialog::PaperSetup));

    // 사용자가 닫기 확인 시 정상 종료
    assert!(ctrl.try_reject_active_modal(true, true, true).is_ok());
    assert_eq!(ctrl.active, None);
}

// D11 KaPaperDialog.cpp:90-186 + KaPrintDialog.cpp:126-208
#[test]
fn test_d11_paper_dialog_scale_note_and_print_tile_options() {
    let printing = crate::dlg_drawing_print::print_state::PrintTabState::default();
    assert!((printing.overlap_mm - 10.0).abs() < 1e-9);
    assert!(printing.marks);
    assert!(printing.overview);

    // 「직접 입력」 only swaps the reading line for an entry field; the other presets
    // take their size from the paper (KaPaperDialog.cpp:161-175).
    let mut app = StrataAppState::new_startup();
    app.drawing
        .set_paper_and_orientation(SheetPaperSize::A4, SheetOrientation::Landscape);
    assert!(!app.modals.custom_paper_mode);
    app.modals.custom_paper_mode = true;
    app.drawing.sheet.width_mm = 317.0;
    app.drawing.sheet.height_mm = 220.0;
    assert!((app.drawing.sheet.width_mm - 317.0).abs() < 1e-9);
    assert!((app.drawing.sheet.height_mm - 220.0).abs() < 1e-9);
    assert_eq!(
        ModalDialogController::paper_scale_note(SheetPaperSize::A4, SheetOrientation::Landscape),
        "A4 가로는 좌·우·위 1cm를 더 준 현장 용지(317×220mm)입니다. A4 종이 한 장에 찍으면 약 90%로 줄어 종이 위 축척이 달라집니다. 축척대로 찍으려면 인쇄 창에서 A3 또는 여러 장 나눠 찍기를 고르세요."
    );
    assert_eq!(
        ModalDialogController::paper_scale_note(
            SheetPaperSize::A3,
            SheetOrientation::Landscape
        ),
        "기본은 A4 세로입니다. A4 가로는 좌·우·위 1cm를 더 줍니다."
    );
}

/// 새 조사 창(고정 크기)에 「같은 이름…」 거절 문구가 떠도 「다음」·「취소」가 창 밖으로
/// 잘리지 않는다. 화면 없이 egui 한 프레임을 그려 글자 위치를 잰다.
#[test]
fn test_new_survey_dialog_keeps_buttons_visible_with_refusal_text() {
    use eframe::egui;
    const REFUSAL: &str = "같은 이름의 조사 파일이 이미 있습니다. 기존 파일은 그대로 두었습니다. 다른 조사명이나 폴더를 선택해 주세요.";
    let ctx = egui::Context::default();
    let mut app = StrataAppState::new_startup();
    crate::gui_theme_fonts::configure_korean_fonts_and_theme(&ctx, &app.theme);
    app.modals.new_survey_error = Some(REFUSAL.to_owned());
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1440.0, 900.0),
        )),
        ..Default::default()
    };
    let mut out = None;
    for _ in 0..3 {
        let mut open = true;
        out = Some({ let mut out = ctx.run_pass(raw.clone(), |ctx| {
            crate::dlg_new_survey::render_new_survey(&mut app, ctx, &mut open);
        }); out.textures_delta.clear(); out });
    }
    let out = out.expect("one frame was drawn");
    let drawn = |needle: &str| {
        out.shapes.iter().find_map(|cs| match &cs.shape {
            egui::epaint::Shape::Text(t) if t.galley.job.text == needle => {
                Some((t.galley.rect.translate(t.pos.to_vec2()), cs.clip_rect))
            }
            _ => None,
        })
    };
    assert!(drawn(REFUSAL).is_some(), "the refusal text must be drawn");
    for label in ["다음", "취소"] {
        let (rect, clip) = drawn(label).unwrap_or_else(|| panic!("{label} must be drawn"));
        assert!(clip.contains_rect(rect), "{label} is clipped: {rect:?} outside {clip:?}");
    }
}
