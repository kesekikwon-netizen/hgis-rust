//! WU-06 — checklist blocking and a composed sheet, before any folder is written.
//! `ExportService.cpp:88-90` and the R2 refusal for a sheet PDF this unit does not write
//! (`ExportService.cpp:198-200`, docs/RUST_PLAN.md R2).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use strata_engine::SubmitEncoding;

use super::{export_submission_package, SubmitPackageInputs, BLOCKED, COMPOSED_SHEET};

fn bare(block: bool, composed: bool) -> SubmitPackageInputs<'static> {
    SubmitPackageInputs {
        sources: &[],
        encoding: SubmitEncoding::Utf8,
        survey_name: "demo",
        survey_path: None,
        unsaved_edits_included: false,
        checklist_summary: "- [error] 기준점이 2개 미만입니다\n",
        checklist_errors_remain: true,
        reference_lines: &[],
        app_line: "Strata 2.0.0 (b036c0905f6a)",
        block_on_checklist_errors: block,
        composed_user_sheet: composed,
        sheet_pdf: None,
    }
}

fn refused(inp: &SubmitPackageInputs<'_>) -> (String, bool) {
    let dir = tempfile::tempdir().expect("temp");
    let out = dir.path().join("pkg");
    let err = export_submission_package(&out, inp, &mut |_, _, _| true).expect_err("refused");
    let left = out.exists();
    let staging = std::fs::read_dir(dir.path()).expect("list").any(|e| {
        e.expect("entry")
            .file_name()
            .to_string_lossy()
            .starts_with(".ka-hgis-export-")
    });
    assert!(!staging, "staging left behind");
    (err, left)
}

/// `ExportService.cpp:88-90` — blocking errors refuse before a folder exists.
#[test]
fn blocking_checklist_errors_refuse_before_a_folder_is_made() {
    let (err, left) = refused(&bare(true, false));
    assert_eq!(err, BLOCKED);
    assert!(!left);
}

/// A composed `user_sheet` is not turned into a package that omits the PDF C++ would write.
#[test]
fn composed_user_sheet_refuses_and_leaves_no_folder() {
    let (err, left) = refused(&bare(false, true));
    assert_eq!(err, COMPOSED_SHEET);
    assert!(!left);
}

/// `ExportService.cpp:96-105` stays ahead of the composed-sheet refusal.
#[test]
fn bad_destination_is_reported_before_the_composed_sheet_refusal() {
    let dir = tempfile::tempdir().expect("temp");
    let out = dir.path().join("pkg");
    std::fs::write(&out, b"x").expect("file");
    let err = export_submission_package(&out, &bare(false, true), &mut |_, _, _| true)
        .expect_err("folder");
    assert!(
        err.contains("제출 폴더가 비어 있지 않거나 사용할 수 없습니다"),
        "{err}"
    );
    assert!(!err.contains("user_sheet"));
    assert_eq!(std::fs::read(&out).expect("bytes"), b"x");
}

/// `ExportService.cpp:184, 198-224` — composed `user_sheet` with vector PDF bytes writes
/// `조사도면.pdf`, records it in README_submit.txt, and hashes it in MANIFEST.sha256.
#[test]
fn composed_user_sheet_with_pdf_writes_file_readme_and_manifest() {
    use sha2::{Digest, Sha256};

    let dir = tempfile::tempdir().expect("temp");
    let out = dir.path().join("pkg");
    let pdf_bytes = b"%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n";
    let mut inp = bare(false, true);
    inp.sheet_pdf = Some(pdf_bytes);
    let got = export_submission_package(&out, &inp, &mut |_, _, _| true).expect("package");
    assert_eq!(got, out);
    assert_eq!(std::fs::read(out.join("조사도면.pdf")).expect("pdf"), pdf_bytes);
    let readme =
        String::from_utf8(std::fs::read(out.join("README_submit.txt")).expect("readme"))
            .expect("utf-8");
    assert!(readme.contains("- 조사도면.pdf (도면만들기 user_sheet)"), "{readme}");
    assert!(!readme.contains("조사도면.pdf 없음"), "{readme}");
    let manifest =
        String::from_utf8(std::fs::read(out.join("MANIFEST.sha256")).expect("manifest"))
            .expect("utf-8");
    let digest: String = Sha256::digest(pdf_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert!(
        manifest.lines().any(|l| l == format!("{digest}  조사도면.pdf")),
        "{manifest}"
    );
}

/// `ExportService.cpp:198-201` — invalid/empty PDF bytes fail cleanly without leaving a folder.
#[test]
fn composed_user_sheet_with_invalid_pdf_fails_without_leaving_folder() {
    let mut inp = bare(false, true);
    inp.sheet_pdf = Some(b"");
    let (err, left) = refused(&inp);
    assert_eq!(err, "조사도면.pdf 내보내기 실패");
    assert!(!left);
}
