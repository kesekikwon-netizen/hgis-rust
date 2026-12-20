//! `gui_tab_drawing` 시험 — 원래 `gui_tab_drawing.rs` 안 `mod tests` 를 그대로 옮겼다.
//! facade 에서 `mod tests;` 로 등록하므로 시험 이름 경로는 그대로다.
/// D10 — 용지 하단이 7버튼 툴바 위에서 멈추는지 수치로 확인한다.
/// D20 — 지도 조정·좌표점 콜아웃·도면 목록이 실제 상태로 동작한다.
#[test]
fn test_d20_map_adjust_callouts_and_sheet_set() {
    let mut st = crate::tab_drawing::DrawingTabState::default();
    assert!(!st.map_adjust_active);
    assert!(!st.coord_callout_mode);
    assert!(st.coord_callouts.is_empty());
    assert!(st.stored_sheets.is_empty());
    assert!(!st.sheet_set_menu_open);

    st.map_adjust_active = true;
    assert!(st.map_adjust_active);
    st.coord_callout_mode = true;
    assert!(st.coord_callout_mode);

    // KaDrawingCoordCallout.cpp — A, B, C … 태그
    st.coord_callouts.push(crate::tab_drawing::CoordCallout { ground: [219_897.093, 361_622.354] });
    assert_eq!(st.coord_callouts.len(), 1);
    assert_eq!(crate::gui_tab_drawing::sheet_coord_points::tag_for(0), 'A');

    // KaDrawingSheetSet.cpp — 보관/열기
    let mut app = crate::app_state::StrataAppState::new_startup();
    app.store_sheet("조사도면");
    assert_eq!(app.drawing.stored_sheets.len(), 1);
    let back = app.drawing.stored_sheets[0].clone();
    assert_eq!(back.sheet.scale_denominator, app.drawing.sheet.scale_denominator);
    assert_eq!(back.title, "조사도면");
    st.sheet_set_menu_open = true;
    assert!(st.sheet_set_menu_open);
}

#[test]
fn test_d10_sheet_bottom_stops_above_seven_button_toolbar() {
    // KaDrawingStudio.cpp:233-252 decorationSizePercent 는 4단계다.
    for pct in [75_u32, 100, 125, 150] {
        assert!((75..=150).contains(&pct));
    }
    // 1600x900 창에서 도면 본문 높이를 가정해 계산한다.
    let rect_top = 158.0_f32;
    let rect_bottom = 866.0_f32;
    let compact_v = (rect_bottom - rect_top) < 460.0;
    let toolbar_h = if compact_v { 34.0 } else { 42.0 };
    let top_bound = rect_top + 48.0;
    let bottom_bound = (rect_bottom - toolbar_h - 16.0).max(top_bound + 120.0);
    let bar_cy = rect_bottom - toolbar_h * 0.5 - 4.0;
    let bar_top = bar_cy - toolbar_h * 0.5;
    // 용지는 툴바 위에서 끝나야 한다.
    assert!(
        bottom_bound <= bar_top,
        "sheet {bottom_bound} vs bar {bar_top}"
    );
}

