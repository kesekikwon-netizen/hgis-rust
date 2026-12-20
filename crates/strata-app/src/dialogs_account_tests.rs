//! Account INI error reporting, in-memory sync, PendingPortalRetry, and portal warn_field tests
//! (D1-B07 / D1-B10 / D1-C05).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// D1-B07: `save_all_to_disk` must not swallow VWorld/HistoryGis INI write failures with `let _ =`.
#[test]
fn save_all_to_disk_reports_vworld_ini_write_failure() {
    let dir = tempfile::tempdir().unwrap();
    // Create a directory where `ka-hgis-vworld.ini` file would be written so `fs::write` fails.
    std::fs::create_dir_all(dir.path().join("ka-hgis-vworld.ini")).unwrap();
    let mut st = AccountDialogState::probe_local_accounts(dir.path());
    st.vworld_key = "TEST-VWORLD-KEY".to_owned();
    let res = st.save_all_to_disk();
    assert!(
        res.is_err(),
        "INI write failure must be returned as Err instead of swallowed"
    );
}

/// D1-C05: heritage download stop must surface an explicit `warn_field` notice to the user.
#[test]
fn heritage_stopped_event_sets_warn_field_notice() {
    let (mut app, _dir) = crate::heritage_run::lifecycle_tests::ready();
    crate::heritage_run_start::start_heritage_fetch(&mut app);
    app.take_heritage_event(strata_net::heritage_auto::HeritageEvent::Stopped(
        "서버 점검 중입니다.".to_owned(),
    ));
    assert!(
        app.field_error.is_some(),
        "heritage failure must trigger warn_field"
    );
}

/// D1-B07 + D1-B10: saving accounts syncs in-memory API keys immediately and automatically
/// resumes a pending portal retry (e.g., cadastral paused for missing account).
#[test]
fn save_accounts_and_sync_updates_memory_keys_and_resumes_pending_cadastral() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use strata_refmap::cadastral::Ready;

    let dir = tempfile::tempdir().unwrap();
    let survey = dir.path().join("현장.gpkg");
    std::fs::write(&survey, b"x").unwrap();

    let mut app = crate::app_state::StrataAppState::new_startup();
    app.accounts = AccountDialogState::probe_local_accounts(dir.path());
    app.survey_path = Some(survey);
    crate::ref_vector::map::tests::draw_survey_area(
        &mut app,
        crate::ref_vector::map::tests::CENTRE,
        5187,
    );

    static HAS_ACCT: AtomicBool = AtomicBool::new(false);
    HAS_ACCT.store(false, Ordering::SeqCst);

    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    app.cadastral = crate::ref_vector::cadastral::CadastralJobs::for_test(Arc::new(
        move |wanted, _, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            let file = wanted.directory.join("표시").join("made.gpkg");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, b"table").unwrap();
            Ok(Ready { file, parcels: 1, reused: false })
        },
    ));
    app.cadastral.set_account(|| {
        if HAS_ACCT.load(Ordering::SeqCst) {
            ("user".to_owned(), "pw".to_owned())
        } else {
            (String::new(), String::new())
        }
    });

    // Press without account -> opens AccountSettings and arms PendingPortalRetry::Cadastral.
    app.press_cadastral();
    assert_eq!(app.accounts.pending_portal_retry, Some(PendingPortalRetry::Cadastral));
    assert_eq!(runs.load(Ordering::SeqCst), 0);

    // Save keys + account -> syncs history_gis_key in memory and resumes cadastral automatically.
    HAS_ACCT.store(true, Ordering::SeqCst);
    app.accounts.vworld_key = "  TEST-VW-KEY  ".to_owned();
    app.accounts.history_gis_key = "  TEST-HGIS-KEY  ".to_owned();
    app.accounts.cadastral_creds = Credentials::new("user", "pw");
    app.save_accounts_and_sync().unwrap();

    assert_eq!(app.accounts.vworld_key, "TEST-VW-KEY");
    assert_eq!(app.history_gis_key, "TEST-HGIS-KEY");
    assert_eq!(app.accounts.pending_portal_retry, None);
    assert!(app.cadastral.is_busy(), "cadastral press must be re-queued automatically");

    let ctx = eframe::egui::Context::default();
    app.drive_cadastral(&ctx, 1.0);
    app.drive_cadastral(&ctx, 1.1);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

