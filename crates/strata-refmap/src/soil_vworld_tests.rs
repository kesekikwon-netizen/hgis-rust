//! Unit tests for VWorld Data API 2.0 soil topic fetcher & palette (`soil_vworld.rs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;
use strata_engine::{read_table, Cell, Scope};

use super::{prepare, prepare_dep, prepare_dra, prepare_forest, prepare_stn, prepare_tex};
use crate::soil_vworld_palette::{SoilTopic, COLOUR_COLUMN, LABEL_COLUMN, LEGEND_COLUMN, RANK_COLUMN};
use crate::transfer::{Request, Stopped, TransferFailure, Why};

fn daegu_scope() -> Scope {
    // 2 km square around Daegu (EPSG:5186) -> lon ~128.65, lat ~35.88
    Scope::around(
        &["POLYGON ((348000 365000, 350000 365000, 350000 367000, 348000 367000, 348000 365000))".to_owned()],
        1000.0,
    )
    .unwrap()
    .unwrap()
}

fn wgs84_square(lon: f64, lat: f64, half_deg: f64) -> serde_json::Value {
    json!({
        "type": "Polygon",
        "coordinates": [[
            [lon - half_deg, lat - half_deg],
            [lon + half_deg, lat - half_deg],
            [lon + half_deg, lat + half_deg],
            [lon - half_deg, lat + half_deg],
            [lon - half_deg, lat - half_deg]
        ]]
    })
}

fn vworld_ok(features: serde_json::Value, total_pages: serde_json::Value, crs: serde_json::Value) -> Vec<u8> {
    json!({
        "response": {
            "status": "OK",
            "page": { "total": total_pages, "current": "1", "size": "1000" },
            "record": { "total": "2", "current": "2" },
            "result": {
                "featureCollection": {
                    "type": "FeatureCollection",
                    "crs": crs,
                    "features": features
                }
            }
        }
    })
    .to_string()
    .into_bytes()
}

#[test]
fn all_five_vworld_topics_parse_and_write_self_describing_legends() {
    let scope = daegu_scope();
    let dir = tempfile::tempdir().unwrap();
    type TopicPrepare = fn(&Scope, &std::path::Path, &str, crate::transfer::Download<'_>, &dyn Fn() -> bool) -> Result<crate::transfer::Prepared, Stopped>;
    let cases: &[(SoilTopic, TopicPrepare, serde_json::Value, &str, &str)] = &[
        (SoilTopic::Dra, prepare_dra, json!({"code_dc": "02", "label": "양호"}), "배수등급: 양호", "양호"),
        (SoilTopic::Dep, prepare_dep, json!({"code_ad": "4", "label": "100초과"}), "유효토심: 100초과", "100초과"),
        (SoilTopic::Tex, prepare_tex, json!({"code_st": "5", "label": "미사식양질"}), "심토토성: 미사식양질", "미사식양질"),
        (SoilTopic::Stn, prepare_stn, json!({"code_sg": "1", "label": "10미만"}), "자갈함량: 10미만", "10미만"),
        (SoilTopic::Forest, prepare_forest, json!({"toyanghyun": "B1", "name": "갈색건조산림토양"}), "갈색건조산림토양 (B1)", "B1"),
    ];
    for &(topic, runner, ref props, expected_legend, expected_label) in cases {
        let req_path = dir.path().join(topic.file_name());
        let body = vworld_ok(
            json!([
                { "id": "f1", "type": "Feature", "geometry": wgs84_square(128.64, 35.875, 0.03), "properties": props },
                { "id": "f_null", "type": "Feature", "geometry": null, "properties": props }
            ]),
            json!("1"),
            serde_json::Value::Null, // tests `"crs": null` defaulting to 4326
        );
        let dl = |req: &Request| -> Result<Vec<u8>, TransferFailure> {
            assert!(req.url.contains(topic.dataset_id()), "url missing dataset: {}", req.url);
            assert_eq!(req.referer, Some("https://localhost"));
            Ok(body.clone())
        };
        let prepared = runner(&scope, &req_path, "FAKE_TEST_KEY", &dl, &|| false).unwrap();
        assert_eq!(prepared.rows, 1);
        let mut seen = Vec::new();
        read_table(&prepared.gpkg, topic.table(), &[LEGEND_COLUMN, LABEL_COLUMN, COLOUR_COLUMN, RANK_COLUMN], &mut |row| {
            let leg = match &row.cells[0] { Cell::Text(s) => s.clone(), _ => String::new() };
            let lbl = match &row.cells[1] { Cell::Text(s) => s.clone(), _ => String::new() };
            let col = match &row.cells[2] { Cell::Text(s) => s.clone(), _ => String::new() };
            seen.push((leg, lbl, col));
            true
        })
        .unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, expected_legend);
        assert_eq!(seen[0].1, expected_label);
        assert!(seen[0].2.starts_with('#') && seen[0].2.len() == 7);
    }
}

