//! Event facts and map acceptance (`target/cpp-ref/src/app/MainWindow.cpp:3135-3148`).

use super::{Group, Kind, Phase, Task};
use crate::app_state::user_error::FieldError;
use crate::app_state::StrataAppState;
use crate::download_jobs::StopCode;
use strata_net::heritage_auto::HeritageEvent;
use strata_refmap::heritage::DATASETS;

impl StrataAppState {
    fn warn_heritage_failure_once(&mut self, code: StopCode, reason: &str) {
        let already = self
            .heritage
            .download
            .as_mut()
            .is_some_and(|d| std::mem::replace(&mut d.failure_warned, true));
        if already {
            return;
        }
        let how = if matches!(code, StopCode::Acc1 | StopCode::Acc2) {
            "더보기 → API 키·계정 설정에서 국가유산청 인트라넷 계정을 확인한 뒤 다시 시도하세요."
        } else {
            "인터넷 연결과 국가유산청 인트라넷 상태를 확인한 뒤 다시 시도하세요."
        };
        self.warn_field(FieldError::warn(
            "주변유적 받기 실패",
            "국가유산청 주변유적 자료를 받지 못했습니다.",
            reason,
            how,
        ));
    }

    pub(crate) fn take_heritage_event(&mut self, event: HeritageEvent) {
        let Some(download) = self.heritage.download.as_mut() else {
            return;
        };
        if download.phase == Phase::Settled || download.job.is_cancelled() {
            return;
        }
        match event {
            HeritageEvent::Note(words) => {
                download.last_receiving_note.clone_from(&words);
                download.job.report_running(None, Some(words.clone()));
                self.show_status_message(words);
            }
            HeritageEvent::PledgeAgreed { terms } => {
                download.receipts += 1;
                if !download.worker.queue(Task::Pledge(terms)) {
                    let reason = crate::download_jobs::APP1_STOP_REASON.to_owned();
                    self.warn_heritage_failure_once(StopCode::App1, &reason);
                    self.stop_heritage_download(StopCode::App1, reason);
                }
            }
            HeritageEvent::DatasetReady { kind, files } => {
                let Some(index) = DATASETS.iter().position(|dataset| dataset.name == kind) else {
                    let reason = crate::download_jobs::APP1_STOP_REASON.to_owned();
                    self.warn_heritage_failure_once(StopCode::Data1, &reason);
                    return self.stop_heritage_download(StopCode::Data1, reason);
                };
                if download.kinds[index] != Kind::Pending {
                    let reason = crate::download_jobs::APP1_STOP_REASON.to_owned();
                    self.warn_heritage_failure_once(StopCode::Data1, &reason);
                    return self.stop_heritage_download(StopCode::Data1, reason);
                }
                let group = Group {
                    job: download.job.id(),
                    dataset: &DATASETS[index],
                    files,
                };
                download.kinds[index] = Kind::Importing(group.clone());
                if !download.worker.queue(Task::Group(group)) {
                    let reason = crate::download_jobs::APP1_STOP_REASON.to_owned();
                    self.warn_heritage_failure_once(StopCode::App1, &reason);
                    self.stop_heritage_download(StopCode::App1, reason);
                }
            }
            HeritageEvent::KindAbsent { kind } => {
                let Some(index) = DATASETS.iter().position(|dataset| dataset.name == kind) else {
                    let reason = crate::download_jobs::APP1_STOP_REASON.to_owned();
                    self.warn_heritage_failure_once(StopCode::Data1, &reason);
                    return self.stop_heritage_download(StopCode::Data1, reason);
                };
                if download.kinds[index] != Kind::Pending {
                    let reason = crate::download_jobs::APP1_STOP_REASON.to_owned();
                    self.warn_heritage_failure_once(StopCode::Data1, &reason);
                    return self.stop_heritage_download(StopCode::Data1, reason);
                }
                download.kinds[index] = Kind::Absent;
            }
            HeritageEvent::Done => {
                if download.kinds.contains(&Kind::Pending) {
                    let reason = crate::download_jobs::APP1_STOP_REASON.to_owned();
                    self.warn_heritage_failure_once(StopCode::Data1, &reason);
                    return self.stop_heritage_download(StopCode::Data1, reason);
                }
                download.phase = Phase::Importing;
            }
            HeritageEvent::Cancelled => self.cancel_heritage_download(),
            HeritageEvent::Stopped(words) => {
                let code = if words.contains("로그인")
                    || words.contains("아이디")
                    || words.contains("비밀번호")
                {
                    StopCode::Acc2
                } else {
                    StopCode::Site1
                };
                self.warn_heritage_failure_once(code, &words);
                self.stop_heritage_download(code, words);
            }
        }
    }
}
