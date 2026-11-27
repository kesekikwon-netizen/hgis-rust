//! Coalescing and concurrency-limit tests for `sheet_numbers_async.rs` (single in-flight + queued_latest).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
use strata_refmap::heritage::{CODE_COLUMN, DATASETS, NAME_COLUMN, TABLE};
use strata_refmap::heritage_load::Loaded;

use super::*;
use crate::app_state::StrataAppState;
use crate::ref_vector::map::tests::{draw_survey_area, CENTRE};

fn copy_sites(dir: &Path, title: &str, sites: &[(&str, f64, f64, f64)]) -> Loaded {
    let file: PathBuf = dir.join(format!("{title}.gpkg"));
    let layout = TableLayout {
        table: TABLE,
        epsg: 5187,
        kind: ShapeKind::Polygons,
        columns: &[(NAME_COLUMN, ColumnKind::Text), (CODE_COLUMN, ColumnKind::Text)],
    };
    let rows: Vec<Row> = sites
        .iter()
        .map(|(name, east, north, side)| {
            let (x, y, half) = (CENTRE[0] + east, CENTRE[1] + north, side / 2.0);
            let ring = vec![
                [x - half, y - half],
                [x + half, y - half],
                [x + half, y + half],
                [x - half, y + half],
                [x - half, y - half],
            ];
            Row { shapes: Shapes::Polygons(vec![vec![ring]]), cells: vec![Cell::Text((*name).to_owned()), Cell::Null] }
        })
        .collect();
    write_new_table(&file, &layout, &mut rows.into_iter()).unwrap();
    Loaded { title: title.to_owned(), file, sites: sites.len() as u64, kind: ShapeKind::Polygons, named: true }
}

fn paper_with_blocks(blocks: Vec<[f64; 4]>) -> SheetPaper {
    let (scale, per_metre) = (5000.0, 1000.0 / 5000.0);
    SheetPaper {
        to_paper: strata_layout::badge_rings::ToPaper {
            scale: [per_metre, -per_metre],
            shift: [100.0 - CENTRE[0] * per_metre, 100.0 + CENTRE[1] * per_metre],
        },
        frame: [0.0, 0.0, 300.0, 200.0],
        blocks,
        scale,
        names: None,
    }
}

fn permit_gate() -> (std::sync::mpsc::Sender<()>, async_worker::TestGate) {
    let (tx, rx) = channel::<()>();
    let rx = Arc::new(Mutex::new(rx));
    let gate: async_worker::TestGate = Arc::new(move || {
        let _ = rx.lock().unwrap().recv();
    });
    (tx, gate)
}

#[test]
fn rapid_badge_requests_coalesce_to_single_in_flight_and_latest_result() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    draw_survey_area(&mut app, CENTRE, 5187);
    app.show_heritage_layers(
        &DATASETS[0],
        &[copy_sites(dir.path(), "국가지정유산", &[("가 동쪽", 350.0, 0.0, 40.0), ("나 서쪽", -350.0, 0.0, 40.0)])],
    );
    let ctx = egui::Context::default();
    let (permit, gate) = permit_gate();
    app.sheet_numbers.set_test_gate(Some(gate));

    let east_box = [CENTRE[0] + 100.0, CENTRE[1] - 200.0, CENTRE[0] + 600.0, CENTRE[1] + 200.0];
    let west_box = [CENTRE[0] - 600.0, CENTRE[1] - 200.0, CENTRE[0] - 100.0, CENTRE[1] + 200.0];

    let _ = app.sheet_heritage_badges_async(&ctx, east_box);
    assert_eq!(app.sheet_numbers.spawn_counts().0, 1);
    assert!(app.sheet_numbers.is_busy());

    // Rapid consecutive pan frames while worker #1 is in-flight must NOT spawn extra threads.
    for delta in [10.0, 20.0, 30.0] {
        let mid = [east_box[0] - delta, east_box[1], east_box[2] - delta, east_box[3]];
        let _ = app.sheet_heritage_badges_async(&ctx, mid);
    }
    let _ = app.sheet_heritage_badges_async(&ctx, west_box);
    assert_eq!(app.sheet_numbers.spawn_counts().0, 1, "must coalesce queued badge requests to 1 in-flight worker");
    assert!(app.sheet_numbers.is_busy(), "must remain busy while queued_latest is pending");

    // Release worker #1 -> must spawn exactly 1 follow-up worker for the latest (west_box) request.
    permit.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sheet_numbers.spawn_counts().0 < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        let _ = app.sheet_heritage_badges_async(&ctx, west_box);
    }
    assert_eq!(app.sheet_numbers.spawn_counts().0, 2, "must spawn exactly one follow-up worker for latest box");
    assert!(app.sheet_numbers.is_busy(), "must remain busy while follow-up worker is running");

    // Release worker #2 -> settles cleanly with the latest (west_box) badges.
    permit.send(()).unwrap();
    let mut badges = Arc::from([]);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sheet_numbers.is_busy() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        badges = app.sheet_heritage_badges_async(&ctx, west_box);
    }
    assert!(!app.sheet_numbers.is_busy());
    assert_eq!(app.sheet_numbers.spawn_counts().0, 2);
    let names: Vec<&str> = badges.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, vec!["나 서쪽"], "final result must match the latest queued sheet_box");
}

