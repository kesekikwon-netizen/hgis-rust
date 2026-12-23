//! Wave 1 Item #19 cross-review follow-up regression tests (P1-1, P2-1, P2-2, P2-3).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui::{self, Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use strata_net::address_search::LocationHit;

use crate::app_state::{MainTab, StrataAppState};
use crate::app_state_layer_menu::RenameLayer;
use crate::dialogs_modal::ActiveModalDialog;

fn key_ev(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

fn btn_ev(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

fn run_step(app: &mut StrataAppState, ctx: &egui::Context, time: &mut f64, size: [f32; 2], events: Vec<Event>) -> egui::FullOutput {
    *time += 0.05;
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(size[0], size[1]))),
        time: Some(*time),
        events,
        ..Default::default()
    };
    { let mut out = ctx.run_pass(raw, |ctx| {
        let _ = ctx.root_ui(|ui| app.render_workspace_egui(ui));
    }); out.textures_delta.clear(); out }
}

fn click_pos(app: &mut StrataAppState, ctx: &egui::Context, time: &mut f64, size: [f32; 2], pos: Pos2) -> egui::FullOutput {
    let _ = run_step(app, ctx, time, size, vec![Event::PointerMoved(pos), btn_ev(pos, true)]);
    let _ = run_step(app, ctx, time, size, vec![btn_ev(pos, false)]);
    run_step(app, ctx, time, size, vec![])
}

fn find_text_rect(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn walk(s: &Shape, needle: &str) -> Option<Rect> {
        match s {
            Shape::Text(t) if t.galley.text().contains(needle) => Some(Rect::from_min_size(t.pos, t.galley.size())),
            Shape::Vec(v) => v.iter().find_map(|x| walk(x, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|c| walk(&c.shape, needle))
}

/// P1-1: switching focus from TextEdit A (mid-IME preedit) to TextEdit B must clear stale
/// `composing` state so Enter in B confirms normally instead of deadlocking.
#[test]
fn ime_guard_clears_stale_composing_when_focus_moves_between_text_edits() {
    let ctx = egui::Context::default();
    let (id_a, id_b) = (egui::Id::unique("w1_ime_field_a"), egui::Id::unique("w1_ime_field_b"));
    let (mut buf_a, mut buf_b, mut time) = (String::new(), "값".to_owned(), 0.0);
    let mut frame = |events: Vec<Event>, focus_req: Option<egui::Id>| -> bool {
        time += 0.05;
        let mut confirmed = false;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(480.0, 240.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        ctx.run_pass(raw, |ctx| {
            crate::ime_guard::sync(ctx);
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
                let ra = ui.add(egui::TextEdit::singleline(&mut buf_a).id(id_a));
                crate::ime_guard::refocus_if_ime_blocked(ctx, &ra);
                let rb = ui.add(egui::TextEdit::singleline(&mut buf_b).id(id_b));
                crate::ime_guard::refocus_if_ime_blocked(ctx, &rb);
                if let Some(target) = focus_req {
                    ctx.memory_mut(|m| m.request_focus(target));
                }
                confirmed = crate::ime_guard::enter_confirmed(ctx);
            }));
        }).textures_delta.clear();
        confirmed
    };

    assert!(!frame(vec![], Some(id_a)));
    assert!(!frame(vec![], None));
    assert_eq!(ctx.memory(|m| m.focused()), Some(id_a));
    assert!(!frame(vec![Event::Ime(ImeEvent::Preedit { text: "한".to_owned(), active_range_chars: None })], None));
    assert!(crate::ime_guard::is_ime_blocking_enter(&ctx));

    assert!(!frame(vec![], Some(id_b)));
    assert_eq!(ctx.memory(|m| m.focused()), Some(id_b));
    assert!(
        frame(vec![key_ev(Key::Enter)], None),
        "Enter in field B must confirm after focus moved away from field A's unfinished preedit"
    );
}

/// P1-1: arriving `Event::Text` without `Event::Ime` must also clear stale `composing` state.
#[test]
fn ime_guard_clears_stale_composing_on_plain_text_without_ime() {
    let ctx = egui::Context::default();
    let id_a = egui::Id::unique("w1_ime_plain_text_field");
    let (mut buf, mut time) = (String::new(), 0.0);
    let mut frame = |events: Vec<Event>, focus: bool| -> bool {
        time += 0.05;
        let mut confirmed = false;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(480.0, 240.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        ctx.run_pass(raw, |ctx| {
            crate::ime_guard::sync(ctx);
            ctx.root_ui(|root_ui| egui::CentralPanel::default().show(root_ui, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut buf).id(id_a));
                crate::ime_guard::refocus_if_ime_blocked(ctx, &r);
                if focus {
                    r.request_focus();
                }
                confirmed = crate::ime_guard::enter_confirmed(ctx);
            }));
        }).textures_delta.clear();
        confirmed
    };

    assert!(!frame(vec![], true));
    assert!(!frame(vec![], false));
    assert!(!frame(vec![Event::Ime(ImeEvent::Preedit { text: "한".to_owned(), active_range_chars: None })], false));
    assert!(!frame(vec![Event::Text("a".to_owned())], false));
    assert!(
        frame(vec![key_ev(Key::Enter)], false),
        "Enter must confirm after plain Event::Text arrived without Event::Ime"
    );
}

