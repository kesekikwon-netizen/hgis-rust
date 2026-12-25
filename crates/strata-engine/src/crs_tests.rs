//! PROJ 변환이 C++ 앱과 같은 엔진(OSGeo4W GDAL 3.14 gdaltransform = PROJ 9.8.1)과 1 mm 안에서 같은지.
//! 기준값: docs/senior/ref-files/proj-grid-reference.txt(hgis-2e 가 gdaltransform 으로 만든 값) —
//! 제주·서울·demo·대전·대구·경주·부산·강릉·울릉·독도·백령. EPSG:4326 은 x = 경도, y = 위도.

use super::Transformer;

const MM: f64 = 0.001;

/// (경도, 위도) → 각 좌표계 값.
const LONLAT: [[f64; 2]; 11] = [
    [126.5, 33.4],
    [126.98, 37.57],
    [127.0, 36.6488],
    [127.38, 36.35],
    [128.6, 35.87],
    [129.21, 35.84],
    [129.08, 35.18],
    [128.9, 37.75],
    [130.9, 37.5],
    [131.87, 37.24],
    [124.7, 37.97],
];

const TO_5186: [[f64; 2]; 11] = [
    [153485.142441985, 89724.9601192248],
    [198233.143346791, 552273.450240195],
    [200000.0, 450038.762150478],
    [234110.241933667, 416948.483426426],
    [344504.233177463, 364802.561015312],
    [399679.174646332, 362546.947488095],
    [389476.75242884, 289046.522876248],
    [367454.370369666, 573951.645671042],
    [544928.73648714, 551656.833054849],
    [632260.83649225, 526780.490055494],
    [-2110.24608945296, 599166.69832864],
];

const TO_5187: [[f64; 2]; 11] = [
    [-32602.4196883833, 92407.7730748908],
    [21537.904715505, 554191.863900503],
    [21150.7137288078, 451902.453730593],
    [54577.1576486295, 418100.172384422],
    [163875.333339473, 363694.025830347],
    [218972.560899364, 360311.806427369],
    [207287.025593735, 287067.413861108],
    [191187.019437328, 572256.180174941],
    [368016.392127359, 546200.375629784],
    [454687.094022007, 519510.114886965],
    [-177920.257305847, 605404.411838831],
];

const TO_5179: [[f64; 2]; 11] = [
    [907006.090367148, 1490264.14416413],
    [954079.939226866, 1952419.40964335],
    [955308.031442577, 1850215.1487777],
    [989232.674648759, 1816961.36905388],
    [1099304.77002061, 1764273.28909203],
    [1154436.21801268, 1761736.95459414],
    [1143867.3541216, 1688332.70625678],
    [1123335.46369552, 1973185.18080337],
    [1300572.30654013, 1949958.98470721],
    [1387701.27236886, 1924639.11506599],
    [754043.359005277, 2000370.66664806],
];

const TO_3857: [[f64; 2]; 11] = [
    [14081915.5853491, 3948518.42709939],
    [14135348.9409299, 4518858.06263996],
    [14137575.3307457, 4390266.44059469],
    [14179876.7372472, 4348888.32129858],
    [14315686.516015, 4282748.28480013],
    [14383591.4053989, 4278627.89385066],
    [14369119.8715958, 4188369.40949815],
    [14349082.363253, 4544169.14664544],
    [14571721.3448395, 4509031.39307665],
    [14679701.250909, 4472612.698469],
    [13881540.5019212, 4575188.68543462],
];