#[test]
fn rapid_placed_requests_coalesce_to_single_in_flight_and_latest_paper() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = StrataAppState::new_startup();
    draw_survey_area(&mut app, CENTRE, 5187);
    app.show_heritage_layers(&DATASETS[0], &[copy_sites(dir.path(), "국가지정유산", &[("가 고분", 0.0, 0.0, 40.0)])]);
    let ctx = egui::Context::default();
    let wide = [CENTRE[0] - 1000.0, CENTRE[1] - 1000.0, CENTRE[0] + 1000.0, CENTRE[1] + 1000.0];

    // Warm up badges synchronously via async loop before gating placement workers.
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sheet_heritage_badges_async(&ctx, wide).is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!app.sheet_numbers.is_busy());

    let (permit, gate) = permit_gate();
    app.sheet_numbers.set_test_gate(Some(gate));

    let p1 = paper_with_blocks(Vec::new());
    let card_over_centre = [90.0, 90.0, 110.0, 110.0];
    let p_latest = paper_with_blocks(vec![card_over_centre]);

    let _ = app.sheet_heritage_badges_placed_async(&ctx, wide, p1);
    assert_eq!(app.sheet_numbers.spawn_counts().1, 1);
    assert!(app.sheet_numbers.is_busy());

    for shift in [5.0, 10.0, 15.0] {
        let _ = app.sheet_heritage_badges_placed_async(&ctx, wide, paper_with_blocks(vec![[shift, shift, shift + 10.0, shift + 10.0]]));
    }
    let _ = app.sheet_heritage_badges_placed_async(&ctx, wide, p_latest.clone());
    assert_eq!(app.sheet_numbers.spawn_counts().1, 1, "must coalesce queued placement requests to 1 in-flight worker");
    assert!(app.sheet_numbers.is_busy());

    permit.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sheet_numbers.spawn_counts().1 < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        let _ = app.sheet_heritage_badges_placed_async(&ctx, wide, p_latest.clone());
    }
    assert_eq!(app.sheet_numbers.spawn_counts().1, 2);
    assert!(app.sheet_numbers.is_busy());

    permit.send(()).unwrap();
    let mut placed = Arc::from([]);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sheet_numbers.is_busy() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        placed = app.sheet_heritage_badges_placed_async(&ctx, wide, p_latest.clone());
    }
    assert!(!app.sheet_numbers.is_busy());
    assert_eq!(app.sheet_numbers.spawn_counts().1, 2);
    assert_eq!(placed.len(), 1);
    assert_ne!(placed[0].placed, CENTRE, "latest paper has legend card over CENTRE so badge must move off CENTRE");
}
