//! Multi-city boundary heritage fetch and incomplete reuse recovery
//! (`target/cpp-ref/src/app/KaHeritageBrowserPlan.cpp:13-96`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use eframe::egui;
use strata_engine::ShapeKind;
use strata_net::heritage_auto::HeritageEvent;
use strata_net::heritage_region::HeritageRegion;
use strata_refmap::heritage::DATASETS;
use strata_refmap::heritage_load::{DatasetLoad, Loaded};

use crate::download_jobs::DownloadJobState;
use crate::heritage_run::download::{Group, Kind, Reply};
use crate::heritage_run::lifecycle_tests::ready;
use crate::heritage_run::KEY_PREFIX;

fn region(sido: &str, city: &str) -> HeritageRegion {
    HeritageRegion {
        sido: sido.to_owned(),
        city: city.to_owned(),
    }
}

/// Fetching 4 boundary cities runs sequentially on one gauge job, labels each city's
/// layer titles (` · <시군>`), and NEVER wipes earlier cities' layers when advancing.
#[test]
fn multi_city_plan_fetches_all_four_cities_without_clearing_prior_layers() {
    let (mut app, _dir) = ready();
    let targets = vec![
        region("부산광역시", "강서구"),
        region("경상남도", "김해시"),
        region("부산광역시", "사하구"),
        region("부산광역시", "북구"),
    ];
    crate::heritage_run_start::start_heritage_plan(&mut app, targets, false);
    assert_eq!(app.download_jobs.len(), 1);

    let cities = ["강서구", "김해시", "사하구", "북구"];
    for (idx, city) in cities.iter().enumerate() {
        assert!(app.heritage_run_requested, "city {city} requests browser run");
        app.heritage_run_requested = false;
        let dl = app.heritage.download.as_ref().expect("active download");
        assert_eq!(dl.context.city, *city);
        assert_eq!(dl.context.region_label, *city, "multi-city plan labels layer titles");

        // Publish one layer for kind 0 and mark remaining 5 kinds absent.
        let group = Group {
            job: dl.job.id(),
            dataset: &DATASETS[0],
            files: vec![format!("{city}.zip").into()],
        };
        app.heritage.download.as_mut().unwrap().kinds[0] = Kind::Publishing(group.clone());
        for dataset in &DATASETS[1..] {
            app.take_heritage_event(HeritageEvent::KindAbsent { kind: dataset.name });
        }
        app.take_heritage_event(HeritageEvent::Done);
        let load = DatasetLoad {
            layers: vec![Loaded {
                title: format!("국가지정유산 · {city}"),
                file: format!("{city}.gpkg").into(),
                sites: 3,
                kind: ShapeKind::Polygons,
                named: false,
            }],
            messages: vec![],
            empty_in_scope: false,
        };
        app.take_heritage_import(Reply::Published(group, Ok(load)));
        app.drive_heritage_download(&egui::Context::default());
        app.download_jobs.tick(1.0);

        let count = app
            .left_layers
            .entries
            .iter()
            .filter(|e| e.layer_key.starts_with(KEY_PREFIX))
            .count();
        assert_eq!(count, idx + 1, "earlier cities must stay on the map after {city}");
        let state = app.download_jobs.jobs()[0].state.clone();
        if idx + 1 < cities.len() {
            assert!(
                matches!(state, DownloadJobState::Running { .. }),
                "gauge stays running until final city: {state:?}"
            );
        } else {
            assert!(
                matches!(state, DownloadJobState::Done { .. }),
                "gauge finishes on final city: {state:?}"
            );
        }
    }
    assert_eq!(app.download_jobs.len(), 1, "single bottom gauge job for the whole plan");
}

