//! CRS candidates on the CAD notice (`KaCadImportNotice.cpp:39-68`).

use std::path::Path;

use crate::app_state::user_files::{dxf, Refused};
use crate::app_state::StrataAppState;
use crate::cad_crs_stated::text::rank_crs_candidates;
use crate::cad_crs_stated::{crs_label, stated_auth_ids};
use crate::dialogs_modal::ActiveModalDialog;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CadNoticeKind {
    OtherCrs { auth_id: String },
    NoCoordinates,
    Align,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CadNoticeLine {
    pub kind: CadNoticeKind,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CadCrsNotice {
    pub menu: Vec<CadNoticeLine>,
    pub align_label: &'static str,
}

/// `used_auth_id` is left out (`KaCadImportNotice.cpp:54`).
/// `recent` is `CadCrsGuess.cpp:181-184`: stated ids lead, then recent, then work/default order.
#[must_use]
pub(crate) fn notice_for(path: &Path, used_auth_id: &str, recent: &[String]) -> CadCrsNotice {
    let header = header_text(path);
    let stated = stated_auth_ids(path, header.as_slice());
    let work_epsg = dxf::parse_epsg_auth(used_auth_id).unwrap_or(5187);
    let ranked = rank_crs_candidates(&stated, None, recent, work_epsg);
    let mut menu = Vec::new();
    for item in ranked.into_iter().filter(|item| item.auth_id != used_auth_id) {
        menu.push(CadNoticeLine {
            kind: CadNoticeKind::OtherCrs {
                auth_id: item.auth_id.to_owned(),
            },
            label: format!("{} ({})", crs_label(item.auth_id), item.auth_id),
        });
    }
    menu.push(CadNoticeLine {
        kind: CadNoticeKind::NoCoordinates,
        label: "좌표 없는 도면으로 보기".to_owned(),
    });
    CadCrsNotice {
        menu,
        align_label: "직접 맞추기",
    }
}

#[must_use]
pub(crate) fn notice_choice_status(file_name: &str, kind: &CadNoticeKind) -> String {
    match kind {
        // `KaCadImportNotice.cpp:64-65` — the drawing group is gone, so align cannot start.
        CadNoticeKind::Align => "이 도면이 지도에 없습니다. 도면을 다시 불러와 주세요.".to_owned(),
        CadNoticeKind::OtherCrs { auth_id } => format!("도면 좌표계 적용: {file_name} ({auth_id})"),
        CadNoticeKind::NoCoordinates => format!("좌표 없는 도면으로 보기: {file_name}"),
    }
}

impl StrataAppState {
    pub(crate) fn open_cad_crs_notice(&mut self, path: &Path) {
        self.modals.cad_import_path = path.display().to_string();
        self.modals.active = Some(ActiveModalDialog::CadImportNotice);
    }

    pub(crate) fn apply_cad_notice(&mut self, kind: &CadNoticeKind) {
        let path = Path::new(&self.modals.cad_import_path).to_path_buf();
        let name = path.file_name().map(|file_name| file_name.to_string_lossy().into_owned()).unwrap_or_default();
        let words = match kind {
            CadNoticeKind::OtherCrs { auth_id } => match dxf::parse_epsg_auth(auth_id) {
                Some(code) => match self.add_user_dxf(&path, dxf::DxfCrsChoice::Epsg(code)) {
                    Ok(added) => added.words,
                    Err(Refused::NotYet(msg)) => msg,
                    Err(Refused::Unreadable) => format!("파일을 열지 못했습니다: {name}"),
                },
                None => format!("지원하지 않는 좌표계입니다: {auth_id}"),
            },
            CadNoticeKind::NoCoordinates => match self.add_user_dxf(&path, dxf::DxfCrsChoice::NoCoordinates) {
                Ok(added) => added.words,
                Err(Refused::NotYet(msg)) => msg,
                Err(Refused::Unreadable) => format!("파일을 열지 못했습니다: {name}"),
            },
            CadNoticeKind::Align => {
                // `KaCadImportNotice.cpp:62-65`: start GCP align session directly on the imported DXF layer.
                let target = self.dxf_align_key_for(&path).or_else(|| {
                    self.add_user_dxf(&path, dxf::DxfCrsChoice::NoCoordinates).ok()?;
                    self.dxf_align_key_for(&path)
                });
                self.modals.active = None;
                if let Some(key) = target {
                    self.right_inspector.selected_layer_key = Some(key.clone());
                    self.start_align_session(&key);
                } else {
                    self.show_status_message(notice_choice_status(&name, kind));
                }
                return;
            }
        };
        self.show_status_message(words);
        self.modals.active = None;
    }
}

fn header_text(path: &Path) -> Vec<String> {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    if file.take(65_536).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    vec![strata_storage::csv_control_points::decode_korean_text(&bytes)]
}

#[cfg(test)]
#[path = "cad_crs_notice_tests.rs"]
mod tests;
