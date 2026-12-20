//! The survey folder, derived from the survey path at each use (never stored: a stored copy goes stale on
//! 다른 이름으로 저장). ≡ cpp `ReferenceStorage::surveyFolder` (target/cpp-ref/src/core/ReferenceStorage.cpp:39-43).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// `ReferenceStorage::surveyFolder` — `None` for no path or a path that is not an existing file;
/// otherwise the absolute, cleaned parent folder.
pub(crate) fn survey_folder(survey_path: Option<&Path>) -> Option<PathBuf> {
    let survey = survey_path?;
    if !survey.is_file() {
        return None;
    }
    std::path::absolute(survey).ok()?.parent().map(Path::to_path_buf)
}

/// Cached OS Documents folder (`OnceLock`) so repeated picker lookups avoid Shell API calls (`S3-OPT`).
pub(crate) fn documents_path() -> Option<PathBuf> {
    static CACHED: OnceLock<Option<PathBuf>> = OnceLock::new();
    CACHED.get_or_init(crate::user_settings::documents_path).clone()
}

#[cfg(test)]
#[path = "survey_folder_tests.rs"]
mod tests;
