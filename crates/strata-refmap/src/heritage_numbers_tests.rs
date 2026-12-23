//! The numbers of the heritage sites on a sheet (`HeritageLayoutNumbers.cpp:194-217, 625-960`,
//! owner decision 2026-12-23: 1 km survey-area radius), on synthetic sites around a 100 m survey area (EPSG:5187).
//! Tolerance note: `Scope::around` uses `QUARTER_SEGMENTS = 24`, so the 1,000 m circle has inward chord
//! sagitta `1000 * (1 - cos(pi/48)) ≈ 2.14 m`; tests place inside/outside cases well clear of that bound.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use strata_engine::{PolygonRings, Transformer};

use super::*;

const CENTRE: [f64; 2] = [220_000.0, 370_000.0];

/// A square of `side` metres whose middle lies `east` and `north` of the survey area's.
fn square(east: f64, north: f64, side: f64) -> PolygonRings {
    let (x, y, half) = (CENTRE[0] + east, CENTRE[1] + north, side / 2.0);
    vec![vec![[x - half, y - half], [x + half, y - half], [x + half, y + half], [x - half, y + half], [x - half, y - half]]]
}

fn survey_wkt() -> Vec<String> {
    let s = square(0.0, 0.0, 100.0);
    let ring = s[0].iter().map(|p| format!("{} {}", p[0], p[1])).collect::<Vec<_>>().join(", ");
    vec![format!("POLYGON (({ring}))")]
}

fn site(name: &str, shapes: &[PolygonRings]) -> Site {
    Site { name: name.to_owned(), polygons: shapes.to_vec(), points: Vec::new() }
}

/// A sheet whose map shows 3.6 km × 3.6 km around `CENTRE` (wider than the 1 km radius).
fn wide_sheet() -> [f64; 4] {
    [CENTRE[0] - 1800.0, CENTRE[1] - 1800.0, CENTRE[0] + 1800.0, CENTRE[1] + 1800.0]
}

fn listed(numbered: &[Numbered]) -> Vec<(usize, &str, u32)> {
    numbered.iter().map(|site| (site.layer, site.name.as_str(), site.number)).collect()
}

fn inside(at: [f64; 2], shape: &PolygonRings) -> bool {
    let (xs, ys) = (shape[0].iter().map(|p| p[0]), shape[0].iter().map(|p| p[1]));
    let (min_x, max_x) = (xs.clone().fold(f64::MAX, f64::min), xs.fold(f64::MIN, f64::max));
    let (min_y, max_y) = (ys.clone().fold(f64::MAX, f64::min), ys.fold(f64::MIN, f64::max));
    (min_x..=max_x).contains(&at[0]) && (min_y..=max_y).contains(&at[1])
}

/// Only sites within 1 km (1,000 m) of the 100 m survey area (edge at ±50 m -> boundary at ±1,050 m)
/// AND inside `sheet_box` get a number and a legend row (owner decision 2026-12-23).
#[test]
fn sites_within_1km_of_survey_are_numbered_and_farther_sites_are_excluded() {
    let (small, large) = (square(300.0, 0.0, 40.0), square(380.0, 0.0, 80.0));
    let designated = [
        site("나 고분", &[square(0.0, 0.0, 60.0)]),
        site(" 가 산성 ", &[small]),
        site("가 산성", std::slice::from_ref(&large)),
        site("", &[square(-300.0, 0.0, 40.0)]),
        // 900 m from centre (850 m from survey edge) -> inside 1 km radius!
        site("가까운 사지", &[square(900.0, 0.0, 40.0)]),
        // 1,250 m from centre (1,180 m from survey edge) -> inside 3.6 km sheet, outside 1 km radius!
        site("반경밖 유적", &[square(1250.0, 0.0, 40.0)]),
    ];
    let provincial = [site("다 요지", &[square(0.0, 200.0, 40.0)])];
    let buried = [site("가 유물산포지", &[square(100.0, -200.0, 40.0)])];
    let layers = [
        SheetLayer { kind: "지정유산", epsg: 5187, sites: &designated },
        SheetLayer { kind: "지정유산", epsg: 5187, sites: &provincial },
        SheetLayer { kind: "매장유산유존지역", epsg: 5187, sites: &buried },
    ];
    let area = numbered_area(&survey_wkt(), wide_sheet()).unwrap().expect("1 km area");

    let numbered = number_sites(&layers, &area, 5187).unwrap();
    assert_eq!(listed(&numbered), [(0, "가 산성", 1), (0, "가까운 사지", 2), (0, "나 고분", 3), (0, "무명", 4), (1, "다 요지", 5), (2, "가 유물산포지", 1)]);
    assert!(inside(numbered[0].at, &large), "number of two-piece site stands on larger piece: {:?}", numbered[0].at);
    assert_eq!((numbered[0].pieces.len(), numbered[2].pieces.len()), (2, 1));
    let ground: f64 = [0, 2].into_iter().map(|i| strata_engine::polygons_area(&numbered[i].pieces).unwrap()).sum();
    assert!((ground - (40.0 * 40.0 + 80.0 * 80.0 + 60.0 * 60.0)).abs() < 1e-6, "{ground}");
    assert_eq!((NUMBERED_NEAR_M, UNNAMED), (1_000.0, "무명"));
}

