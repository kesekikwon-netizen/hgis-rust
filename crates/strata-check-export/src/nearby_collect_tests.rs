//! TDD tests for `nearby_collect` (`target/cpp-ref/tests/test_heritage_fetch_plan.cpp:132,203`).

use crate::nearby_collect::{
    azimuth_deg, cardinal_direction_8, collect_nearby_items, NearbyCandidate, NearbyShape,
};

fn unit_square_at(x0: f64, y0: f64, size: f64) -> Vec<Vec<[f64; 2]>> {
    vec![vec![
        [x0, y0],
        [x0 + size, y0],
        [x0 + size, y0 + size],
        [x0, y0 + size],
        [x0, y0],
    ]]
}

fn candidate(id: usize, name: &str, code: &str, shapes: NearbyShape) -> NearbyCandidate {
    NearbyCandidate {
        feature_id: id,
        dataset_name: "매장유산유존지역".to_owned(),
        layer_name: "매장유산유존지역 · 경주".to_owned(),
        site_name: name.to_owned(),
        heritage_code: code.to_owned(),
        report_name: String::new(),
        project_name: String::new(),
        site_address: String::new(),
        institution: String::new(),
        era: String::new(),
        heritage_presence: String::new(),
        permit_number: String::new(),
        shapes,
    }
}

#[test]
fn cardinal_direction_8_covers_all_eight_sectors_and_wrapping() {
    assert_eq!(cardinal_direction_8(0.0), "북");
    assert_eq!(cardinal_direction_8(22.4), "북");
    assert_eq!(cardinal_direction_8(22.5), "북동");
    assert_eq!(cardinal_direction_8(45.0), "북동");
    assert_eq!(cardinal_direction_8(90.0), "동");
    assert_eq!(cardinal_direction_8(135.0), "남동");
    assert_eq!(cardinal_direction_8(180.0), "남");
    assert_eq!(cardinal_direction_8(225.0), "남서");
    assert_eq!(cardinal_direction_8(270.0), "서");
    assert_eq!(cardinal_direction_8(315.0), "북서");
    assert_eq!(cardinal_direction_8(359.9), "북");
    assert_eq!(cardinal_direction_8(-45.0), "북서");
}

#[test]
fn azimuth_deg_north_east_south_west_in_planar_work_crs() {
    // Error bound: exact atan2 in f64 (< 1e-9 deg).
    assert!((azimuth_deg([0.0, 0.0], [0.0, 100.0]) - 0.0).abs() < 1e-9);
    assert!((azimuth_deg([0.0, 0.0], [100.0, 0.0]) - 90.0).abs() < 1e-9);
    assert!((azimuth_deg([0.0, 0.0], [0.0, -100.0]) - 180.0).abs() < 1e-9);
    assert!((azimuth_deg([0.0, 0.0], [-100.0, 0.0]) - 270.0).abs() < 1e-9);
    assert!((azimuth_deg([0.0, 0.0], [100.0, 100.0]) - 45.0).abs() < 1e-9);
}

#[test]
fn collect_classifies_inside_500m_1000m_and_excludes_outside() {
    // Survey area: [0..100, 0..100] in work CRS metres.
    let site = vec![unit_square_at(0.0, 0.0, 100.0)];
    let candidates = vec![
        candidate(1, "구역내유적", "C1", NearbyShape::Points(vec![[50.0, 50.0]])),
        candidate(2, "북쪽250유적", "C2", NearbyShape::Points(vec![[50.0, 350.4]])),
        candidate(3, "동쪽750유적", "C3", NearbyShape::Points(vec![[850.0, 50.0]])),
        candidate(4, "원거리유적", "C4", NearbyShape::Points(vec![[50.0, 1200.0]])),
    ];
    let items = collect_nearby_items(&site, &candidates, 1000.0);
    assert_eq!(items.len(), 3);

    assert_eq!(items[0].site_name, "구역내유적");
    assert_eq!(items[0].radius_label, "조사구역 내");
    assert_eq!(items[0].direction, "조사구역 내");
    assert_eq!(items[0].distance_meters, 0);
    assert!(items[0].azimuth_deg < 0.0);
    assert_eq!(items[0].description, "조사구역 내 (0m)");

    assert_eq!(items[1].site_name, "북쪽250유적");
    assert_eq!(items[1].radius_label, "500m 이내");
    assert_eq!(items[1].direction, "북");
    assert_eq!(items[1].distance_meters, 250);
    assert_eq!(items[1].description, "조사구역에서 북쪽으로 약 250m");

    assert_eq!(items[2].site_name, "동쪽750유적");
    assert_eq!(items[2].radius_label, "1000m 이내");
    assert_eq!(items[2].direction, "동");
    assert_eq!(items[2].distance_meters, 750);
    assert_eq!(items[2].description, "조사구역에서 동쪽으로 약 750m");
}