/// P2-1: region search result/error modals must not consume Escape while a blocking
/// `ActiveModalDialog` or another overlay modal (e.g. `rename_layer`) is open.
#[test]
fn region_search_modals_defer_escape_to_blocking_and_overlay_modals() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.ribbon.app_bar.search_results_modal = vec![LocationHit {
        title: "경주시".to_owned(),
        detail: "경상북도".to_owned(),
        lon: 129.2247,
        lat: 35.8562,
        bbox: None,
        pnu: String::new(),
        ring_wgs84: Vec::new(),
    }];
    app.modals.active = Some(ActiveModalDialog::ExportSubmitPackage);
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let size = [1680.0, 960.0];

    let _ = run_step(&mut app, &ctx, &mut time, size, vec![]);
    let _ = run_step(&mut app, &ctx, &mut time, size, vec![key_ev(Key::Escape)]);
    assert_eq!(app.modals.active, None, "Escape must close ExportSubmitPackage first");
    assert!(
        !app.ribbon.app_bar.search_results_modal.is_empty(),
        "region search modal must not steal Escape from ExportSubmitPackage"
    );
    let _ = run_step(&mut app, &ctx, &mut time, size, vec![key_ev(Key::Escape)]);
    assert!(
        app.ribbon.app_bar.search_results_modal.is_empty(),
        "second Escape must close remaining region search modal"
    );

    app.ribbon.app_bar.search_results_modal.clear();
    app.ribbon.app_bar.search_error_modal = Some("검색 실패".to_owned());
    app.home_map.rename_layer = Some(RenameLayer {
        key: "feature_poly".to_owned(),
        text: "유구".to_owned(),
        keys_armed: false,
    });
    let _ = run_step(&mut app, &ctx, &mut time, size, vec![]);
    let _ = run_step(&mut app, &ctx, &mut time, size, vec![key_ev(Key::Escape)]);
    assert!(app.home_map.rename_layer.is_none(), "Escape must close rename_layer first");
    assert!(
        app.ribbon.app_bar.search_error_modal.is_some(),
        "search_error_modal must not steal Escape from rename_layer"
    );
}