/// A site straddling the 1 km buffer edge is numbered on its portion inside the 1 km neighbourhood;
/// a sheet outside the 1 km neighbourhood yields `None`.
#[test]
fn the_number_stands_on_the_part_inside_1km_and_sheet() {
    // 100 m survey square ends at +50 m, so 1 km buffer ends at +1,050 m (within 2.14 m chord tolerance).
    let over = [site("걸친 유적", &[square(1100.0, 0.0, 200.0)]), site("가까운 유적", &[square(-200.0, 0.0, 40.0)])];
    let layers = [SheetLayer { kind: "문화유적분포지도", epsg: 5187, sites: &over }];
    let area = numbered_area(&survey_wkt(), wide_sheet()).unwrap().expect("area");
    let numbered = number_sites(&layers, &area, 5187).unwrap();
    assert_eq!(listed(&numbered), [(0, "가까운 유적", 1), (0, "걸친 유적", 2)]);
    assert!(numbered[1].at[0] - CENTRE[0] <= 1050.5 && numbered[1].at[0] - CENTRE[0] >= 999.5, "{:?}", numbered[1].at);

    let narrow = [CENTRE[0] - 100.0, CENTRE[1] - 100.0, CENTRE[0] + 100.0, CENTRE[1] + 100.0];
    let on_narrow = numbered_area(&survey_wkt(), narrow).unwrap().expect("area");
    assert!(number_sites(&layers, &on_narrow, 5187).unwrap().is_empty(), "both sites lie off this narrow sheet");

    let far = [CENTRE[0] + 5000.0, CENTRE[1], CENTRE[0] + 6000.0, CENTRE[1] + 1000.0];
    assert!(numbered_area(&survey_wkt(), far).unwrap().is_none(), "sheet far from survey has no 1 km overlap");
}

/// Without a drawn survey area, every site inside `sheet_box` is numbered; degenerate boxes return `None`.
#[test]
fn without_survey_area_whole_sheet_is_numbered_and_degenerate_boxes_return_none() {
    let far_site = square(5500.0, 500.0, 60.0);
    let sites = [site("원거리 유적", &[far_site]), site("나 고분", &[square(0.0, 0.0, 60.0)])];
    let layers = [SheetLayer { kind: "지정유산", epsg: 5187, sites: &sites }];
    let far = [CENTRE[0] + 5000.0, CENTRE[1], CENTRE[0] + 6000.0, CENTRE[1] + 1000.0];
    let on_far = numbered_area(&[], far).unwrap().expect("whole sheet fallback");
    assert_eq!(listed(&number_sites(&layers, &on_far, 5187).unwrap()), [(0, "원거리 유적", 1)]);
    assert!(numbered_area(&[], [100.0, 100.0, 100.0, 200.0]).unwrap().is_none());
    assert!(numbered_area(&[], [f64::NAN, 0.0, 10.0, 10.0]).unwrap().is_none());
}