#[test]
fn collect_keeps_same_name_separate_without_code_and_groups_by_code() {
    // Ported from target/cpp-ref/tests/test_heritage_fetch_plan.cpp:203.
    let site = vec![unit_square_at(0.0, 0.0, 100.0)];
    let mut c1 = candidate(10, "조사구역내 유적", "", NearbyShape::Points(vec![[50.0, 200.0]]));
    c1.report_name = "보고서 A".to_owned();
    let mut c2 = candidate(11, "조사구역내 유적", "", NearbyShape::Points(vec![[50.0, 300.0]]));
    c2.report_name = "보고서 B".to_owned();
    let c3a = candidate(12, "묶인유적", "HC-99", NearbyShape::Points(vec![[50.0, 400.0]]));
    let c3b = candidate(13, "묶인유적", "HC-99", NearbyShape::Points(vec![[50.0, 250.0]]));

    let items = collect_nearby_items(&site, &[c1, c2, c3a, c3b], 1000.0);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].distance_meters, 100);
    assert_eq!(items[0].report_name, "보고서 A");
    assert_eq!(items[1].site_name, "묶인유적");
    assert_eq!(items[1].distance_meters, 150);
    assert_eq!(items[2].distance_meters, 200);
    assert_eq!(items[2].report_name, "보고서 B");
}

#[test]
fn collect_handles_large_crs_touch_nan_points_single_point_line_and_orphan_hole() {
    // 10 km square at work-CRS magnitudes (~200_000..600_000 m).
    let site = vec![unit_square_at(200_000.0, 400_000.0, 10_000.0)];
    let touching = candidate(
        20,
        "경계접촉선",
        "T1",
        NearbyShape::Lines(vec![vec![[205_000.0, 410_000.0], [205_000.0, 410_100.0]]]),
    );
    let nan_then_valid = candidate(
        21,
        "NaN복구유적",
        "T2",
        NearbyShape::Points(vec![[f64::NAN, 0.0], [205_000.0, 410_200.0]]),
    );
    let single_pt_line = candidate(
        22,
        "단점선유적",
        "T3",
        NearbyShape::Lines(vec![vec![[205_000.0, 410_300.0]]]),
    );
    // Degenerate polygon with empty exterior and an orphan hole near site must be ignored.
    let orphan_hole = candidate(
        23,
        "고아구멍",
        "T4",
        NearbyShape::Polygons(vec![vec![
            vec![],
            vec![
                [205_000.0, 410_050.0],
                [205_010.0, 410_050.0],
                [205_010.0, 410_060.0],
                [205_000.0, 410_050.0],
            ],
        ]]),
    );

    let items = collect_nearby_items(&site, &[touching, nan_then_valid, single_pt_line, orphan_hole], 1000.0);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].site_name, "경계접촉선");
    assert_eq!(items[0].direction, "조사구역 내");
    assert_eq!(items[1].site_name, "NaN복구유적");
    assert_eq!(items[1].distance_meters, 200);
    assert_eq!(items[2].site_name, "단점선유적");
    assert_eq!(items[2].distance_meters, 300);
}
