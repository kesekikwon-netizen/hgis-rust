//! Font discovery and compile-time fallback for sheet PDFs (C-07).
//!
//! Priority:
//! 1. Executable-adjacent `IBMPlexSansKR-Regular.ttf` (`current_exe()`).
//! 2. System Korean font in `%WINDIR%\Fonts\malgun.ttf`.
//! 3. Compile-time embedded `IBMPlexSansKR-Regular.ttf` via `include_bytes!`.

use std::path::{Path, PathBuf};

const EMBEDDED_IBM_PLEX_KR: &[u8] = include_bytes!("../../../data/fonts/IBMPlexSansKR-Regular.ttf");

/// Verifies that `bytes` parses as a TrueType face containing every table required by `subset()`.
fn is_valid_subsettable_ttf(bytes: &[u8]) -> bool {
    if bytes.len() <= 12 {
        return false;
    }
    let Ok(face) = ttf_parser::Face::parse(bytes, 0) else {
        return false;
    };
    let raw = face.raw_face();
    let has = |b: &[u8; 4]| raw.table(ttf_parser::Tag::from_bytes(b)).is_some();
    has(b"glyf") && has(b"loca") && has(b"head") && has(b"hhea") && has(b"hmtx") && has(b"maxp")
}

fn try_read_valid_font(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    is_valid_subsettable_ttf(&bytes).then_some(bytes)
}

pub(crate) fn load_face_from_sources(
    exe_dir: Option<&Path>,
    windir: Option<&Path>,
    allow_embedded: bool,
) -> Option<(String, Vec<u8>)> {
    if let Some(dir) = exe_dir {
        for rel in [
            "data/fonts/IBMPlexSansKR-Regular.ttf",
            "fonts/IBMPlexSansKR-Regular.ttf",
            "IBMPlexSansKR-Regular.ttf",
        ] {
            if let Some(bytes) = try_read_valid_font(&dir.join(rel)) {
                return Some(("IBM Plex Sans KR".to_owned(), bytes));
            }
        }
    }
    if let Some(win) = windir {
        if let Some(bytes) = try_read_valid_font(&win.join("Fonts").join("malgun.ttf")) {
            return Some(("Malgun Gothic".to_owned(), bytes));
        }
    }
    if allow_embedded && is_valid_subsettable_ttf(EMBEDDED_IBM_PLEX_KR) {
        return Some(("IBM Plex Sans KR".to_owned(), EMBEDDED_IBM_PLEX_KR.to_vec()));
    }
    None
}

pub(crate) fn load_face() -> Option<(String, Vec<u8>)> {
    let exe_dir: Option<PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let windir: Option<PathBuf> = std::env::var_os("WINDIR").map(PathBuf::from);
    load_face_from_sources(exe_dir.as_deref(), windir.as_deref(), true)
}
