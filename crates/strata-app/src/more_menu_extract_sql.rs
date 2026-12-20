//! Standalone GeoPackage writer for extracting an embedded reference vector table.

use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection};

pub(super) fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(super) fn copy_table_to_gpkg(src: &Connection, table: &str, dest: &Path) -> Result<(), String> {
    let ddl: String = src
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )
        .map_err(|e| format!("{table}: DDL 조회 실패: {e}"))?;
    let srs_id: i64 = src
        .query_row(
            "SELECT srs_id FROM gpkg_contents WHERE table_name = ?1",
            [table],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let out = Connection::open(dest).map_err(|e| format!("{table}: 파일 생성 실패: {e}"))?;
    out.execute_batch(
        "CREATE TABLE gpkg_spatial_ref_sys (srs_name TEXT NOT NULL, srs_id INTEGER NOT NULL PRIMARY KEY, organization TEXT NOT NULL, organization_coordsys_id INTEGER NOT NULL, definition TEXT NOT NULL, description TEXT);
         CREATE TABLE gpkg_contents (table_name TEXT NOT NULL PRIMARY KEY, data_type TEXT NOT NULL, identifier TEXT UNIQUE, description TEXT DEFAULT '', last_change DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE, srs_id INTEGER);
         CREATE TABLE gpkg_geometry_columns (table_name TEXT NOT NULL, column_name TEXT NOT NULL, geometry_type_name TEXT NOT NULL, srs_id INTEGER NOT NULL, z TINYINT NOT NULL, m TINYINT NOT NULL, PRIMARY KEY (table_name, column_name));",
    )
    .map_err(|e| format!("{table}: GPKG 머리말 생성 실패: {e}"))?;

    if let Ok(mut srs_stmt) = src.prepare(
        "SELECT srs_name, srs_id, organization, organization_coordsys_id, definition, description FROM gpkg_spatial_ref_sys WHERE srs_id = ?1 OR srs_id IN (-1, 0, 4326)",
    ) {
        if let Ok(srs_rows) = srs_stmt.query_map([srs_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        }) {
            for row in srs_rows.flatten() {
                let _ = out.execute(
                    "INSERT OR IGNORE INTO gpkg_spatial_ref_sys VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    rusqlite::params![row.0, row.1, row.2, row.3, row.4, row.5],
                );
            }
        }
    }
    out.execute(&ddl, [])
        .map_err(|e| format!("{table}: 표 생성 실패: {e}"))?;

    let qtable = quote_ident(table);
    let mut sel = src
        .prepare(&format!("SELECT * FROM {qtable}"))
        .map_err(|e| format!("{table}: 읽기 실패: {e}"))?;
    let col_count = sel.column_count();
    let placeholders = vec!["?"; col_count].join(", ");
    let ins_sql = format!("INSERT INTO {qtable} VALUES ({placeholders})");
    let mut ins = out
        .prepare(&ins_sql)
        .map_err(|e| format!("{table}: 쓰기 준비 실패: {e}"))?;
    let mut rows = sel.query([]).map_err(|e| format!("{table}: 행 읽기 실패: {e}"))?;
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("{table}: 행 순회 실패: {e}"))?
    {
        let mut vals = Vec::with_capacity(col_count);
        for i in 0..col_count {
            vals.push(
                row.get::<_, Value>(i)
                    .map_err(|e| format!("{table}: 값 읽기 실패: {e}"))?,
            );
        }
        ins.execute(params_from_iter(vals))
            .map_err(|e| format!("{table}: 행 쓰기 실패: {e}"))?;
    }
    drop(ins);
    drop(rows);
    drop(sel);

    if let Ok((dt, id, desc, minx, miny, maxx, maxy, srs)) = src.query_row(
        "SELECT data_type, identifier, description, min_x, min_y, max_x, max_y, srs_id FROM gpkg_contents WHERE table_name = ?1",
        [table],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<f64>>(3)?,
                r.get::<_, Option<f64>>(4)?,
                r.get::<_, Option<f64>>(5)?,
                r.get::<_, Option<f64>>(6)?,
                r.get::<_, Option<i64>>(7)?,
            ))
        },
    ) {
        let _ = out.execute(
            "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, min_x, min_y, max_x, max_y, srs_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            rusqlite::params![table, dt, id, desc, minx, miny, maxx, maxy, srs],
        );
    }
    if let Ok((col, gtype, gsrs, z, m)) = src.query_row(
        "SELECT column_name, geometry_type_name, srs_id, z, m FROM gpkg_geometry_columns WHERE table_name = ?1",
        [table],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        },
    ) {
        let _ = out.execute(
            "INSERT INTO gpkg_geometry_columns VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![table, col, gtype, gsrs, z, m],
        );
    }
    let check: String = out
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|e| format!("{table}: 무결성 검사 실패: {e}"))?;
    if check != "ok" {
        return Err(format!("{table}: 내보낸 파일 무결성 오류: {check}"));
    }
    Ok(())
}
