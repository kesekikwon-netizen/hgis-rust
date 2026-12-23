//! WKT 도형 검사 — C++ ChecklistStateGeometry.cpp 의 isGeosValid·area·「조사구역 안」(unaryUnion·buffer(0.5, 4)·contains).

use super::*;

#[test]
fn validity_and_area_of_any_geometry() {
    assert!(!wkt_is_valid("POLYGON ((0 0, 10 10, 10 0, 0 10, 0 0))").expect("bow-tie"));
    assert!(wkt_is_valid("POINT (1 2)").expect("point"));
    assert!(wkt_is_valid("LINESTRING (0 0, 5 5)").expect("line"));
    assert!((wkt_area("POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))").expect("area") - 100.0).abs() < 1e-12);
    assert_eq!(wkt_area("POLYGON ((0 0, 10 0, 20 0, 0 0))").expect("flat"), 0.0);
    assert!(wkt_is_valid("not wkt").is_err());
}

/// 조사구역 두 개를 합쳐 0.5 m 넓힌 안: 가장자리 0.3 m 밖은 안, 0.6 m 밖은 밖. 두 구역에 걸친 선도 안.
#[test]
fn survey_area_contains_with_half_metre_tolerance() {
    let area = SurveyArea::new(
        &["POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))".to_owned(), "POLYGON ((10 0, 20 0, 20 10, 10 10, 10 0))".to_owned()],
        0.5,
    )
    .expect("union")
    .expect("non-empty");
    assert!(area.contains("POINT (20.3 5)").expect("contains"));
    assert!(!area.contains("POINT (20.6 5)").expect("contains"));
    assert!(area.contains("LINESTRING (2 5, 18 5)").expect("contains"));
    assert!(!area.contains("POLYGON ((15 5, 25 5, 25 8, 15 8, 15 5))").expect("contains"));
    assert!(SurveyArea::new(&[], 0.5).expect("empty").is_none());
}

/// 겹친 두 네모의 합친 넓이는 겹친 곳을 한 번만 센다.
#[test]
fn union_area_counts_overlap_once() {
    let a = "POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))".to_owned();
    let b = "POLYGON ((5 0, 15 0, 15 10, 5 10, 5 0))".to_owned();
    assert!((union_area(&[a, b]).expect("union") - 150.0).abs() < 1e-9);
    assert_eq!(union_area(&[]).expect("empty"), 0.0);
}

/// 길이 — 면은 바깥(과 구멍) 테두리 길이(QgsGeometry::length), 선은 선 길이, 점은 0. C++ test_feature_card 의 둘레 30.00 m.
#[test]
fn length_is_the_outline_for_polygons() {
    assert!((wkt_length("POLYGON ((0 0, 10 0, 10 5, 0 5, 0 0))").expect("len") - 30.0).abs() < 1e-9);
    assert!((wkt_length("LINESTRING (0 0, 3 4)").expect("len") - 5.0).abs() < 1e-9);
    assert_eq!(wkt_length("POINT (1 1)").expect("len"), 0.0);
}

#[test]
fn dissolve_merges_overlapping_touching_bowtie_and_disjoint_polygons() {
    let a = "POLYGON ((0 0, 10 0, 10 10, 0 10, 0 0))".to_owned();
    let b = "POLYGON ((5 0, 15 0, 15 10, 5 10, 5 0))".to_owned();
    let (wkt, area, parts) = dissolve_polygons_wkt(&[a.clone(), b]).expect("overlap dissolve");
    assert_eq!(parts, 1);
    assert!(wkt.starts_with("POLYGON "));
    assert!((area - 150.0).abs() < 1e-9, "got {area}");
    assert!(wkt_is_valid(&wkt).expect("valid"));

    let far = "POLYGON ((30 0, 40 0, 40 10, 30 10, 30 0))".to_owned();
    let (mwkt, marea, mparts) = dissolve_polygons_wkt(&[a, far]).expect("disjoint multipolygon");
    assert_eq!(mparts, 2);
    assert!(mwkt.starts_with("MULTIPOLYGON "));
    assert!((marea - 200.0).abs() < 1e-9, "got {marea}");
    assert!(wkt_is_valid(&mwkt).expect("valid multi"));

    // Bow-tie with spike repair strips collapsed non-polygonal parts.
    let bow = "POLYGON ((0 0, 10 10, 10 0, 0 10, 0 0))".to_owned();
    let (bwkt, barea, _) = dissolve_polygons_wkt(&[bow]).expect("bowtie repair");
    assert!(wkt_is_valid(&bwkt).expect("repaired valid"));
    assert!((barea - 50.0).abs() < 1e-9, "got {barea}");
    assert!(dissolve_polygons_wkt(&[]).is_err());
}

#[test]
fn reproject_polygon_wkt_handles_3d_z_and_holes_via_proj() {
    let z_wkt = "POLYGON Z ((200000 450000 10, 200100 450000 10, 200100 450100 10, 200000 450100 10, 200000 450000 10), (200020 450020 10, 200080 450020 10, 200080 450080 10, 200020 450080 10, 200020 450020 10))";
    let in_5187 = reproject_polygon_wkt(z_wkt, 5186, 5187).expect("5186->5187");
    let back = reproject_polygon_wkt(&in_5187, 5187, 5186).expect("5187->5186");
    let orig_area = 100.0 * 100.0 - 60.0 * 60.0;
    assert!((wkt_area(&back).expect("area") - orig_area).abs() < 1e-3, "hole area preserved");
}
