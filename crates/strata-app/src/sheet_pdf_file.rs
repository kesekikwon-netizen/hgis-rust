//! The paper side of a sheet's PDF: its resolution and size in pixels, the words of the progress window,
//! and the writing of the file (C++ PdfExportSettings.h:15, KaDrawingPdfProgress.cpp:47-84).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The resolution of a sheet's PDF (C++ `KaPdfExport::kSheetDpi`, PdfExportSettings.h:15).
pub(crate) const SHEET_DPI: f32 = 300.0;
/// A picture of more pixels than this is drawn at a lower resolution: A0 at 300 DPI has about 140 million.
const MOST_PIXELS: f64 = 100_000_000.0;
/// How long the tiles of a PDF may take to come before it is made with what is there.
pub(crate) const TILE_WAIT_SECONDS: f32 = 90.0;
/// The size the sheet is drawn at when it was never on the screen: the size its items are designed for.
pub(crate) const DESIGN_PX_PER_MM: f32 = 1.65;
/// The words of a cancelled PDF (KaDrawingPdfProgress.cpp:82-84).
pub(crate) const CANCELLED: &str = "PDF 만들기를 취소했습니다. 파일은 만들지 않았습니다.";

static DRAFT_SEQ: AtomicU64 = AtomicU64::new(1);

/// The resolution a paper of `paper_mm` (width, height) is drawn at: 300 DPI, lower for a very large paper.
pub(crate) fn print_dpi(paper_mm: [f64; 2]) -> f32 {
    let square_inches = paper_mm[0] / 25.4 * (paper_mm[1] / 25.4);
    // A resolution of a few hundred: f32 holds it.
    #[allow(clippy::cast_possible_truncation)]
    let most = (MOST_PIXELS / square_inches.max(1e-6)).sqrt() as f32;
    SHEET_DPI.min(most)
}

/// The size in pixels of a paper drawn at `dpi`.
pub(crate) fn picture_size(paper_mm: [f64; 2], dpi: f32) -> [usize; 2] {
    // A count of pixels: positive and far below the limits of usize.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let side = |mm: f64| (mm / 25.4 * f64::from(dpi)).round().max(1.0) as usize;
    [side(paper_mm[0]), side(paper_mm[1])]
}

/// The words while the picture is made (`KaDrawingPdfProgress::renderNote`, KaDrawingPdfProgress.cpp:47-58).
pub(crate) fn render_note(paper_mm: [f64; 2], dpi: f32) -> String {
    let note = format!("PDF를 그리는 중… (용지 {}×{} mm · {} DPI)", paper_mm[0].round(), paper_mm[1].round(), dpi.round());
    if paper_mm[0] * paper_mm[1] > 297.0 * 420.0 * 1.05 {
        format!("{note}\n큰 용지라 시간이 걸립니다. 취소하면 그리기가 끝난 뒤 파일을 만들지 않습니다.")
    } else {
        format!("{note}\n취소하면 그리기가 끝난 뒤 파일을 만들지 않습니다.")
    }
}