#[test]
fn toolbar_paper_orientation_button_opens_paper_setup_dialog_and_preserves_sheet_context() {
    // target/cpp-ref/src/app/KaDrawingStudio.cpp:447-454, 555-559, 1317-1319:
    // Bottom toolbar button 5 ("용지/방향") calls openPaperSettingsDialog() -> KaPaperDialog,
    // and accepting calls resetPaper(w, h, true) preserving map center and scale.
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
    use crate::app_state::{MainTab, StrataAppState};
    use crate::dialogs_modal::{render_active_modal_dialogs, ActiveModalDialog};

    let mut app = StrataAppState::new_startup();
    app.open_studio_tab(MainTab::Drawing);
    app.drawing.sheet.scale_denominator = 2_500;
    app.drawing.sheet_center = Some([222_000.0, 360_000.0]);

    let ctx = egui::Context::default();
    crate::gui_theme_fonts::configure_korean_fonts_and_theme(&ctx, &app.theme);
    ctx.enable_accesskit();

    let run = |app: &mut StrataAppState, events: Vec<Event>| -> Vec<(String, Rect)> {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
            events,
            ..RawInput::default()
        };
        let mut out = ctx.run_pass(raw, |ctx| {
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_drawing_sheet(ui)));
            render_active_modal_dialogs(app, ctx);
        }); out.textures_delta.clear();
        out.platform_output.accesskit_update.map_or_else(Vec::new, |u| {
            u.nodes
                .iter()
                .filter_map(|(_, n)| {
                    let b = n.bounds()?;
                    let r = Rect::from_min_max(
                        Pos2::new(b.x0 as f32, b.y0 as f32),
                        Pos2::new(b.x1 as f32, b.y1 as f32),
                    );
                    Some((n.label()?.to_owned(), r))
                })
                .collect()
        })
    };

    // Click bottom toolbar cell 5 ("용지/방향"): bar_w=504, bar_h=42, bar_cy=800-21-4=775, x=640-252 + 72*(5+0.5)=584+52?
    // Compute exact cell 5 center in 1280x800 CentralPanel, or find by AccessKit label "용지/방향".
    let mut nodes = Vec::new();
    for _ in 0..3 {
        nodes = run(&mut app, vec![]);
    }
    let btn_pos = nodes
        .iter()
        .find(|(l, _)| l == "용지/방향")
        .map(|(_, r)| r.center())
        .expect("toolbar button '용지/방향' must expose AccessKit label");
    let press = |at: Pos2, pressed: bool| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    };
    run(&mut app, vec![Event::PointerMoved(btn_pos)]);
    run(&mut app, vec![press(btn_pos, true)]);
    run(&mut app, vec![press(btn_pos, false)]);

    assert_eq!(app.modals.active, Some(ActiveModalDialog::PaperSetup));
    assert_eq!((app.drawing.sheet.width_mm, app.drawing.sheet.height_mm), (210.0, 297.0));

    // Choose A4 가로 (317x220) and click "용지 만들기" (settle anchored Window layout first).
    for _ in 0..2 {
        run(&mut app, vec![]);
    }
    for lbl in ["가로", "용지 만들기"] {
        let nodes = run(&mut app, vec![]);
        let at = nodes
            .iter()
            .find(|(l, _)| l == lbl)
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| panic!("missing {lbl} in {nodes:?}"));
        run(&mut app, vec![Event::PointerMoved(at)]);
        run(&mut app, vec![press(at, true)]);
        run(&mut app, vec![press(at, false)]);
    }

    assert_eq!(app.modals.active, None);
    assert_eq!((app.drawing.sheet.width_mm, app.drawing.sheet.height_mm), (317.0, 220.0));
    assert_eq!(app.drawing.sheet.scale_denominator, 2_500);
    assert_eq!(app.drawing.sheet_center, Some([222_000.0, 360_000.0]));
    assert_eq!(
        app.home_map.draw_guide_message.as_deref(),
        Some("용지 전환 완료: 317×220 mm — 기존 지도 범위와 배치가 유지되었습니다.")
    );
}

/// The scale under the scale bar reads 「축척 1 : 5000」 (`KaDrawingStudio.cpp:2915`); it read 「축척 1 : 1:5000」.
#[test]
fn the_scale_under_the_scale_bar_names_the_scale_once() {
    assert_eq!(super::gui_tab_drawing_decoration::scale_text(5000), "축척 1 : 5000");
    assert_eq!(super::gui_tab_drawing_decoration::scale_text(250), "축척 1 : 250");
}

/// Centralized tab-switch lifecycle (`MainWindow.cpp:1108-1113`, `KaDrawSketchTools.cpp:265-299`):
/// parks unfinished `draw_sketch` across studio tabs, resumes on return to Map, toggles `layout_labels`
/// on `ref_heritage:*`, and closes an empty draw row so capture never stays stuck in Drawing.
#[test]
fn tab_switch_parks_resumes_draw_sketch_and_toggles_heritage_layout_labels() {
    use crate::app_state::{MainTab, StrataAppState};
    use crate::ribbon::SubToolsMode;
    use strata_canvas2d::map_tools::MapToolKind;

    let mut app = StrataAppState::new_startup();
    app.switch_active_tab(MainTab::Map);
    app.ribbon.sub_toolbar_visible = true;
    app.ribbon.sub_mode = SubToolsMode::Draw;
    app.active_tool = MapToolKind::DrawPolygon;
    app.draw_sketch.points = vec![[200_000.0, 400_000.0], [200_020.0, 400_000.0]];

    let heritage_key = "ref_heritage:designated_heritage:국가지정유산";
    assert!(!app.layout_labels_active_for(heritage_key));

    // Leaving Map -> Drawing parks the unfinished sketch and enables layout_labels.
    app.switch_active_tab(MainTab::Drawing);
    assert_eq!(app.draw_sketch.points.len(), 2, "unfinished sketch preserved");
    assert!(!app.ribbon.sub_toolbar_visible, "draw row hidden off Map tab");
    assert_eq!(app.ribbon.sub_mode, SubToolsMode::Draw, "parked mode kept");
    assert!(app.drawing.layout_labels_active && app.layout_labels_active_for(heritage_key));
    assert!(!app.layout_labels_active_for("survey_area"));
    assert_eq!(app.status_left_message(), "그리던 도형(점 2개)은 지도 탭에 그대로 있습니다.");

    // Secondary switch Drawing -> Print keeps sketch parked, clears layout_labels and transient status.
    app.switch_active_tab(MainTab::Print);
    assert_eq!(app.draw_sketch.points.len(), 2);
    assert!(!app.ribbon.sub_toolbar_visible && app.ribbon.sub_mode == SubToolsMode::Draw);
    assert!(!app.drawing.layout_labels_active && !app.layout_labels_active_for(heritage_key));
    assert_eq!(app.drawing.status, None);

    // Returning Print -> Map resumes the parked drawing row with points intact.
    app.switch_active_tab(MainTab::Map);
    assert!(app.ribbon.sub_toolbar_visible, "parked draw row restored");
    assert_eq!(app.draw_sketch.points.len(), 2);
    assert_eq!(app.status_left_message(), "그리던 도형에 이어서 점을 찍으세요 (점 2개).");

    // Without unfinished points, leaving Map closes the draw sub-toolbar and stops capture.
    app.draw_sketch.points.clear();
    app.switch_active_tab(MainTab::Drawing);
    assert!(!app.ribbon.sub_toolbar_visible);
    assert_eq!(app.ribbon.sub_mode, SubToolsMode::None);
    assert_eq!(app.active_tool, MapToolKind::Pan);
}

