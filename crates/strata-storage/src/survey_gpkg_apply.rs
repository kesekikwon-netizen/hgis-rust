//! 세대 사본에 편집 쓰기 — C++ persistWorkspace 의 「레이어 편집을 세대 파일에 쓴다」
//! (`SurveyStorage.cpp:893-945`).
//!
//! 열었을 때(기준)와 지금 메모리를 비교해 다른 것만 쓴다: 바뀐 행은 바뀐 칸만, 새 행은 넣고,
//! 기준에 있었는데 없어진 행은 지운다. 기준에 없던 행(다른 곳에서 더한 행)은 건드리지 않는다.
//! 같은 편집을 GDAL 이 할 때처럼 쓴 표의 gpkg_contents 범위를 넓히고 last_change 를 새로 적는다.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection};

use crate::edit_buffer::FeatureRecord;
use crate::gpkg_wkt::wkt_to_parts;
use crate::survey_gpkg_read::SurveyFileTable;
use crate::wkb_codec::encode_gpkg_wkb;

fn q(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

struct TableInfo {
    fid: String,
    geom: Option<String>,
    /// (항목 이름, 선언 형식) — fid·도형 칸은 뺀다.
    cols: Vec<(String, String)>,
}

fn table_info(conn: &Connection, table: &str) -> Result<TableInfo, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT name, type, pk FROM pragma_table_info('{}')", table.replace('\'', "''")))
        .map_err(|e| e.to_string())?;
    let all: Vec<(String, String, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let geom: Option<String> = conn
        .query_row("SELECT column_name FROM gpkg_geometry_columns WHERE table_name = ?1", [table], |r| r.get(0))
        .ok();
    let fid = all.iter().find(|c| c.2 == 1).map(|c| c.0.clone()).ok_or("표에 기본 키가 없습니다")?;
    let cols = all
        .into_iter()
        .filter(|c| c.0 != fid && Some(&c.0) != geom.as_ref())
        .map(|c| (c.0, c.1))
        .collect();
    Ok(TableInfo { fid, geom, cols })
}

/// 속성 글을 칸 형식대로 넣을 값으로(REAL·INTEGER 칸은 숫자로 읽히면 숫자). 없는 칸이면 오류.
fn attr_value(info: &TableInfo, key: &str, value: Option<&String>) -> Result<Value, String> {
    let (_, ty) = info.cols.iter().find(|(n, _)| n == key).ok_or_else(|| format!("{key} 항목이 표에 없습니다"))?;
    let ty = ty.to_ascii_uppercase();
    Ok(match value {
        None => Value::Null,
        Some(s) if ty.contains("INT") => s.parse::<i64>().map_or_else(|_| Value::Text(s.clone()), Value::Integer),
        Some(s) if ty.contains("REAL") || ty.contains("DOUB") || ty.contains("FLOA") => {
            s.parse::<f64>().map_or_else(|_| Value::Text(s.clone()), Value::Real)
        }
        Some(s) => Value::Text(s.clone()),
    })
}

/// 도형 WKT 를 저장할 GPKG 도형들로(다중 도형은 조각마다). 빈 글이면 NULL 하나.
fn geometry_blobs(f: &FeatureRecord, srs_id: i32, env: &mut Option<[f64; 4]>) -> Result<Vec<Value>, String> {
    if f.wkt_geom.is_empty() {
        return Ok(vec![Value::Null]);
    }
    let parts = wkt_to_parts(&f.wkt_geom)?;
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let e = part.envelope_xy();
        *env = Some(env.map_or(e, |o| [o[0].min(e[0]), o[1].max(e[1]), o[2].min(e[2]), o[3].max(e[3])]));
        out.push(Value::Blob(encode_gpkg_wkb(srs_id, &part)));
    }
    Ok(out)
}

