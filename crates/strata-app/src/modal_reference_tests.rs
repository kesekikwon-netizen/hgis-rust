//! Tests for honest real-data `ReferenceStatus` (`KaReferenceStatusDialog.cpp`, `ReferenceInventory.cpp`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::app_state::{MainTab, StrataAppState};
use crate::dialogs_modal::ActiveModalDialog;

fn painted_text(app: &mut StrataAppState) -> String {
    let ctx = eframe::egui::Context::default();
    let mut text = String::new();
    for _ in 0..3 {
        let input = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_pass(input, |ctx| {
            let mut open = true;
            crate::modal_reference::render_reference_status(app, ctx, &mut open);
        }); output.textures_delta.clear();
        text = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                eframe::egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    text
}

#[test]
fn reference_status_contains_no_hardcoded_dates_sizes_or_city_names() {
    let mut app = StrataAppState::new_startup();
    app.active_tab = MainTab::Map;
    app.modals.active = Some(ActiveModalDialog::ReferenceStatus);
    let text = painted_text(&mut app);

    for fake in [
        "2026-11-08 02:15",
        "2026-11-08 02:18",
        "2026-11-08 02:20",
        "2026-11-08 02:22",
        "4.8 MB",
        "12.4 MB",
        "6.2 MB",
        "9.1 MB",
        "(경주시)",
    ] {
        assert!(!text.contains(fake), "fake value leaked: {fake}\n{text}");
    }
    // No local files and no online layers loaded -> offline 0, online 0, missing 7.
    assert!(
        text.contains("현장 사용 가능 0개 · 인터넷 필요 0개 · 파일 없음 7개"),
        "expected honest zero counts when nothing is loaded:\n{text}"
    );
}

#[test]
fn reference_status_reads_real_file_metadata_and_topo_button_targets_import() {
    let dir = tempfile::tempdir().expect("temp");
    let survey = dir.path().join("survey.gpkg");
    std::fs::write(&survey, b"stub").expect("survey");
    let river = dir.path().join("수계도_VWorld.gpkg");
    let river_bytes = vec![0x42_u8; 2048];
    std::fs::write(&river, &river_bytes).expect("river");

    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(survey);
    let rows = crate::modal_reference_data::collect_reference_status_rows(&app);
    assert_eq!(rows.len(), 7);

    let topo = rows.iter().find(|r| r.kind == "수치지형도").expect("topo row");
    assert_eq!(
        topo.download_action,
        crate::modal_reference_data::ReferenceDownloadAction::Modal(ActiveModalDialog::TopographicImport),
        "topo row must target TopographicImport"
    );
    assert!(!topo.is_offline());

    let geo = rows.iter().find(|r| r.kind == "지질도").expect("geo row");
    assert_eq!(
        geo.download_action,
        crate::modal_reference_data::ReferenceDownloadAction::RefMap(&crate::ref_vector::map::GEOLOGY)
    );
    let soil = rows.iter().find(|r| r.kind == "토양도").expect("soil row");
    assert_eq!(
        soil.download_action,
        crate::modal_reference_data::ReferenceDownloadAction::RefMap(&crate::ref_vector::map::SOIL)
    );
    let hydro = rows.iter().find(|r| r.kind == "수계도").expect("hydro row");
    assert_eq!(
        hydro.download_action,
        crate::modal_reference_data::ReferenceDownloadAction::RefMap(&crate::ref_vector::map::RIVER)
    );
    assert!(hydro.is_offline(), "existing 수계도_VWorld.gpkg must be offline-ready");
    assert_eq!(hydro.size_text, "2.0 KB");
    assert_ne!(hydro.received_text, "받지 않음");
    assert_ne!(hydro.received_text, "파일 없음");
    assert!(hydro.received_text.len() >= 16, "expected YYYY-MM-DD HH:MM: {}", hydro.received_text);

    // Absent rows must report honest placeholders.
    let cad = rows.iter().find(|r| r.kind == "지적도").expect("cad row");
    assert!(!cad.is_offline());
    assert_eq!(cad.size_text, "—");
    assert_eq!(cad.received_text, "받지 않음");
}

#[test]
fn reference_status_finds_real_subdirectories_and_caches_between_frames() {
    let dir = tempfile::tempdir().expect("temp");
    let survey = dir.path().join("survey.gpkg");
    std::fs::write(&survey, b"stub").expect("survey");

    let cad_dir = dir.path().join("지적도").join("표시");
    std::fs::create_dir_all(&cad_dir).expect("cad dir");
    std::fs::write(cad_dir.join("abc.gpkg"), vec![0_u8; 1024]).expect("cad gpkg");

    let topo_dir = dir.path().join("지형도").join("합침");
    std::fs::create_dir_all(&topo_dir).expect("topo dir");
    std::fs::write(topo_dir.join("수치지형도-합침-100.gpkg"), vec![0_u8; 3072]).expect("topo gpkg");

    let mut app = StrataAppState::new_startup();
    app.survey_path = Some(survey);
    let rows = crate::modal_reference_data::collect_reference_status_rows(&app);

    let cad = rows.iter().find(|r| r.kind == "지적도").expect("cad");
    assert!(cad.is_offline(), "지적도/표시/*.gpkg must be detected");
    assert_eq!(cad.size_text, "1.0 KB");

    let topo = rows.iter().find(|r| r.kind == "수치지형도").expect("topo");
    assert!(topo.is_offline(), "지형도/합침/*.gpkg must be detected");
    assert_eq!(topo.size_text, "3.0 KB");

    // Repeated frames must reuse cached rows without re-scanning filesystem.
    super::CACHE.with(|c| *c.borrow_mut() = None);
    super::COLLECT_COUNT.with(|c| *c.borrow_mut() = 0);
    let _ = painted_text(&mut app);
    let count = super::COLLECT_COUNT.with(|c| *c.borrow());
    assert_eq!(count, 1, "3 frames with unchanged survey must collect only once");

    // Force refresh increments collect count.
    let _ = super::get_or_collect(&app, true);
    let count2 = super::COLLECT_COUNT.with(|c| *c.borrow());
    assert_eq!(count2, 2);
}

fn find_row_download_btn(shapes: &[eframe::egui::epaint::ClippedShape], kind_label: &str) -> eframe::egui::Pos2 {
    let mut texts = Vec::new();
    for cs in shapes {
        if let eframe::egui::Shape::Text(t) = &cs.shape {
            let rect = eframe::egui::Rect::from_min_size(t.pos, t.galley.size());
            texts.push((t.galley.text().to_owned(), rect.center()));
        }
    }
    let row_y = texts
        .iter()
        .find(|(t, _)| t == kind_label)
        .unwrap_or_else(|| panic!("row kind {kind_label:?} missing in {texts:?}"))
        .1
        .y;
    texts
        .iter()
        .find(|(t, p)| t == "받기" && (p.y - row_y).abs() < 12.0)
        .unwrap_or_else(|| panic!("받기 button on {kind_label:?} row missing"))
        .1
}

fn click_reference_download(app: &mut StrataAppState, kind_label: &str) {
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
    let ctx = egui::Context::default();
    let frame = |events: Vec<Event>| RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        events,
        ..Default::default()
    };
    let mut shapes = Vec::new();
    for _ in 0..3 {
        let mut out = ctx.run_pass(frame(vec![]), |ctx| {
            crate::dialogs_modal::render_active_modal_dialogs(app, ctx);
        }); out.textures_delta.clear();
        shapes = out.shapes;
    }
    let pos = find_row_download_btn(&shapes, kind_label);
    ctx.run_pass(frame(vec![Event::PointerMoved(pos)]), |ctx| {
        crate::dialogs_modal::render_active_modal_dialogs(app, ctx);
    }).textures_delta.clear();
    ctx.run_pass(
        frame(vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]),
        |ctx| crate::dialogs_modal::render_active_modal_dialogs(app, ctx),
    ).textures_delta.clear();
    ctx.run_pass(
        frame(vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]),
        |ctx| crate::dialogs_modal::render_active_modal_dialogs(app, ctx),
    ).textures_delta.clear();
}

