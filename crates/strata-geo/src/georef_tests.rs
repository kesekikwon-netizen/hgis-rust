//! polygon_ops 회귀 시험 2/2 — DBSCAN·트래버스·지적 필지 포함.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::cadastral_parcel::*;
use crate::cluster_traverse::*;

#[test]
fn test_dbscan_cluster_formation_and_closed_traverse_precision() {
    // TestKaArtifactClusterAnalyzer::testDbscanClusterFormation:
    // 4 points within 0.5m radius + 1 isolated point 10m away
    let pts = vec![
        (1, [0.0, 0.0], "Pottery"),
        (2, [0.3, 0.0], "Pottery"),
        (3, [0.0, 0.3], "Stone"),
        (4, [0.3, 0.3], "Pottery"),
        (5, [10.0, 10.0], "Iron"),
    ];
    let (clusters, noise_count) = compute_dbscan_artifact_clusters(
        &pts,
        HGIS_DBSCAN_DEFAULT_EPSILON_M,
        HGIS_DBSCAN_DEFAULT_MIN_PTS,
    );
    assert_eq!(clusters.len(), 1);
    assert_eq!(clusters[0].cluster_id, 0);
    assert_eq!(clusters[0].member_fids.len(), 4);
    assert_eq!(noise_count, 1);

    let co = compute_material_co_occurrence(
        &[vec!["Pottery", "Stone"], vec!["Pottery", "Iron"]],
        &["Pottery", "Stone", "Iron"],
    );
    assert_eq!(co.matrix[0][0], 2);
    assert_eq!(co.matrix[0][1], 1);
    assert_eq!(co.matrix[0][2], 1);

    // TestKaSurveyNetworkAdjuster::testClosedTraversePrecision:
    // 4 legs of 100.0m each (total 400.0m), net fx = +0.03m, fy = -0.04m -> fs = 0.05m, ratio = 1/8000
    let legs = vec![
        TraverseLeg {
            from_station: "CP-1".to_string(),
            to_station: "CP-2".to_string(),
            delta_x_m: 100.0,
            delta_y_m: 0.0,
            measured_distance_m: 100.0,
        },
        TraverseLeg {
            from_station: "CP-2".to_string(),
            to_station: "CP-3".to_string(),
            delta_x_m: 0.0,
            delta_y_m: 100.0,
            measured_distance_m: 100.0,
        },
        TraverseLeg {
            from_station: "CP-3".to_string(),
            to_station: "CP-4".to_string(),
            delta_x_m: -99.97,
            delta_y_m: 0.0,
            measured_distance_m: 100.0,
        },
        TraverseLeg {
            from_station: "CP-4".to_string(),
            to_station: "CP-1".to_string(),
            delta_x_m: 0.0,
            delta_y_m: -100.04,
            measured_distance_m: 100.0,
        },
    ];
    let adj = adjust_closed_traverse(&legs, [1000.0, 2000.0], 10.0);
    assert!((adj.linear_closing_error_m - 0.05).abs() < 1e-6);
    assert_eq!(adj.closing_ratio_denominator, 8000);
    assert!(adj.is_acceptable);
    let closed_end = adj.adjusted_coords.last().expect("adjusted end coord");
    assert!((closed_end[0] - 1000.0).abs() < 1e-9);
    assert!((closed_end[1] - 2000.0).abs() < 1e-9);

    // TestKaCadastralOverlapAnalyzer::testParcelOverlapAndRounding & testSliverFilteringUnder0_1m2
    let survey_ring = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 25.0],
        [0.0, 25.0],
        [0.0, 0.0],
    ];
    let parcels = vec![
        CadastralParcelInput {
            pnu: "4713010300101050001".to_string(),
            jibun: "105-1 대".to_string(),
            jimok: "대".to_string(),
            official_area_m2: 1000.0,
            exterior_ring: vec![
                [0.0, 0.0],
                [40.0, 0.0],
                [40.0, 25.0],
                [0.0, 25.0],
                [0.0, 0.0],
            ],
        },
        // Sliver parcel with 0.2m x 0.2m = 0.04 m² overlap (< 0.1 m²)
        CadastralParcelInput {
            pnu: "4713010300101050002".to_string(),
            jibun: "105-2 전".to_string(),
            jimok: "전".to_string(),
            official_area_m2: 500.0,
            exterior_ring: vec![
                [19.8, 0.0],
                [30.0, 0.0],
                [30.0, 0.2],
                [19.8, 0.2],
                [19.8, 0.0],
            ],
        },
    ];
    let summary =
        analyze_cadastral_inclusion(&survey_ring, &parcels, HGIS_MIN_PARCEL_OVERLAP_M2);
    assert_eq!(summary.total_parcels_count, 1);
    assert_eq!(summary.parcel_records.len(), 1);
    let rec = &summary.parcel_records[0];
    assert_eq!(rec.jibun, "105-1 대");
    assert!((rec.overlap_area_m2 - 500.0).abs() < 1e-6);
    assert!((rec.inclusion_ratio_pct - 50.0).abs() < 1e-6);
}