/// 투영 좌표계 사이(gdaltransform 의 짝).
const PAIRS: [(u32, u32, [f64; 2], [f64; 2]); 13] = [
    (5186, 5187, [200050.0, 450040.0], [21200.748364012, 451902.649385984]),
    (5186, 5187, [200000.0, 450000.0], [21149.9056088904, 451863.684731702]),
    (5186, 5187, [150000.0, 550000.0], [-26756.7027427959, 552944.961014272]),
    (5186, 5187, [300000.0, 300000.0], [118070.537473072, 299817.768098256]),
    (5187, 5186, [21200.748, 451902.651], [200049.999602587, 450040.001605448]),
    (5187, 5186, [200000.0, 300000.0], [381927.475856416, 301835.117319721]),
    (5187, 5186, [250000.0, 400000.0], [429901.814877012, 402886.223764258]),
    (5186, 5179, [200050.0, 450040.0], [955358.018439068, 1850216.1257899]),
    (5186, 5179, [150000.0, 550000.0], [905852.164807894, 1950403.29019038]),
    (5174, 5186, [200000.0, 450000.0], [200069.633100671, 550305.22053531]),
    (5174, 5186, [196000.0, 446000.0], [196069.730194632, 546305.188925961]),
    // 거꾸로도 같은 값으로 돌아오는지(5187 -> 5186 은 위에 gdaltransform 값).
    (5187, 5186, [21200.748364012, 451902.649385984], [200050.0, 450040.0]),
    (5179, 5186, [955358.018439068, 1850216.1257899], [200050.0, 450040.0]),
];

fn check(from: u32, to: u32, src: [f64; 2], want: [f64; 2], worst: &mut f64) {
    let t = Transformer::new(from, to).expect("transformer");
    let got = t.transform(src).expect("transform");
    let err = (got[0] - want[0]).hypot(got[1] - want[1]);
    *worst = worst.max(err);
    assert!(err <= MM, "EPSG:{from}->{to} {src:?} -> {got:?}, gdaltransform {want:?}, error {err:.6} m");
}

/// 경위도 → 5186·5187·5179·3857, 한반도 11곳.
#[test]
fn lonlat_to_korean_crs_matches_gdaltransform_within_1_mm() {
    let mut worst = 0.0_f64;
    for (to, table) in [(5186, TO_5186), (5187, TO_5187), (5179, TO_5179), (3857, TO_3857)] {
        for (src, want) in LONLAT.iter().zip(table) {
            check(4326, to, *src, want, &mut worst);
        }
    }
    eprintln!("4326 -> projected: max error {worst:.9} m");
}

/// 투영 좌표계 사이(5186 ↔ 5187 ↔ 5179, Bessel 5174 → 5186 측지계 변환 포함).
#[test]
fn projected_pairs_match_gdaltransform_within_1_mm() {
    let mut worst = 0.0_f64;
    for (from, to, src, want) in PAIRS {
        check(from, to, src, want, &mut worst);
    }
    eprintln!("projected pairs: max error {worst:.9} m");
}

/// proj.db 파일이 어디에도 없어도(빈 `PROJ_DATA` 폴더) 실행 파일 안의 proj.db 로 변환한다 — OSGeo4W 없는
/// PC. 환경 변수가 다른 시험과 섞이지 않게 이 시험 파일을 자식 프로세스로 다시 돌린다.
#[test]
fn embedded_proj_db_works_without_any_proj_data_folder() {
    let empty = tempfile::tempdir().expect("temp dir");
    let out = std::process::Command::new(std::env::current_exe().expect("test exe"))
        .args(["--exact", "crs::tests::projected_pairs_match_gdaltransform_within_1_mm", "--nocapture"])
        .env("PROJ_DATA", empty.path())
        .env("PROJ_DEBUG", "3")
        .output()
        .expect("run child");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "child failed:\n{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "child did not run the test:\n{stdout}");
    assert!(stderr.contains("proj.db) - failed"), "PROJ found a proj.db file instead:\n{stderr}");
}

/// 같은 변환기로 여러 점을 한 번에.
#[test]
fn transform_all_keeps_order() {
    let t = Transformer::new(4326, 5186).expect("transformer");
    let got = t.transform_all(&LONLAT).expect("all");
    for (g, w) in got.iter().zip(TO_5186) {
        assert!((g[0] - w[0]).hypot(g[1] - w[1]) <= MM);
    }
    assert!(Transformer::new(4326, 999_999).is_err(), "unknown EPSG code");
}