/// When 「최근 받은 자료 다시 쓰기」 runs on a partial cache (only 2 of 6 kinds cached)
/// and an intranet account is configured, the 2 cached kinds load and ONLY the 4 missing
/// kinds are requested from the intranet (`KaHeritageBrowserPlan.cpp:66-96`).
#[test]
fn partial_cache_reuse_fetches_only_missing_kinds_from_intranet() {
    let (mut app, _dir) = ready();
    let targets = vec![region("부산광역시", "강서구")];
    crate::heritage_run_start::start_heritage_plan(&mut app, targets, true);
    // Nothing is cached in the fresh tempdir, so reuse-with-account falls back to fetching
    // all 6 kinds from the intranet instead of stopping with NOTHING_RECEIVED.
    assert!(app.heritage_run_requested, "empty cache with account starts intranet fetch");
    let dl = app.heritage.download.as_ref().expect("download started");
    assert!(dl.skip_kinds.is_empty());

    // Now test the partial-reuse transition directly via Step::End { missing }.
    app.drop_heritage_run();
    let (_, job) = app.download_jobs.add_job(
        "주변유적",
        DownloadJobState::Running {
            fraction: Some(0.5),
            stage: None,
        },
        1.0,
    );
    app.heritage.plan = Some(crate::heritage_run::plan::HeritagePlan {
        targets: vec![region("부산광역시", "강서구")],
        active_index: 0,
        reuse_recent: true,
        job: job.clone(),
        multi: false,
        survey: app.survey_path.clone().unwrap_or_default(),
        work_epsg: app.work_crs.epsg_code(),
    });
    let finished = app.take_heritage_step(
        &job,
        crate::heritage_run::Step::End {
            missing: vec!["매장유산유존지역", "발굴조사구역"],
        },
    );
    assert!(finished, "reuse worker ends");
    assert!(
        app.heritage_run_requested,
        "missing kinds trigger intranet fetch"
    );
    let dl = app
        .heritage
        .download
        .as_ref()
        .expect("download started for missing kinds");
    assert_eq!(
        dl.skip_kinds,
        vec![
            "지정유산".to_owned(),
            "현상변경허용기준".to_owned(),
            "문화유적분포지도".to_owned(),
            "지표조사구역".to_owned(),
        ]
    );
    // The 4 cached kinds are already marked Imported; only the 2 missing kinds are Pending.
    assert_eq!(
        dl.kinds.iter().filter(|k| **k == Kind::Pending).count(),
        2
    );
}

/// Regression for diff-review P0/P1 findings:
/// 1. When City 1 finishes reuse via `drive_heritage_no_window` and spawns City 2, City 2's
///    receiver is NOT overwritten with `None`.
/// 2. Cancelling or toggling `work_crs` during reuse clears `heritage.plan` so `is_busy()` resets.
#[test]
fn reuse_plan_preserves_followup_worker_and_clears_plan_on_cancel_or_crs_change() {
    let (mut app, _dir) = ready();
    let (id, job) = app.download_jobs.add_job(
        "주변유적",
        DownloadJobState::Running {
            fraction: Some(0.0),
            stage: None,
        },
        0.0,
    );
    // City 1 ends with empty missing -> triggers City 2 intranet fetch (no cache) without clobbering.
    let (send, steps) = std::sync::mpsc::channel();
    send.send(crate::heritage_run::Step::End { missing: vec![] })
        .unwrap();
    app.heritage.running = Some((steps, job.clone()));
    app.heritage.plan = Some(crate::heritage_run::plan::HeritagePlan {
        targets: vec![region("부산광역시", "강서구"), region("경상남도", "김해시")],
        active_index: 0,
        reuse_recent: true,
        job: job.clone(),
        multi: true,
        survey: app.survey_path.clone().unwrap_or_default(),
        work_epsg: app.work_crs.epsg_code(),
    });
    app.drive_heritage_no_window(&egui::Context::default(), 1.0);
    assert_eq!(app.heritage.plan.as_ref().unwrap().active_index, 1);
    assert!(app.heritage_run_requested, "follow-up city started cleanly");

    // Cancelling during an active reuse worker clears `heritage.plan` and unlocks `is_busy()`.
    app.drop_heritage_run();
    let (_send2, steps2) = std::sync::mpsc::channel();
    app.heritage.running = Some((steps2, job.clone()));
    app.heritage.plan = Some(crate::heritage_run::plan::HeritagePlan {
        targets: vec![region("부산광역시", "강서구")],
        active_index: 0,
        reuse_recent: true,
        job: job.clone(),
        multi: false,
        survey: app.survey_path.clone().unwrap_or_default(),
        work_epsg: app.work_crs.epsg_code(),
    });
    app.download_jobs.request_cancel(id);
    app.drive_heritage_no_window(&egui::Context::default(), 2.0);
    assert!(!app.heritage.is_busy(), "cancel during reuse must clear plan");

    // Changing work_crs during reuse cancels the plan and unlocks `is_busy()`.
    let (_, job3) = app.download_jobs.add_job(
        "주변유적",
        DownloadJobState::Running {
            fraction: Some(0.0),
            stage: None,
        },
        3.0,
    );
    let (_send3, steps3) = std::sync::mpsc::channel();
    app.heritage.running = Some((steps3, job3.clone()));
    app.heritage.plan = Some(crate::heritage_run::plan::HeritagePlan {
        targets: vec![region("부산광역시", "강서구")],
        active_index: 0,
        reuse_recent: true,
        job: job3,
        multi: false,
        survey: app.survey_path.clone().unwrap_or_default(),
        work_epsg: app.work_crs.epsg_code(),
    });
    app.work_crs = strata_types::crs::WorkCrs::Epsg5186;
    app.drive_heritage_no_window(&egui::Context::default(), 4.0);
    assert!(!app.heritage.is_busy(), "CRS change during reuse must cancel plan");
}