/// P2-2: narrow-width compact ribbon search input must guard Enter during Korean IME commit.
#[test]
fn compact_ribbon_search_guards_enter_during_korean_ime_commit() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.accounts.vworld_key.clear();
    let ctx = egui::Context::default();
    crate::gui_theme_fonts::configure_korean_fonts_and_theme(&ctx, &app.theme);
    let (mut time, size) = (0.0, [640.0, 480.0]);

    let mut out = run_step(&mut app, &ctx, &mut time, size, vec![]);
    for _ in 0..2 {
        out = run_step(&mut app, &ctx, &mut time, size, vec![]);
    }
    let etc_pos = find_text_rect(&out.shapes, "기타").expect("compact 기타 menu button").center();
    out = click_pos(&mut app, &ctx, &mut time, size, etc_pos);
    let search_pos = find_text_rect(&out.shapes, "주소·지번 찾기").expect("compact search input").center();

    time += 1.0;
    let _ = click_pos(&mut app, &ctx, &mut time, size, search_pos);
    let _ = run_step(&mut app, &ctx, &mut time, size, vec![Event::Text("안동시 1-2번".to_owned())]);
    let _ = run_step(
        &mut app,
        &ctx,
        &mut time,
        size,
        vec![Event::Ime(ImeEvent::Preedit { text: "지".to_owned(), active_range_chars: None })],
    );
    let out_ime = run_step(
        &mut app,
        &ctx,
        &mut time,
        size,
        vec![Event::Ime(ImeEvent::Commit("지".to_owned())), key_ev(Key::Enter)],
    );
    assert!(
        app.ribbon.app_bar.search_error_modal.is_none(),
        "IME-commit Enter in compact ribbon search must not trigger search prematurely"
    );
    assert_eq!(
        app.ribbon.app_bar.query, "안동시 1-2번지",
        "last Korean syllable must be committed in compact search query"
    );
    assert!(
        find_text_rect(&out_ime.shapes, "지역").is_some(),
        "compact menu must stay open on IME-commit Enter"
    );

    let _ = run_step(&mut app, &ctx, &mut time, size, vec![key_ev(Key::Enter)]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while app.ribbon.app_bar.search_error_modal.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let _ = run_step(&mut app, &ctx, &mut time, size, vec![]);
    }
    assert!(
        app.ribbon.app_bar.search_error_modal.is_some(),
        "plain Enter after IME commit must submit compact ribbon search"
    );
}

/// P2-3: blocking modal must block pointer hover and drag on the background map opacity rail.
#[test]
fn blocking_modal_blocks_background_opacity_rail_hover_and_drag() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.modals.active = Some(ActiveModalDialog::NewSurvey);
    let ctx = egui::Context::default();
    crate::gui_theme_fonts::configure_korean_fonts_and_theme(&ctx, &app.theme);
    let (mut time, size) = (0.0, [1680.0, 960.0]);

    let mut out = run_step(&mut app, &ctx, &mut time, size, vec![]);
    for _ in 0..2 {
        out = run_step(&mut app, &ctx, &mut time, size, vec![]);
    }
    let rail_before = find_text_rect(&out.shapes, "투명도·밝기").expect("map opacity rail card");
    let start = rail_before.center();
    let end = start + egui::vec2(80.0, -60.0);

    let hover_out = run_step(&mut app, &ctx, &mut time, size, vec![Event::PointerMoved(start)]);
    assert_ne!(
        hover_out.platform_output.cursor_icon,
        egui::CursorIcon::Grab,
        "opacity rail hover must be blocked behind a blocking modal"
    );
    let _ = run_step(&mut app, &ctx, &mut time, size, vec![btn_ev(start, true)]);
    let _ = run_step(&mut app, &ctx, &mut time, size, vec![Event::PointerMoved(end)]);
    let _ = run_step(&mut app, &ctx, &mut time, size, vec![btn_ev(end, false)]);
    let after = run_step(&mut app, &ctx, &mut time, size, vec![]);
    let rail_after = find_text_rect(&after.shapes, "투명도·밝기").expect("opacity rail after drag");
    assert!(
        (rail_after.min - rail_before.min).length() < 1.0,
        "opacity rail moved behind blocking modal: before={rail_before:?} after={rail_after:?}"
    );
}
