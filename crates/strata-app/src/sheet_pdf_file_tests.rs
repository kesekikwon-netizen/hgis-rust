//! Draft commit cancellation and concurrent same-target temp-file isolation tests
//! (`KaDrawingPdfProgress.cpp:60-84`, `KaPrintDialog.cpp:608-610`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;

use super::{put_pdf_with_hook, CANCELLED};

fn part_files(dir: &std::path::Path) -> Vec<std::ffi::OsString> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name())
        .filter(|n| n.to_string_lossy().ends_with(".part"))
        .collect()
}

/// P2-2(b): cancel after the draft file is written and synced, before commit rename, deletes the
/// draft and keeps an existing target file untouched (and leaves no fresh target).
#[test]
fn cancel_after_temp_file_written_before_commit_deletes_draft_and_keeps_target() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("도면.pdf");
    std::fs::write(&existing, b"keep-old").unwrap();
    let cancel = AtomicBool::new(false);
    let res = put_pdf_with_hook(&existing, b"%PDF-1.4\nnew", &cancel, || {
        cancel.store(true, Ordering::Release);
    });
    assert_eq!(res, Err(CANCELLED.to_owned()));
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep-old");
    assert!(part_files(dir.path()).is_empty(), "draft .part must be removed on cancel");

    let fresh = dir.path().join("새도면.pdf");
    let cancel_fresh = AtomicBool::new(false);
    let res_fresh = put_pdf_with_hook(&fresh, b"%PDF-1.4\nfresh", &cancel_fresh, || {
        cancel_fresh.store(true, Ordering::Release);
    });
    assert_eq!(res_fresh, Err(CANCELLED.to_owned()));
    assert!(!fresh.exists(), "cancelled fresh target must not exist");
    assert!(part_files(dir.path()).is_empty(), "draft .part must be removed on cancel");
}

/// P2-3: two overlapping saves to the same target never share a temp filename; cancelling the older
/// job never deletes the newer job's draft or committed file.
#[test]
fn cancelled_job_cleanup_never_deletes_new_jobs_temp_file_for_same_target() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("같은이름.pdf");
    let cancel_old = Arc::new(AtomicBool::new(false));
    let cancel_new = Arc::new(AtomicBool::new(false));
    let (old_wrote_tx, old_wrote_rx) = channel();
    let (release_old_tx, release_old_rx) = channel();
    let (new_wrote_tx, new_wrote_rx) = channel();
    let (release_new_tx, release_new_rx) = channel();

    let t1 = target.clone();
    let c1 = Arc::clone(&cancel_old);
    let h1 = std::thread::spawn(move || {
        put_pdf_with_hook(&t1, b"OLD-PDF", &c1, move || {
            old_wrote_tx.send(()).unwrap();
            release_old_rx.recv().unwrap();
        })
    });
    old_wrote_rx.recv().unwrap();
    cancel_old.store(true, Ordering::Release);

    let t2 = target.clone();
    let c2 = Arc::clone(&cancel_new);
    let h2 = std::thread::spawn(move || {
        put_pdf_with_hook(&t2, b"NEW-PDF-BYTES", &c2, move || {
            new_wrote_tx.send(()).unwrap();
            release_new_rx.recv().unwrap();
        })
    });
    new_wrote_rx.recv().unwrap();
    // Both drafts exist simultaneously with distinct exclusive filenames.
    assert_eq!(part_files(dir.path()).len(), 2);

    // Old job cancels and cleans up only its own draft.
    release_old_tx.send(()).unwrap();
    assert_eq!(h1.join().unwrap(), Err(CANCELLED.to_owned()));
    assert_eq!(part_files(dir.path()).len(), 1, "new job's draft must survive old job's cleanup");

    // New job commits cleanly.
    release_new_tx.send(()).unwrap();
    assert_eq!(h2.join().unwrap(), Ok(()));
    assert_eq!(std::fs::read(&target).unwrap(), b"NEW-PDF-BYTES");
    assert!(part_files(dir.path()).is_empty(), "no leftover .part files");
}

/// P2 regression: 246-char stem + `.pdf` (250-char filename, valid under 255-char limit) must not
/// fail because the sibling draft filename appends PID/sequence to the full target name.
#[test]
fn long_valid_pdf_filename_250_chars_saves_without_exceeding_component_limit() {
    let dir = tempfile::tempdir().unwrap();
    let long_name = format!("{}.pdf", "a".repeat(246));
    assert_eq!(long_name.len(), 250);
    let target = dir.path().join(&long_name);
    let cancel = AtomicBool::new(false);
    super::put_pdf(&target, b"%PDF-1.4\nlong-name", &cancel).expect("250-char PDF filename must save");
    assert_eq!(std::fs::read(&target).unwrap(), b"%PDF-1.4\nlong-name");
    assert!(part_files(dir.path()).is_empty(), "no leftover .part files");
}