/// The area of use of the Korean belts as the EPSG data has it (read from the PROJ data of OSGeo4W with
/// gdalsrsinfo on 2026-11-15: `BBOX[south, west, north, east]`). The Jeju belt 5182 covers the island only,
/// which is what keeps its 550 km origin off mainland sheets (`TopographicSourceCrs.cpp:279-281`).
#[test]
fn the_area_of_use_is_the_one_of_the_epsg_data() {
    for (epsg, wanted) in [
        (5187, [128.0, 34.49, 129.65, 38.64]),
        (5183, [128.0, 34.49, 129.65, 38.64]),
        (5186, [126.0, 33.14, 128.0, 38.33]),
        (5181, [126.0, 33.96, 128.0, 38.33]),
        (5182, [126.09, 33.14, 127.01, 33.61]),
        (5185, [124.53, 33.99, 126.0, 38.04]),
        (5188, [130.71, 37.39, 131.01, 37.62]),
    ] {
        let area = super::area_of_use(epsg).expect("known").expect("an area");
        for (got, want) in area.iter().zip(wanted) {
            assert!((got - want).abs() < 1e-6, "EPSG:{epsg}: {area:?}");
        }
    }
    assert!(super::area_of_use(999_999).is_err());
}

#[test]
fn cached_transformer_matches_uncached_exactly_across_korean_crs() {
    let cases: &[(u32, u32, [f64; 2])] = &[
        (4326, 5186, LONLAT[0]),
        (4326, 5187, LONLAT[2]),
        (4326, 5179, LONLAT[5]),
        (5186, 5187, [200_050.0, 450_040.0]),
        (5187, 5179, [21_200.748, 451_902.651]),
        (5179, 5186, [955_358.018, 1_850_216.126]),
    ];
    for &(from, to, pt) in cases {
        let direct = proj::ProjBuilder::new()
            .proj_known_crs(&format!("EPSG:{from}"), &format!("EPSG:{to}"), None)
            .expect("direct proj")
            .convert((pt[0], pt[1]))
            .expect("direct convert");
        let t1 = Transformer::new(from, to).expect("first");
        let t2 = Transformer::new(from, to).expect("second");
        let got1 = t1.transform(pt).expect("t1");
        let got2 = t2.transform(pt).expect("t2");
        assert_eq!(got1, [direct.0, direct.1], "EPSG:{from}->{to} first mismatch");
        assert_eq!(got2, [direct.0, direct.1], "EPSG:{from}->{to} cached mismatch");
    }
}

#[test]
fn same_epsg_pair_hits_thread_local_cache_and_distinct_pairs_stay_separate() {
    let a1 = Transformer::new(4326, 5186).expect("4326->5186 #1");
    let a2 = Transformer::new(4326, 5186).expect("4326->5186 #2");
    let b = Transformer::new(4326, 5187).expect("4326->5187");
    let c = Transformer::new(5186, 5179).expect("5186->5179");
    assert!(a1.same_cached_proj(&a2), "same pair must hit thread-local cache");
    assert!(!a1.same_cached_proj(&b), "distinct pair must have independent cache slot");
    assert!(!a1.same_cached_proj(&c), "distinct pair must have independent cache slot");
    assert!(super::cached_pair_count() >= 3);
}

#[test]
fn invalid_epsg_returns_err_and_does_not_pollute_cache() {
    let _ = Transformer::new(4326, 5186).expect("valid seed");
    let before = super::cached_pair_count();
    assert!(Transformer::new(4326, 999_999).is_err());
    assert!(Transformer::new(999_999, 5187).is_err());
    assert_eq!(super::cached_pair_count(), before, "errors must not pollute cache");
    let after = Transformer::new(4326, 5186).expect("still valid");
    let pt = after.transform(LONLAT[2]).expect("transform");
    assert!((pt[0] - TO_5186[2][0]).hypot(pt[1] - TO_5186[2][1]) <= MM);
}

#[test]
fn clear_thread_transformer_cache_empties_current_thread_and_allows_reuse() {
    let _ = Transformer::new(4326, 5186).expect("4326->5186");
    let _ = Transformer::new(4326, 5187).expect("4326->5187");
    assert!(super::cached_pair_count() >= 2);
    super::clear_thread_transformer_cache();
    assert_eq!(super::cached_pair_count(), 0);
    let rebuilt = Transformer::new(4326, 5186).expect("rebuilt 4326->5186");
    let pt = rebuilt.transform(LONLAT[0]).expect("transform");
    assert!((pt[0] - TO_5186[0][0]).hypot(pt[1] - TO_5186[0][1]) <= MM);
    assert_eq!(super::cached_pair_count(), 1);
}
