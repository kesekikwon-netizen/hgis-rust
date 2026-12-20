//! Detects whether a survey's saved workspace holds a `user_sheet` print layout and map item.
//!
//! Reuses `strata_storage::qgis_project` so workspaces are read in C++ Strata precedence order
//! (`target/cpp-ref/src/app/MainWindowSession.cpp:284-325`;
//! `target/cpp-ref/src/core/SurveyStorage.cpp:345-370`) with bounded ZIP and XML reading.

use std::path::Path;

use strata_storage::qgis_project::{parse_workspace_snapshot, read_workspace_xml_strict};

/// Result of checking a survey's workspace for the `user_sheet` print layout and map items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetCheck {
    NoWorkspace,
    NoUserSheet,
    UserSheetWithoutMap,
    UserSheetWithMap,
}

/// Checks whether `survey` has a saved workspace (embedded, companion `.qgz`, or companion `.qgs`)
/// containing `<Layout name="user_sheet">` under `<Layouts>` and a map item (`type="65639"`).
///
/// Meaning of each answer for the C++ submit package:
/// - [`SheetCheck::NoWorkspace`]: no embedded `'survey'` project
///   (`target/cpp-ref/src/core/SurveyStorage.cpp:345-370`) and neither `<stem>.qgz` nor
///   `<stem>.qgs` exists (`target/cpp-ref/src/app/MainWindowSession.cpp:284-286` and `:323-325`).
///   `project` is null at `target/cpp-ref/src/core/ExportService.cpp:115` and `:195`, so the
///   submit package has no sheet PDF and no reference-layer lines in `README_submit.txt`.
/// - [`SheetCheck::NoUserSheet`]: a workspace exists, but `<Layouts>` holds no
///   `<Layout name="user_sheet">` print layout (`dynamic_cast<QgsPrintLayout*>` is null at
///   `target/cpp-ref/src/core/LayoutService.cpp:1172-1175` and
///   `target/cpp-ref/src/core/SubmitReadme.cpp:74-75`).
/// - [`SheetCheck::UserSheetWithoutMap`]: `<Layout name="user_sheet">` exists under `<Layouts>`
///   and holds no `<LayoutItem>` with `type="65639"` (`LayoutService.cpp:1180-1194`,
///   `SubmitReadme.cpp:76-88`).
/// - [`SheetCheck::UserSheetWithMap`]: `<Layout name="user_sheet">` holds at least one map item
///   (`type="65639"`), matching `ExportService.cpp:114-115, 198-203` and
///   `SubmitReadme.cpp:68-90`.
///
/// # Errors
/// Returns a short ASCII English reason when `survey` cannot be read or when a workspace exists
/// (embedded, companion `.qgz`, or companion `.qgs`) and is unreadable, oversized, or malformed.
pub fn survey_user_sheet(survey: &Path) -> Result<SheetCheck, String> {
    let Some(workspace) = read_workspace_xml_strict(survey)? else {
        return Ok(SheetCheck::NoWorkspace);
    };
    let snapshot = parse_workspace_snapshot(&workspace.xml_bytes)?;
    if snapshot.user_sheet_has_map {
        Ok(SheetCheck::UserSheetWithMap)
    } else if snapshot.has_user_sheet_layout {
        Ok(SheetCheck::UserSheetWithoutMap)
    } else {
        Ok(SheetCheck::NoUserSheet)
    }
}

#[cfg(test)]
#[path = "user_sheet_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "user_sheet_r2_3b2_tests.rs"]
mod r2_3b2_tests;