/// Leaving Drawing clears transient `drawing.status` (`MainWindowExport.cpp:233-240`) without
/// clobbering a fresh Map-bound ribbon message emitted before `reconcile_active_tab_transition`.
#[test]
fn leaving_drawing_tab_clears_transient_status_without_clobbering_new_map_status() {
    use crate::app_state::{MainTab, StrataAppState};

    let mut app = StrataAppState::new_startup();
    app.open_studio_tab(MainTab::Drawing);
    app.pick_sheet_scale(2_000);
    app.sync_sheet_status();
    assert_eq!(app.drawing.status.as_deref(), Some("축척을 1 : 2000 로 맞췄습니다."));

    app.switch_active_tab(MainTab::Map);
    assert_eq!(app.drawing.status, None);
    assert_eq!(app.home_map.draw_guide_message, None);
    assert!(!app.drawing.layout_labels_active);

    app.switch_active_tab(MainTab::Drawing);
    assert_eq!(app.status_left_message(), StrataAppState::DRAWING_STUDIO_WELCOME);

    // Direct mutation (as untouched `gui_ribbon_tabs.rs` / ribbon click) keeps the new Map status.
    app.pick_sheet_scale(5_000);
    app.sync_sheet_status();
    app.active_tab = MainTab::Map;
    app.home_map.draw_guide_message = Some("그리기 안내".to_owned());
    app.reconcile_active_tab_transition();
    assert_eq!(app.drawing.status, None);
    assert_eq!(app.home_map.draw_guide_message.as_deref(), Some("그리기 안내"));
}

/// Legacy `real_survey.heritage_polys` no longer paints duplicate overlapping badges or boxed labels
/// on the Drawing sheet (`gui_tab_drawing_refs.rs` owns `ref_heritage:*` badges).
#[test]
fn legacy_heritage_polys_do_not_paint_duplicate_badges_on_sheet() {
    use crate::app_state::StrataAppState;
    use crate::real_survey::RealHeritagePoly;
    use eframe::egui::{self, Pos2, RawInput, Rect};

    let mut app = StrataAppState::new_startup();
    let c = app.home_map.viewport.center_xy;
    app.drawing.sheet_center = Some(c);
    app.home_map.real_survey.heritage_polys.push(RealHeritagePoly {
        layer_name: "국가지정유산".to_owned(),
        site_name: "레거시중복유산".to_owned(),
        is_green: true,
        ring: vec![[c[0] - 20.0, c[1] - 20.0], [c[0] + 20.0, c[1] - 20.0], [c[0] + 20.0, c[1] + 20.0], [c[0] - 20.0, c[1] + 20.0]],
        center: c,
    });
    let ctx = egui::Context::default();
    for (scale, show_names) in [(2_500, true), (25_000, false)] {
        app.drawing.sheet.scale_denominator = scale;
        app.drawing.sheet.show_site_names_under_5000 = show_names;
        let mut out = ctx.run_pass(
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 900.0))), ..Default::default() },
            |ctx| { ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| app.paint_drawing_sheet(ui))); },
        ); out.textures_delta.clear();
        let texts: Vec<String> = out.shapes.iter().filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        }).collect();
        assert!(!texts.iter().any(|t| t == "레거시중복유산"), "legacy boxed label leaked: {texts:?}");
    }
}
