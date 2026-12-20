//! `dialogs_download_print` 회귀 시험.

#![allow(clippy::unwrap_used, clippy::expect_used)]

// R13 — 「유산」 받기 흐름이 C++ 순서·문구를 지키는가 (네트워크 없이 확인)
#[test]
fn test_r13_heritage_receive_flow_matches_the_cpp_pipeline() {
    use strata_net::heritage_intranet::{
        heritage_preflight, messages, HeritageIntranetFlow, HeritageStage,
        HERITAGE_TAB_CODES,
    };

    // KaHeritageBrowser.cpp:598 — 계정이 없으면 요청 전에 이 문구로 멈춘다.
    let dir = std::path::Path::new("C:/survey/r13");
    assert_eq!(
        heritage_preflight(false, Some(dir), "경상북도", "경주시"),
        Err(messages::NO_ACCOUNT.to_owned())
    );
    // MainWindow.cpp:3113-3116 — 조사폴더 없이는 받지 않는다.
    assert!(heritage_preflight(true, None, "경상북도", "경주시")
        .expect_err("조사폴더 없이 받으면 안 된다")
        .contains("조사를 먼저 열거나 저장하세요"));

    // KaHeritageBrowser.cpp:571-629 — 로그인 → 다운로드 화면 → 목록 → 시·군 선택 → 검색
    // → 받기 순서가 단계 이름으로 드러난다.
    let order = [
        HeritageStage::Login,
        HeritageStage::DismissTutorial,
        HeritageStage::OpenDownloadPage,
        HeritageStage::AgreeTerms,
        HeritageStage::SelectDataset,
        HeritageStage::SelectRegion,
        HeritageStage::Search,
        HeritageStage::CollectResults,
        HeritageStage::Download,
    ];
    for pair in order.windows(2) {
        assert!(
            pair[0].ui_index() < pair[1].ui_index(),
            "{} 다음에 {} 가 와야 한다",
            pair[0].stage_name_ko(),
            pair[1].stage_name_ko()
        );
    }
    assert_eq!(HeritageStage::Done.ui_index(), 10);
    assert_eq!(HeritageStage::Failed.ui_index(), 11);

    // 받을 자료 종류 6종은 HeritageStyle.cpp:27-32 표와 같고, 지정유산 탭 코드는
    // HeritageIntranetFlow.cpp:247-248 대로 "S" 다.
    assert_eq!(HERITAGE_TAB_CODES.len(), 6);
    assert_eq!(
        HeritageIntranetFlow::download_files_all_url(),
        "https://intranet.gis-heritage.go.kr/user/data/heritageDownload/downloadFilesAll.do"
    );
    // 화이트리스트 밖으로는 나가지 않는다(V5 와 같은 규칙).
    assert!(HeritageIntranetFlow::is_allowed_frame_url(
        &HeritageIntranetFlow::download_files_all_url()
    )
    .is_ok());
    assert!(HeritageIntranetFlow::is_allowed_frame_url("https://evil.example/x").is_err());
}
