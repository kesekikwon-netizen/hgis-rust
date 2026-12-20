//! `tests/test_cad_hints.cpp` stated cases, and the notice rows from `KaCadImportNotice.cpp:53-59`.

#![allow(clippy::unwrap_used)]

use std::path::Path;

use super::{notice_choice_status, notice_for, CadNoticeKind};
use crate::app_state::StrataAppState;
use crate::cad_crs_stated::{crs_label, stated_auth_ids};

fn ids(path: &str, texts: &[&str]) -> Vec<String> {
    stated_auth_ids(
        Path::new(path),
        &texts
            .iter()
            .map(|text| (*text).to_owned())
            .collect::<Vec<_>>(),
    )
}

fn expect(path: &str, texts: &[&str], want: &[&str]) {
    assert_eq!(
        ids(path, texts),
        want.iter()
            .map(|text| (*text).to_owned())
            .collect::<Vec<_>>()
    );
}

/// `test_cad_hints.cpp:22-30` and `:44-54`.
#[test]
fn stated_reads_the_file_name_and_the_header_words() {
    expect("C:/a/(고경면 가수리)면적산출_5187.dxf", &[], &["EPSG:5187"]);
    expect("C:/a/EPSG5174 도면.dxf", &[], &["EPSG:5174"]);
    expect("C:/a/test1.dwg", &[], &[]);
    expect("C:/a/도면51860.dxf", &[], &[]);
    expect("C:/a/산5174.dxf", &[], &[]);
    expect("C:/a/5186-1번지 도면.dxf", &[], &[]);
    let drawing = "C:/a/도면.dxf";
    expect(drawing, &["좌표계: EPSG:5186"], &["EPSG:5186"]);
    expect(
        drawing,
        &["측량 기준 GRS80 동부원점"],
        &["EPSG:5187", "EPSG:5183"],
    );
    expect(
        drawing,
        &["세계측지계 중부 원점"],
        &["EPSG:5186", "EPSG:5181"],
    );
    expect(drawing, &["Bessel 중부원점"], &["EPSG:5174"]);
    expect(
        drawing,
        &["중부원점"],
        &["EPSG:5186", "EPSG:5181", "EPSG:5174"],
    );
    expect(drawing, &["UTM-K"], &["EPSG:5179"]);
    expect(drawing, &["산5174", "374-1답"], &[]);
}

#[test]
fn a_bessel_central_header_offers_5174_and_more_than_the_work_crs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("도면.dxf");
    std::fs::write(&path, "베셀 중부원점").unwrap();
    assert_eq!(crs_label("EPSG:5186"), "GRS80 중부원점(2010)");
    let notice = notice_for(&path, "EPSG:5187", &[]);
    let crs: Vec<_> = notice
        .menu
        .iter()
        .filter(|line| matches!(line.kind, CadNoticeKind::OtherCrs { .. }))
        .collect();
    assert!(crs.len() > 1, "the work CRS is not the only line");
    assert!(!crs.iter().any(|line| line.label.contains("EPSG:5187")));
    assert_eq!(crs[0].label, "베셀 중부원점 보정 (EPSG:5174)");
    assert!(crs
        .iter()
        .any(|line| line.label.contains("GRS80 중부원점(2010)")));
    assert_eq!(
        notice.menu.last().map(|line| line.label.as_str()),
        Some("좌표 없는 도면으로 보기")
    );
    assert_eq!(notice.align_label, "직접 맞추기");

    let mut app = StrataAppState::new_startup();
    app.drop_paths(std::slice::from_ref(&path));
    // Non-DXF content is not loaded and does not open the notice modal.
    assert!(app.modals.active.is_none());
    let offered = CadNoticeKind::OtherCrs {
        auth_id: "EPSG:5174".to_owned(),
    };
    let align = notice_choice_status("도면.dxf", &CadNoticeKind::Align);
    assert_eq!(
        align,
        "이 도면이 지도에 없습니다. 도면을 다시 불러와 주세요."
    );
    app.open_cad_crs_notice(&path);
    app.apply_cad_notice(&offered);
    assert!(app.modals.active.is_none());
    assert_eq!(app.status_left_message(), "파일을 열지 못했습니다: 도면.dxf");
}