/// Creates a per-job exclusive temporary file beside `target` with a short name independent of
/// `target`'s filename length, so 250-char valid filenames never exceed OS component limits and a
/// cancelled older job can never delete or clobber a newer job writing to the same destination.
fn create_unique_draft(target: &Path) -> Result<(PathBuf, std::fs::File), String> {
    let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = DRAFT_SEQ.fetch_add(1, Ordering::Relaxed);
        let draft = parent.join(format!(".hgis-pdf-{pid}-{seq}.part"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&draft) {
            Ok(file) => return Ok((draft, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("PDF 저장 파일을 열지 못했습니다.".to_owned()),
        }
    }
    Err("PDF 저장 파일을 열지 못했습니다.".to_owned())
}

/// Writes the PDF next to `target` first and then puts it in its place, unless 취소 came in the meantime;
/// a draft that could not be written whole is taken away (`KaDrawingPdfProgress::commit`,
/// KaDrawingPdfProgress.cpp:60-80).
pub(crate) fn put_pdf(target: &Path, pdf: &[u8], cancel: &AtomicBool) -> Result<(), String> {
    put_pdf_with_hook(target, pdf, cancel, || {})
}

/// Surfaces Windows open-file lock errors (`ERROR_SHARING_VIOLATION` = 32,
/// `ERROR_LOCK_VIOLATION` = 33, `ERROR_USER_MAPPED_FILE` = 1224) and access-denied
/// (`ERROR_ACCESS_DENIED` = 5) clearly when overwriting a PDF.
fn commit_error_message(err: &std::io::Error) -> String {
    if cfg!(windows) {
        match err.raw_os_error() {
            Some(32 | 33 | 1224) => {
                return "PDF 파일을 덮어쓸 수 없습니다. 파일이 다른 프로그램에서 열려 있는지 확인한 뒤 다시 저장하세요."
                    .to_owned();
            }
            Some(5) => {
                return "PDF 파일을 덮어쓸 수 없습니다. 파일이 다른 프로그램에서 열려 있거나 읽기 전용·폴더 쓰기 권한이 제한되어 있는지 확인하세요."
                    .to_owned();
            }
            _ => {}
        }
    }
    "PDF 파일을 확정하지 못했습니다.".to_owned()
}

pub(crate) fn put_pdf_with_hook(target: &Path, pdf: &[u8], cancel: &AtomicBool, before_commit: impl FnOnce()) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.to_owned());
    }
    let (draft, mut file) = create_unique_draft(target)?;
    if std::io::Write::write_all(&mut file, pdf).and_then(|()| file.sync_all()).is_err() {
        drop(file);
        drop(std::fs::remove_file(&draft));
        return Err("PDF 파일을 저장하지 못했습니다.".to_owned());
    }
    drop(file);
    before_commit();
    if cancel.load(Ordering::Acquire) {
        drop(std::fs::remove_file(&draft));
        return Err(CANCELLED.to_owned());
    }
    std::fs::rename(&draft, target).map_err(|err| {
        drop(std::fs::remove_file(&draft));
        commit_error_message(&err)
    })
}

#[cfg(test)]
#[path = "sheet_pdf_file_tests.rs"]
mod tests;

#[cfg(test)]
mod lock_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::sync::atomic::AtomicBool;

    use super::{commit_error_message, put_pdf};

    #[cfg(windows)]
    #[test]
    fn commit_error_message_classifies_windows_lock_codes() {
        for code in [32, 33, 1224] {
            let msg = commit_error_message(&std::io::Error::from_raw_os_error(code));
            assert!(msg.contains("다른 프로그램") && msg.contains("열려"), "code {code}: {msg}");
        }
        let denied = commit_error_message(&std::io::Error::from_raw_os_error(5));
        assert!(
            denied.contains("다른 프로그램") && denied.contains("읽기 전용") && denied.contains("권한"),
            "code 5: {denied}"
        );
        let other = commit_error_message(&std::io::Error::from_raw_os_error(2));
        assert_eq!(other, "PDF 파일을 확정하지 못했습니다.");
    }

    #[cfg(windows)]
    #[test]
    fn overwriting_locked_pdf_surfaces_clear_sharing_violation_message() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("열린도면.pdf");
        std::fs::write(&target, b"%PDF-1.4\nold").unwrap();
        // Hold exclusive lock (share_mode = 0) simulating an external PDF viewer locking the file.
        let _lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&target)
            .unwrap();
        let cancel = AtomicBool::new(false);
        let err = put_pdf(&target, b"%PDF-1.4\nnew", &cancel).expect_err("must fail on locked target");
        assert!(
            err.contains("다른 프로그램") && err.contains("열려"),
            "expected clear sharing/lock guidance, got: {err}"
        );
        // Draft must be cleaned up and original file untouched.
        drop(_lock);
        assert_eq!(std::fs::read(&target).unwrap(), b"%PDF-1.4\nold");
        let parts: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
            .collect();
        assert!(parts.is_empty(), "leftover .part files: {parts:?}");
    }
}