fn insert(conn: &Connection, t: &str, info: &TableInfo, fid: Option<i64>, geom: Value, attrs: &BTreeMap<String, String>) -> Result<(), String> {
    let mut names = Vec::new();
    let mut values = Vec::new();
    if let Some(fid) = fid {
        names.push(q(&info.fid));
        values.push(Value::Integer(fid));
    }
    if let Some(g) = &info.geom {
        names.push(q(g));
        values.push(geom);
    }
    for (k, v) in attrs {
        names.push(q(k));
        values.push(attr_value(info, k, Some(v))?);
    }
    let marks = vec!["?"; values.len()].join(", ");
    conn.execute(&format!("INSERT INTO {} ({}) VALUES ({marks})", q(t), names.join(", ")), params_from_iter(values))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool, String> {
    let n: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(n > 0)
}

fn ensure_srs_row(conn: &Connection, srs_id: u32) -> Result<(), String> {
    let has: i64 = conn
        .query_row("SELECT count(*) FROM gpkg_spatial_ref_sys WHERE srs_id = ?1", [srs_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if has > 0 {
        return Ok(());
    }
    let (name, wkt) = match srs_id {
        5186 => ("KGD2002 / Central Belt 2010", crate::survey_gpkg_ddl::WKT_5186),
        5187 => ("KGD2002 / East Belt 2010", crate::survey_gpkg_ddl::WKT_5187),
        _ => return Err(format!("알 수 없는 좌표계 EPSG:{srs_id} 입니다.")),
    };
    conn.execute(
        "INSERT INTO gpkg_spatial_ref_sys VALUES (?1, ?2, 'EPSG', ?2, ?3, NULL)",
        rusqlite::params![name, srs_id, wkt],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

fn create_missing_table(conn: &Connection, t: &SurveyFileTable) -> Result<(), String> {
    let srs_id = u32::try_from(t.srs_id).ok().filter(|&s| s > 0).ok_or_else(|| format!("알 수 없는 좌표계 EPSG:{}", t.srs_id))?;
    ensure_srs_row(conn, srs_id)?;
    let has_ext = table_exists(conn, "gpkg_extensions")?;
    let has_ogr = table_exists(conn, "gpkg_ogr_contents")?;
    let geom = if t.geometry_type.is_empty() { "POLYGON" } else { t.geometry_type.as_str() };
    let mut cols = String::new();
    for (name, ty) in &t.columns {
        if name.eq_ignore_ascii_case("fid") || name.eq_ignore_ascii_case("geom") || name.eq_ignore_ascii_case("geometry") {
            continue;
        }
        let upper = ty.to_ascii_uppercase();
        let decl = if upper.contains("REAL") || upper.contains("DOUB") || upper.contains("FLOA") {
            "REAL"
        } else if upper.contains("INT") {
            "INTEGER"
        } else {
            "TEXT"
        };
        cols.push_str(&format!(", {} {decl}", q(name)));
    }
    let tbl_q = q(&t.table);
    let tbl_lit = t.table.replace('\'', "''");
    let g = format!("rtree_{}_geom", t.table);
    let g_q = q(&g);
    let ins = r#"VALUES (NEW."fid",ST_MinX(NEW."geom"), ST_MaxX(NEW."geom"),ST_MinY(NEW."geom"), ST_MaxY(NEW."geom"));"#;
    let mut sql = format!(
        "CREATE TABLE {tbl_q} (\"fid\" INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, \"geom\" {geom}{cols});\n\
         INSERT INTO gpkg_contents (table_name, data_type, identifier, description, srs_id) VALUES ('{tbl_lit}', 'features', '{tbl_lit}', '', {srs_id});\n\
         INSERT INTO gpkg_geometry_columns VALUES ('{tbl_lit}', 'geom', '{geom}', {srs_id}, 0, 0);\n"
    );
    if !has_ext {
        sql.push_str(crate::survey_gpkg_ddl::GPKG_EXTENSIONS_DDL);
    }
    sql.push_str(&format!(
        "INSERT INTO gpkg_extensions VALUES ('{tbl_lit}', 'geom', 'gpkg_rtree_index', 'http://www.geopackage.org/spec120/#extension_rtree', 'write-only');\n\
         CREATE VIRTUAL TABLE {g_q} USING rtree(id, minx, maxx, miny, maxy);\n\
         CREATE TRIGGER {} AFTER INSERT ON {tbl_q} WHEN (new.\"geom\" NOT NULL AND NOT ST_IsEmpty(NEW.\"geom\")) BEGIN INSERT OR REPLACE INTO {g_q} {ins} END;\n\
         CREATE TRIGGER {} AFTER UPDATE OF \"geom\" ON {tbl_q} WHEN OLD.\"fid\" = NEW.\"fid\" AND (NEW.\"geom\" NOTNULL AND NOT ST_IsEmpty(NEW.\"geom\")) AND (OLD.\"geom\" NOTNULL AND NOT ST_IsEmpty(OLD.\"geom\")) BEGIN UPDATE {g_q} SET minx = ST_MinX(NEW.\"geom\"), maxx = ST_MaxX(NEW.\"geom\"),miny = ST_MinY(NEW.\"geom\"), maxy = ST_MaxY(NEW.\"geom\") WHERE id = NEW.\"fid\";END;\n\
         CREATE TRIGGER {} AFTER UPDATE OF \"geom\" ON {tbl_q} WHEN OLD.\"fid\" = NEW.\"fid\" AND (NEW.\"geom\" NOTNULL AND NOT ST_IsEmpty(NEW.\"geom\")) AND (OLD.\"geom\" ISNULL OR ST_IsEmpty(OLD.\"geom\")) BEGIN INSERT INTO {g_q} {ins} END;\n\
         CREATE TRIGGER {} AFTER UPDATE OF \"geom\" ON {tbl_q} WHEN OLD.\"fid\" = NEW.\"fid\" AND (NEW.\"geom\" ISNULL OR ST_IsEmpty(NEW.\"geom\")) BEGIN DELETE FROM {g_q} WHERE id = OLD.\"fid\"; END;\n\
         CREATE TRIGGER {} AFTER UPDATE ON {tbl_q} WHEN OLD.\"fid\" != NEW.\"fid\" AND (NEW.\"geom\" NOTNULL AND NOT ST_IsEmpty(NEW.\"geom\")) BEGIN DELETE FROM {g_q} WHERE id = OLD.\"fid\"; INSERT OR REPLACE INTO {g_q} {ins} END;\n\
         CREATE TRIGGER {} AFTER UPDATE ON {tbl_q} WHEN OLD.\"fid\" != NEW.\"fid\" AND (NEW.\"geom\" ISNULL OR ST_IsEmpty(NEW.\"geom\")) BEGIN DELETE FROM {g_q} WHERE id IN (OLD.\"fid\", NEW.\"fid\"); END;\n\
         CREATE TRIGGER {} AFTER DELETE ON {tbl_q} WHEN old.\"geom\" NOT NULL BEGIN DELETE FROM {g_q} WHERE id = OLD.\"fid\"; END;\n",
        q(&format!("{g}_insert")),
        q(&format!("{g}_update6")),
        q(&format!("{g}_update7")),
        q(&format!("{g}_update2")),
        q(&format!("{g}_update5")),
        q(&format!("{g}_update4")),
        q(&format!("{g}_delete")),
    ));
    if has_ogr {
        sql.push_str(&format!(
            "INSERT INTO gpkg_ogr_contents VALUES ('{tbl_lit}', 0);\n\
             CREATE TRIGGER {} AFTER INSERT ON {tbl_q} BEGIN UPDATE gpkg_ogr_contents SET feature_count = feature_count + 1 WHERE lower(table_name) = lower('{tbl_lit}'); END;\n\
             CREATE TRIGGER {} AFTER DELETE ON {tbl_q} BEGIN UPDATE gpkg_ogr_contents SET feature_count = feature_count - 1 WHERE lower(table_name) = lower('{tbl_lit}'); END;\n",
            q(&format!("trigger_insert_feature_count_{}", t.table)),
            q(&format!("trigger_delete_feature_count_{}", t.table)),
        ));
    }
    conn.execute_batch(&sql).map_err(|e| e.to_string())
}

/// 표 하나의 편집을 쓴다. 쓴 뒤 그 표에 있어야 할 도형 수를 돌려준다(확인용).
/// 표가 파일에 아직 없고 도형도 비어 있으면 표를 만들지 않고 `Ok(None)` 을 돌려준다.
pub(crate) fn apply_table_edits(conn: &Connection, t: &SurveyFileTable) -> Result<Option<usize>, String> {
    if !table_exists(conn, &t.table)? {
        if t.layer.features.is_empty() && t.baseline.is_empty() {
            return Ok(None);
        }
        create_missing_table(conn, t)?;
    } else if t.layer.features.as_slice() == t.baseline.as_slice() {
        return Ok(Some(t.baseline.len()));
    }
    let info = table_info(conn, &t.table)?;
    let baseline: BTreeMap<i64, &FeatureRecord> = t.baseline.iter().map(|f| (f.fid, f)).collect();
    let mut kept = BTreeSet::new();
    let mut expected = 0_usize;
    let mut env: Option<[f64; 4]> = None;
    for f in &t.layer.features {
        let Some(b) = baseline.get(&f.fid).filter(|_| f.fid > 0) else {
            // 새 행: 다중 도형은 조각마다 한 행, 첫 조각만 기준에 없던 양수 fid 를 쓴다.
            for (i, blob) in geometry_blobs(f, t.srs_id, &mut env)?.into_iter().enumerate() {
                let fid = (i == 0 && f.fid > 0).then_some(f.fid);
                insert(conn, &t.table, &info, fid, blob, &f.attributes)?;
                expected += 1;
            }
            continue;
        };
        kept.insert(f.fid);
        expected += 1;
        if *b == f {
            continue;
        }
        let mut sets: Vec<(String, Value)> = Vec::new();
        let mut extra = Vec::new();
        if f.wkt_geom != b.wkt_geom {
            let mut blobs = geometry_blobs(f, t.srs_id, &mut env)?.into_iter();
            let g = info.geom.clone().ok_or("도형 칸이 없는 표입니다")?;
            sets.push((g, blobs.next().unwrap_or(Value::Null)));
            extra = blobs.collect();
        }
        let keys: BTreeSet<&String> = b.attributes.keys().chain(f.attributes.keys()).collect();
        for k in keys.into_iter().filter(|k| b.attributes.get(*k) != f.attributes.get(*k)) {
            sets.push((k.clone(), attr_value(&info, k, f.attributes.get(k))?));
        }
        let assign: Vec<String> = sets.iter().map(|(n, _)| format!("{} = ?", q(n))).collect();
        let mut values: Vec<Value> = sets.into_iter().map(|(_, v)| v).collect();
        values.push(Value::Integer(f.fid));
        conn.execute(
            &format!("UPDATE {} SET {} WHERE {} = ?", q(&t.table), assign.join(", "), q(&info.fid)),
            params_from_iter(values),
        )
        .map_err(|e| e.to_string())?;
        for blob in extra {
            insert(conn, &t.table, &info, None, blob, &f.attributes)?;
            expected += 1;
        }
    }
    for fid in baseline.keys().filter(|fid| **fid > 0 && !kept.contains(fid)) {
        conn.execute(&format!("DELETE FROM {} WHERE {} = ?1", q(&t.table), q(&info.fid)), [fid])
            .map_err(|e| e.to_string())?;
    }
    conn.execute(
        "UPDATE gpkg_contents SET last_change = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE table_name = ?1",
        [&t.table],
    )
    .map_err(|e| e.to_string())?;
    if let Some([min_x, max_x, min_y, max_y]) = env {
        conn.execute(
            "UPDATE gpkg_contents SET min_x = min(ifnull(min_x, ?2), ?2), min_y = min(ifnull(min_y, ?3), ?3),
                 max_x = max(ifnull(max_x, ?4), ?4), max_y = max(ifnull(max_y, ?5), ?5) WHERE table_name = ?1",
            rusqlite::params![t.table, min_x, min_y, max_x, max_y],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(Some(expected))
}

#[cfg(test)]
#[path = "survey_gpkg_apply_resolve_tests.rs"]
mod resolve_tests;