#[test]
fn reference_status_download_button_triggers_real_ref_map_and_preserves_account_redirect() {
    // 1) 지질도 without an open survey: closes ReferenceStatus, switches to Map, invokes press_reference_map(&GEOLOGY).
    let mut app = StrataAppState::new_startup();
    app.modals.active = Some(ActiveModalDialog::ReferenceStatus);
    click_reference_download(&mut app, "지질도");
    assert_eq!(app.modals.active, None, "ReferenceStatus must close on 지질도 받기");
    assert_eq!(app.active_tab, MainTab::Map);
    assert_eq!(
        app.home_map.draw_guide_message.as_deref(),
        Some(crate::ref_vector::map::GEOLOGY.needs_survey)
    );

    // 2) 수계도 with an open survey + survey_area but no VWorld key: closes ReferenceStatus and preserves
    //    AccountSettings redirect from press_reference_map(&RIVER) without clobbering app.modals.active.
    let dir = tempfile::tempdir().expect("temp");
    let survey = dir.path().join("river_ref.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&survey, strata_types::crs::WorkCrs::Epsg5187)
        .expect("new survey");
    let mut app2 = StrataAppState::new_startup();
    assert!(app2.open_survey_gpkg(&survey));
    let area = app2.survey_tables.iter_mut().find(|t| t.table == "survey_area").expect("survey_area");
    area.layer.features.push(strata_storage::edit_buffer::FeatureRecord {
        fid: 1,
        wkt_geom: "POLYGON ((220000 460000, 220100 460000, 220100 460100, 220000 460100, 220000 460000))".to_owned(),
        attributes: std::collections::BTreeMap::new(),
    });
    app2.ref_maps.set_key(String::new);
    app2.modals.active = Some(ActiveModalDialog::ReferenceStatus);
    click_reference_download(&mut app2, "수계도");
    assert_eq!(
        app2.modals.active,
        Some(ActiveModalDialog::AccountSettings),
        "RIVER without VWorld key must keep AccountSettings open after closing ReferenceStatus"
    );
}

#[test]
fn reference_status_download_never_toggles_existing_layer_off_and_fetches_when_online_only() {
    use crate::ref_vector::map::{GEOLOGY, RIVER};
    let dir = tempfile::tempdir().expect("temp");
    let survey = dir.path().join("existing_ref.gpkg");
    strata_storage::gpkg::GpkgRepository::create_new_survey(&survey, strata_types::crs::WorkCrs::Epsg5187)
        .expect("new survey");
    let geo_file = dir.path().join("지질도_KIGAM.gpkg");
    std::fs::write(&geo_file, b"stub").expect("geo file");

    let mut app = StrataAppState::new_startup();
    assert!(app.open_survey_gpkg(&survey));
    let area = app.survey_tables.iter_mut().find(|t| t.table == "survey_area").expect("survey_area");
    area.layer.features.push(strata_storage::edit_buffer::FeatureRecord {
        fid: 1,
        wkt_geom: "POLYGON ((220000 460000, 220100 460000, 220100 460100, 220000 460100, 220000 460000))".to_owned(),
        attributes: std::collections::BTreeMap::new(),
    });
    // 1) Offline local geology layer already loaded & visible: 「받기」 must keep it visible (never toggle OFF).
    app.show_reference_vector_layer(GEOLOGY.key, GEOLOGY.title, app.load_spec(&GEOLOGY, geo_file));
    assert!(app.home_map.real_survey.is_layer_visible(GEOLOGY.title));
    app.modals.active = Some(ActiveModalDialog::ReferenceStatus);
    click_reference_download(&mut app, "지질도");
    assert!(
        app.home_map.real_survey.is_layer_visible(GEOLOGY.title),
        "clicking 받기 on an already-loaded local geology layer must NEVER toggle it OFF"
    );
    assert_eq!(app.modals.active, None);
    // And when hidden, clicking 「받기」 turns the local geology layer back ON.
    app.home_map.real_survey.layer_visible.insert(GEOLOGY.title.to_owned(), false);
    app.modals.active = Some(ActiveModalDialog::ReferenceStatus);
    click_reference_download(&mut app, "지질도");
    assert!(app.home_map.real_survey.is_layer_visible(GEOLOGY.title));
    assert_eq!(app.modals.active, None);

    // 2) Online-only river legend row (no local file on disk) with no VWorld key: 「받기」 must
    //    NOT toggle it OFF, and must proceed to fetch / AccountSettings redirect.
    let missing_river = dir.path().join("missing_river.gpkg");
    app.show_reference_vector_layer(RIVER.key, RIVER.title, app.load_spec(&RIVER, missing_river));
    app.ref_maps.set_key(String::new);
    app.modals.active = Some(ActiveModalDialog::ReferenceStatus);
    click_reference_download(&mut app, "수계도");
    assert!(
        app.home_map.real_survey.is_layer_visible(RIVER.title),
        "clicking 받기 on an online-only river row must NOT toggle it OFF"
    );
    assert_eq!(
        app.modals.active,
        Some(ActiveModalDialog::AccountSettings),
        "online-only river row without VWorld key must proceed to AccountSettings redirect"
    );
}