/// D1-C05: cadastral and reference map failures surface explicit `warn_field` notices once.
#[test]
fn cadastral_and_ref_map_failures_surface_warn_field() {
    use std::sync::Arc;
    use strata_refmap::cadastral::portal::{PortalStop, Why};

    let dir = tempfile::tempdir().unwrap();
    let survey = dir.path().join("현장.gpkg");
    std::fs::write(&survey, b"x").unwrap();
    let mut app = crate::app_state::StrataAppState::new_startup();
    app.survey_path = Some(survey);
    crate::ref_vector::map::tests::draw_survey_area(
        &mut app,
        crate::ref_vector::map::tests::CENTRE,
        5187,
    );
    app.cadastral = crate::ref_vector::cadastral::CadastralJobs::for_test(Arc::new(|_, _, _| {
        Err(PortalStop::Failed { why: Why::Site, words: "서버 오류".to_owned() })
    }));
    app.press_cadastral();
    let ctx = eframe::egui::Context::default();
    app.drive_cadastral(&ctx, 1.0);
    app.drive_cadastral(&ctx, 1.1);
    assert!(app.field_error.is_some(), "cadastral failure must show warn_field");

    app.field_error = None;
    app.ref_maps = crate::ref_vector::map::run::RefMapJobs::for_test(
        Arc::new(|_, _| Ok(b"<ServiceExceptionReport>err</ServiceExceptionReport>".to_vec())),
        || true,
    );
    app.press_reference_map(&crate::ref_vector::map::GEOLOGY);
    app.drive_reference_maps(&ctx, 2.0);
    assert!(app.field_error.is_some(), "ref_map failure must show warn_field");
}

/// Goldfish finding #1: saving with empty credentials must close AccountSettings cleanly
/// without re-arming or looping `pending_portal_retry`.
#[test]
fn saving_empty_credentials_closes_modal_without_rearming_retry() {
    let dir = tempfile::tempdir().unwrap();
    let survey = dir.path().join("현장.gpkg");
    std::fs::write(&survey, b"x").unwrap();
    let mut app = crate::app_state::StrataAppState::new_startup();
    app.accounts = AccountDialogState::probe_local_accounts(dir.path());
    app.survey_path = Some(survey);
    app.accounts.vworld_key.clear();
    app.accounts.cadastral_creds = Credentials::default();
    app.accounts.pending_portal_retry = Some(PendingPortalRetry::Cadastral);
    app.modals.active = Some(crate::dialogs_modal::ActiveModalDialog::AccountSettings);

    app.save_accounts_and_sync().unwrap();
    assert_eq!(app.modals.active, None);
    assert_eq!(app.accounts.pending_portal_retry, None);
}

/// P1-1(c): with VWorld key configured and cadastral credentials empty, saving must close
/// AccountSettings cleanly without triggering a reopen loop.
#[test]
fn p1_1_cadastral_partial_credentials_do_not_reopen_modal() {
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let survey = dir.path().join("현장.gpkg");
    std::fs::write(&survey, b"x").unwrap();
    let mut app = crate::app_state::StrataAppState::new_startup();
    app.accounts = AccountDialogState::probe_local_accounts(dir.path());
    app.survey_path = Some(survey);
    crate::ref_vector::map::tests::draw_survey_area(
        &mut app,
        crate::ref_vector::map::tests::CENTRE,
        5187,
    );
    app.cadastral = crate::ref_vector::cadastral::CadastralJobs::for_test(Arc::new(|_, _, _| {
        panic!("cadastral worker must not run without site account")
    }));
    app.cadastral.set_key(|| "VW-KEY-ONLY".to_owned());
    app.cadastral.set_account(|| (String::new(), String::new()));

    app.press_cadastral();
    assert_eq!(app.accounts.pending_portal_retry, Some(PendingPortalRetry::Cadastral));
    assert_eq!(app.modals.active, Some(crate::dialogs_modal::ActiveModalDialog::AccountSettings));

    app.accounts.vworld_key = "VW-KEY-ONLY".to_owned();
    app.accounts.cadastral_creds = Credentials::default();
    app.save_accounts_and_sync().unwrap();

    assert_eq!(app.modals.active, None, "modal must stay closed when cadastral creds remain empty");
    assert_eq!(app.accounts.pending_portal_retry, None);
    assert!(!app.cadastral.is_busy());
}