/// Layers stored in EPSG:5179 are tested in 5179 and returned in work CRS (EPSG:5187).
#[test]
fn a_layer_in_another_crs_is_numbered_within_1km() {
    let to_file = Transformer::new(5187, 5179).unwrap();
    let shape = square(100.0, 100.0, 60.0);
    let in_file: PolygonRings = shape.iter().map(|ring| to_file.transform_all(ring).unwrap()).collect();
    let near_900 = square(900.0, 0.0, 40.0).iter().map(|ring| to_file.transform_all(ring).unwrap()).collect();
    let beyond_1km = square(1250.0, 0.0, 40.0).iter().map(|ring| to_file.transform_all(ring).unwrap()).collect();
    let sites = [site("가 고분", &[in_file]), site("구백미터 사지", &[near_900]), site("일킬로밖 유적", &[beyond_1km])];
    let layers = [SheetLayer { kind: "지정유산", epsg: 5179, sites: &sites }];
    let area = numbered_area(&survey_wkt(), wide_sheet()).unwrap().expect("area");
    let numbered = number_sites(&layers, &area, 5187).unwrap();
    assert_eq!(listed(&numbered), [(0, "가 고분", 1), (0, "구백미터 사지", 2)]);
    assert!(inside(numbered[0].at, &shape), "{:?}", numbered[0].at);
    let ground = &numbered[0].pieces;
    assert_eq!(ground.len(), 1);
    assert!((strata_engine::polygons_area(ground).unwrap() - 3600.0).abs() < 1.0);
}

#[test]
fn the_sites_of_a_layer_are_read_from_its_copy() {
    use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("designated_heritage-00.gpkg");
    let layout = TableLayout { table: crate::heritage::TABLE, epsg: 5179, kind: ShapeKind::Polygons, columns: &[(crate::heritage::NAME_COLUMN, ColumnKind::Text), (crate::heritage::CODE_COLUMN, ColumnKind::Text)] };
    let (one, two) = (square(0.0, 0.0, 60.0), square(300.0, 0.0, 40.0));
    let rows = vec![
        Row { shapes: Shapes::Polygons(vec![one.clone(), two.clone()]), cells: vec![Cell::Text("가 산성".to_owned()), Cell::Text("A-1".to_owned())] },
        Row { shapes: Shapes::Polygons(vec![two.clone()]), cells: vec![Cell::Null, Cell::Null] },
    ];
    write_new_table(&copy, &layout, &mut rows.into_iter()).unwrap();

    let (epsg, sites) = read_sites(&copy).unwrap();
    assert_eq!((epsg, sites.len()), (5179, 2));
    assert_eq!((sites[0].name.as_str(), sites[0].polygons.len()), ("가 산성", 2));
    assert_eq!(sites[0].polygons[0], one);
    assert_eq!((sites[1].name.as_str(), &sites[1].polygons), ("", &vec![two]));
    assert!(read_sites(&dir.path().join("없음.gpkg")).is_err());
}

/// Point heritage layers within 1 km are numbered; points beyond 1 km are excluded even inside `sheet_box`.
#[test]
fn point_heritage_sites_are_numbered_within_1km_only() {
    use strata_engine::{write_new_table, Cell, ColumnKind, Row, ShapeKind, Shapes, TableLayout};
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("heritage_points.gpkg");
    let layout = TableLayout { table: crate::heritage::TABLE, epsg: 5187, kind: ShapeKind::Points, columns: &[(crate::heritage::NAME_COLUMN, ColumnKind::Text)] };
    let near_pt = [CENTRE[0] + 120.0, CENTRE[1] - 40.0];
    let within_1km_pt = [CENTRE[0] + 900.0, CENTRE[1]];
    let beyond_1km_pt = [CENTRE[0] + 1250.0, CENTRE[1]];
    let rows = vec![
        Row { shapes: Shapes::Points(vec![near_pt]), cells: vec![Cell::Text("점 유적".to_owned())] },
        Row { shapes: Shapes::Points(vec![within_1km_pt]), cells: vec![Cell::Text("구백미터 점".to_owned())] },
        Row { shapes: Shapes::Points(vec![beyond_1km_pt]), cells: vec![Cell::Text("일킬로밖 점".to_owned())] },
    ];
    write_new_table(&copy, &layout, &mut rows.into_iter()).unwrap();
    let (epsg, sites) = read_sites(&copy).unwrap();
    let layers = [SheetLayer { kind: "지정유산", epsg, sites: &sites }];
    let area = numbered_area(&survey_wkt(), wide_sheet()).unwrap().expect("area");
    let numbered = number_sites(&layers, &area, 5187).unwrap();
    assert_eq!(listed(&numbered), [(0, "구백미터 점", 1), (0, "점 유적", 2)]);
    assert_eq!((numbered[0].at, numbered[1].at), (within_1km_pt, near_pt));
    assert!(numbered[0].pieces.is_empty());
}
