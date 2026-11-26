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