/// P1-1(a): Escape inside AccountSettings and non-AccountSettings frames clear `pending_portal_retry`.
#[test]
fn p1_1_esc_in_account_settings_and_modal_close_clear_pending_retry() {
    use eframe::egui::{self, Event, Key, Modifiers, Pos2, RawInput, Rect};

    let mut app = crate::app_state::StrataAppState::new_startup();
    app.modals.active = Some(crate::dialogs_modal::ActiveModalDialog::AccountSettings);
    app.accounts.pending_portal_retry = Some(PendingPortalRetry::Cadastral);

    let ctx = egui::Context::default();
    let esc = Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        events: vec![esc],
        ..RawInput::default()
    };
    ctx.run_pass(raw, |ctx| {
        crate::dialogs_modal::render_active_modal_dialogs(&mut app, ctx);
    }).textures_delta.clear();
    assert_eq!(app.modals.active, None, "Escape must close AccountSettings");
    assert_eq!(app.accounts.pending_portal_retry, None, "Escape must clear pending_portal_retry");

    // Invariant guard: if AccountSettings is closed externally, per-frame polling clears stale retry.
    app.modals.active = None;
    app.accounts.pending_portal_retry = Some(PendingPortalRetry::NgiiSheets);
    app.drive_topographic_post(&ctx);
    assert_eq!(app.accounts.pending_portal_retry, None);
}

/// P1-1(b): `drop_topographic_post` clears NGII pending retries on survey switch.
#[test]
fn p1_1_drop_topographic_post_clears_ngii_pending_retries() {
    let mut app = crate::app_state::StrataAppState::new_startup();
    for retry in [PendingPortalRetry::NgiiSheets, PendingPortalRetry::NgiiDem] {
        app.accounts.pending_portal_retry = Some(retry);
        app.drop_topographic_post();
        assert_eq!(app.accounts.pending_portal_retry, None, "survey switch must clear {retry:?}");
    }
}

/// P2-3: `probe_local_accounts` reports both INI load errors without suppressing the second,
/// and saving trims site usernames before persisting.
#[test]
fn p2_3_probe_reports_both_ini_errors_and_save_trims_usernames() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("ka-hgis-vworld.ini"), b"\xFF\xFE\x00").unwrap();
    let st = AccountDialogState::probe_local_accounts(dir.path());
    let err = st.validation_error.as_deref().unwrap_or_default();
    assert!(err.contains("VWorld API 키"), "missing vworld error: {err}");
    assert!(err.contains("역사지리정보DB 키"), "second INI error must not be suppressed: {err}");

    let dir2 = tempfile::tempdir().unwrap();
    let mut st2 = AccountDialogState::probe_local_accounts(dir2.path());
    st2.cadastral_creds = Credentials::new("  alice_user  ", "pw-123");
    st2.ngii_creds = Credentials::new("  ngii_user\t", "pw-456");
    st2.heritage_creds = Credentials::new(" heritage_user ", "pw-789");
    st2.save_all_to_disk().unwrap();
    assert_eq!(st2.cadastral_creds.username, "alice_user");
    assert_eq!(st2.ngii_creds.username, "ngii_user");
    assert_eq!(st2.heritage_creds.username, "heritage_user");
    let reloaded = AccountSettings::read_from_dir(dir2.path(), AccountKind::VworldCadastral);
    assert_eq!(reloaded.username, "alice_user");
    let redacted = st2.redact_error("err alice_user pw-123 ngii_user pw-456 heritage_user pw-789");
    for leaked in ["alice_user", "pw-123", "ngii_user", "pw-456", "heritage_user", "pw-789"] {
        assert!(!redacted.contains(leaked), "redact_error leaked {leaked}: {redacted}");
    }
}