#[test]
fn multipage_string_total_deduplicates_and_not_found_returns_no_data() {
    let scope = daegu_scope();
    let dir = tempfile::tempdir().unwrap();
    let req_path = dir.path().join(SoilTopic::Dra.file_name());
    let calls = AtomicUsize::new(0);
    let dl = |req: &Request| -> Result<Vec<u8>, TransferFailure> {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        if req.url.contains("page=1") {
            Ok(vworld_ok(
                json!([
                    { "id": "dup", "type": "Feature", "geometry": wgs84_square(128.64, 35.875, 0.02), "properties": {"code_dc": "02", "label": "양호"} }
                ]),
                json!("2"),
                json!({"type": "name", "properties": {"name": "EPSG:4326"}}),
            ))
        } else {
            assert!(n >= 1 && req.url.contains("page=2"));
            Ok(vworld_ok(
                json!([
                    { "id": "dup", "type": "Feature", "geometry": wgs84_square(128.64, 35.875, 0.02), "properties": {"code_dc": "02", "label": "양호"} },
                    { "id": "second", "type": "Feature", "geometry": wgs84_square(128.64, 35.875, 0.02), "properties": {"code_dc": "05", "label": "불량"} }
                ]),
                json!("2"),
                json!({"type": "name", "properties": {"name": "EPSG:4326"}}),
            ))
        }
    };
    let prepared = prepare(SoilTopic::Dra, &scope, &req_path, "FAKE_KEY", &dl, &|| false).unwrap();
    assert_eq!(prepared.rows, 2, "duplicate id across page 1 & 2 must collapse to 2 rows");

    let nf_dl = |_: &Request| -> Result<Vec<u8>, TransferFailure> {
        Ok(br#"{"response":{"status":"NOT_FOUND"}}"#.to_vec())
    };
    let err = prepare(SoilTopic::Forest, &scope, &dir.path().join("nf.gpkg"), "FAKE_KEY", &nf_dl, &|| false).unwrap_err();
    assert!(matches!(err, Stopped::Failed(Why::NoData, _)));
}

#[test]
fn invalid_key_after_retry_stays_key_refused_and_never_leaks_key() {
    let scope = daegu_scope();
    let dir = tempfile::tempdir().unwrap();
    let secret = "SUPER_SECRET_DEMO_KEY_999";
    let calls = AtomicUsize::new(0);
    let dl = |_: &Request| -> Result<Vec<u8>, TransferFailure> {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            // Transient network hiccup forces tiled_fetch requests > 1 before key rejection!
            return Err(TransferFailure::Network);
        }
        Ok(format!(r#"{{"response":{{"status":"ERROR","error":{{"code":"INVALID_KEY","text":"bad {secret}"}}}}}}"#).into_bytes())
    };
    let err = prepare(SoilTopic::Dra, &scope, &dir.path().join("k.gpkg"), secret, &dl, &|| false).unwrap_err();
    match err {
        Stopped::Failed(Why::KeyRefused, msg) => assert!(!msg.contains(secret), "key leaked: {msg}"),
        other => panic!("expected Why::KeyRefused, got {other:?}"),
    }
}

#[test]
fn too_many_pages_triggers_immediate_quarter_split_on_page_one() {
    let scope = daegu_scope();
    let dir = tempfile::tempdir().unwrap();
    let calls = AtomicUsize::new(0);
    let dl = |req: &Request| -> Result<Vec<u8>, TransferFailure> {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            assert!(req.url.contains("page=1"));
            return Ok(vworld_ok(
                json!([{ "id": "p0", "type": "Feature", "geometry": wgs84_square(128.64, 35.875, 0.02), "properties": {"label": "양호"} }]),
                json!("25"),
                serde_json::Value::Null,
            ));
        }
        if n == 1 {
            // Quarter 1 empty (NOT_FOUND); subsequent quarters return data.
            return Ok(br#"{"response":{"status":"NOT_FOUND"}}"#.to_vec());
        }
        Ok(vworld_ok(
            json!([{ "id": format!("q{n}"), "type": "Feature", "geometry": wgs84_square(128.64, 35.875, 0.02), "properties": {"label": "양호"} }]),
            json!("1"),
            json!({"type": "name", "properties": {"name": "EPSG:4326"}}),
        ))
    };
    let prepared = prepare(SoilTopic::Dra, &scope, &dir.path().join("split.gpkg"), "FAKE_KEY", &dl, &|| false).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 5, "1 root TooLarge + 4 quarters (zero wasted pages 2..10)");
    assert_eq!(prepared.rows, 3);
    let mut colors = BTreeMap::new();
    read_table(&prepared.gpkg, SoilTopic::Dra.table(), &[LEGEND_COLUMN, COLOUR_COLUMN], &mut |row| {
        if let (Cell::Text(leg), Cell::Text(col)) = (&row.cells[0], &row.cells[1]) {
            colors.insert(leg.clone(), col.clone());
        }
        true
    })
    .unwrap();
    assert_eq!(colors.get("배수등급: 양호").map(String::as_str), Some("#E9B872"));
}

#[test]
fn palette_guards_unclassified_silty_and_forest_legend_determinism_and_page2_not_found() {
    use crate::soil_vworld_palette::classify_feature;
    let stn_na = classify_feature(SoilTopic::Stn, json!({"label": "해당없음"}).as_object());
    assert_eq!((stn_na.ka_color.as_str(), stn_na.ka_rank), ("#C8C8C8", 99));

    let tex_silt = classify_feature(SoilTopic::Tex, json!({"label": "미사질양토"}).as_object());
    let tex_sand = classify_feature(SoilTopic::Tex, json!({"label": "사질"}).as_object());
    assert_ne!(tex_silt.ka_color, tex_sand.ka_color, "미사질양토 must not collide with 사질");

    let f1 = classify_feature(SoilTopic::Forest, json!({"toyanghyun": "B1", "name": "갈색건조산림토양 (B1)"}).as_object());
    let f2 = classify_feature(SoilTopic::Forest, json!({"toyanghyun": "", "name": "갈색건조산림토양 (B1)"}).as_object());
    assert_eq!(f1.ka_legend, f2.ka_legend);
    assert_eq!(f1.ka_color, f2.ka_color);
    assert_eq!(f1.ka_rank, f2.ka_rank);

    // page 2 NOT_FOUND while page.total == 2 must fail instead of silently truncating.
    let scope = daegu_scope();
    let dir = tempfile::tempdir().unwrap();
    let dl = |req: &Request| -> Result<Vec<u8>, TransferFailure> {
        if req.url.contains("page=1") {
            Ok(vworld_ok(
                json!([{ "id": "p1", "type": "Feature", "geometry": wgs84_square(128.64, 35.875, 0.02), "properties": {"label": "양호"} }]),
                json!("2"),
                serde_json::Value::Null,
            ))
        } else {
            Ok(br#"{"response":{"status":"NOT_FOUND"}}"#.to_vec())
        }
    };
    let err = prepare(SoilTopic::Dra, &scope, &dir.path().join("trunc.gpkg"), "FAKE_KEY", &dl, &|| false).unwrap_err();
    assert!(matches!(err, Stopped::Failed(Why::Service, _)));
}