#[test]
fn a_recent_crs_leads_when_the_header_states_nothing() {
    let notice = notice_for(
        Path::new("C:/a/도면.dxf"),
        "EPSG:5187",
        &["EPSG:2097".to_owned()],
    );
    let first = notice
        .menu
        .iter()
        .find(|line| matches!(line.kind, CadNoticeKind::OtherCrs { .. }));
    assert_eq!(
        first.map(|line| line.label.as_str()),
        Some("베셀 중부원점 (EPSG:2097)")
    );
}

#[test]
fn proj_ranker_supports_all_korean_and_global_contractor_crss() {
    use crate::cad_crs_stated::text::{bbox_valid_in_korea, pick_best_crs, rank_crs_candidates};
    use crate::cad_crs_stated::CANDIDATE_AUTH_IDS;
    use strata_engine::Transformer;

    for code in (5173..=5188)
        .chain(2096..=2098)
        .chain([32651, 32652, 3857, 4326])
    {
        let auth = format!("EPSG:{code}");
        assert!(CANDIDATE_AUTH_IDS.contains(&auth.as_str()), "missing {auth}");
        assert!(Transformer::new(code, 4326).is_ok(), "PROJ must support {auth}");
    }

    // Gyeongju site in WGS84 -> projected via PROJ into distinct CRS families.
    let site_wgs84 = [129.224_f64, 35.842_f64];
    for src in [4326_u32, 5179, 32652, 3857] {
        let p = Transformer::new(4326, src).unwrap().transform(site_wgs84).unwrap();
        let d = if src == 4326 { 0.001 } else { 50.0 };
        let bbox = [p[0] - d, p[1] - d, p[0] + d, p[1] + d];
        assert!(bbox_valid_in_korea(src, bbox), "EPSG:{src} bbox {bbox:?} must be valid in Korea");
        assert_eq!(pick_best_crs(&[], Some(bbox), &[], 5187), Some(src), "auto rank for EPSG:{src}");
    }

    // Ambiguous Korean TM coordinates: recent beats work_crs, work_crs breaks remaining ties.
    let tm_bbox = [219_750.0, 360_250.0, 219_850.0, 360_350.0];
    assert_eq!(pick_best_crs(&[], Some(tm_bbox), &[], 5187), Some(5187));
    assert_eq!(pick_best_crs(&[], Some(tm_bbox), &[], 5186), Some(5186));
    assert_eq!(
        pick_best_crs(&[], Some(tm_bbox), &["EPSG:5185".to_owned()], 5187),
        Some(5185)
    );
    // Stated CRS always leads over recent and work_crs.
    assert_eq!(
        pick_best_crs(&["EPSG:5174".to_owned()], Some(tm_bbox), &["EPSG:5185".to_owned()], 5187),
        Some(5174)
    );
    // Local-origin drawing with no stated CRS returns None (`NoCoordinates`).
    let local_bbox = [0.0, 0.0, 45.0, 30.0];
    assert_eq!(pick_best_crs(&[], Some(local_bbox), &[], 5187), None);
    let ranked_local = rank_crs_candidates(&[], Some(local_bbox), &[], 5187);
    assert!(ranked_local.iter().all(|c| !c.in_korea));
}

#[test]
fn prj_sidecar_resolves_esri_wkt_through_proj() {
    let dir = tempfile::tempdir().unwrap();
    let dxf = dir.path().join("contractor.dxf");
    let prj = dir.path().join("contractor.prj");
    let esri_5187 = r#"PROJCS["Korea_2000_Korea_East_Belt_2010",GEOGCS["GCS_Korea_2000",DATUM["D_Korea_2000",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",200000.0],PARAMETER["False_Northing",600000.0],PARAMETER["Central_Meridian",129.0],PARAMETER["Scale_Factor",1.0],PARAMETER["Latitude_Of_Origin",38.0],UNIT["Meter",1.0]]"#;
    std::fs::write(&prj, esri_5187).unwrap();
    assert_eq!(stated_auth_ids(&dxf, &[]), vec!["EPSG:5187".to_owned()]);
}
