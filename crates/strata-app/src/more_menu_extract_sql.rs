//! Transactional, atomic standalone GeoPackage writer for extracting embedded reference vectors
//! (`SurveyStorage.cpp:1096-1115`).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection};

const GPKG_APPLICATION_ID: i64 = 1_196_444_487; // "GPKG" (OGC GeoPackage 1.2/1.4)
const GPKG_USER_VERSION: i64 = 10_400; // GeoPackage 1.4.0

pub(super) fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(super) fn escape_like(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn temp_sibling(dest: &Path) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("layer.gpkg");
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!(".{name}.ka-tmp-{}-{nanos}", std::process::id()))
}

pub(super) fn copy_table_to_gpkg(src: &Connection, table: &str, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        return Err(format!("{table}: 대상 파일이 이미 존재합니다."));
    }
    let ddl: String = src
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |r| r.get(0),
        )
        .map_err(|e| format!("{table}: DDL 조회 실패: {e}"))?;
    let src_count: i64 = src
        .query_row(&format!("SELECT count(*) FROM {}", quote_ident(table)), [], |r| r.get(0))
        .map_err(|e| format!("{table}: 원본 행 수 조회 실패: {e}"))?;
    let srs_id: i64 = src
        .query_row("SELECT srs_id FROM gpkg_contents WHERE table_name = ?1", [table], |r| r.get(0))
        .map_err(|e| format!("{table}: 좌표계 조회 실패: {e}"))?;

    let tmp = temp_sibling(dest);
    let write_res = write_standalone_gpkg(src, table, &ddl, srs_id, src_count, &tmp);
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    // Atomic publish without clobbering an existing file.
    if dest.exists() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{table}: 대상 파일이 이미 존재합니다."));
    }
    if let Err(e) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{table}: 파일 교체 실패: {e}"));
    }
    Ok(())
}

fn write_standalone_gpkg(
    src: &Connection,
    table: &str,
    ddl: &str,
    srs_id: i64,
    src_count: i64,
    tmp: &Path,
) -> Result<(), String> {
    let mut out = Connection::open(tmp).map_err(|e| format!("{table}: 파일 생성 실패: {e}"))?;
    out.execute_batch(&format!(
        "PRAGMA application_id = {GPKG_APPLICATION_ID};
         PRAGMA user_version = {GPKG_USER_VERSION};"
    ))
    .map_err(|e| format!("{table}: GeoPackage PRAGMA 설정 실패: {e}"))?;

    let tx = out
        .transaction()
        .map_err(|e| format!("{table}: 트랜잭션 시작 실패: {e}"))?;
    tx.execute_batch(
        "CREATE TABLE gpkg_spatial_ref_sys (srs_name TEXT NOT NULL, srs_id INTEGER NOT NULL PRIMARY KEY, organization TEXT NOT NULL, organization_coordsys_id INTEGER NOT NULL, definition TEXT NOT NULL, description TEXT);
         CREATE TABLE gpkg_contents (table_name TEXT NOT NULL PRIMARY KEY, data_type TEXT NOT NULL, identifier TEXT UNIQUE, description TEXT DEFAULT '', last_change DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE, srs_id INTEGER);
         CREATE TABLE gpkg_geometry_columns (table_name TEXT NOT NULL, column_name TEXT NOT NULL, geometry_type_name TEXT NOT NULL, srs_id INTEGER NOT NULL, z TINYINT NOT NULL, m TINYINT NOT NULL, PRIMARY KEY (table_name, column_name));",
    )
    .map_err(|e| format!("{table}: GPKG 머리말 생성 실패: {e}"))?;

    {
        let mut srs_stmt = src
            .prepare("SELECT srs_name, srs_id, organization, organization_coordsys_id, definition, description FROM gpkg_spatial_ref_sys WHERE srs_id = ?1 OR srs_id IN (-1, 0, 4326)")
            .map_err(|e| format!("{table}: 좌표계 목록 조회 실패: {e}"))?;
        let srs_rows = srs_stmt
            .query_map([srs_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                ))
            })
            .map_err(|e| format!("{table}: 좌표계 읽기 실패: {e}"))?;
        for row in srs_rows {
            let row = row.map_err(|e| format!("{table}: 좌표계 행 오류: {e}"))?;
            tx.execute(
                "INSERT OR IGNORE INTO gpkg_spatial_ref_sys VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![row.0, row.1, row.2, row.3, row.4, row.5],
            )
            .map_err(|e| format!("{table}: 좌표계 기록 실패: {e}"))?;
        }
    }

    tx.execute(ddl, [])
        .map_err(|e| format!("{table}: 표 생성 실패: {e}"))?;

    let qtable = quote_ident(table);
    {
        let mut sel = src
            .prepare(&format!("SELECT * FROM {qtable}"))
            .map_err(|e| format!("{table}: 읽기 실패: {e}"))?;
        let col_count = sel.column_count();
        let placeholders = vec!["?"; col_count].join(", ");
        let mut ins = tx
            .prepare(&format!("INSERT INTO {qtable} VALUES ({placeholders})"))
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
    }

    let (dt, id, desc, minx, miny, maxx, maxy, srs) = src
        .query_row(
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
        )
        .map_err(|e| format!("{table}: gpkg_contents 조회 실패: {e}"))?;
    tx.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, min_x, min_y, max_x, max_y, srs_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![table, dt, id, desc, minx, miny, maxx, maxy, srs],
    )
    .map_err(|e| format!("{table}: gpkg_contents 기록 실패: {e}"))?;

    let (col, gtype, gsrs, z, m) = src
        .query_row(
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
        )
        .map_err(|e| format!("{table}: gpkg_geometry_columns 조회 실패: {e}"))?;
    tx.execute(
        "INSERT INTO gpkg_geometry_columns VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![table, col, gtype, gsrs, z, m],
    )
    .map_err(|e| format!("{table}: gpkg_geometry_columns 기록 실패: {e}"))?;

    tx.commit()
        .map_err(|e| format!("{table}: 커밋 실패: {e}"))?;

    let dst_count: i64 = out
        .query_row(&format!("SELECT count(*) FROM {qtable}"), [], |r| r.get(0))
        .map_err(|e| format!("{table}: 내보낸 행 수 확인 실패: {e}"))?;
    if dst_count != src_count {
        return Err(format!("{table}의 바깥 사본 행 수가 다릅니다 ({dst_count} != {src_count})."));
    }
    let check: String = out
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|e| format!("{table}: 무결성 검사 실패: {e}"))?;
    if check != "ok" {
        return Err(format!("{table}: 내보낸 파일 무결성 오류: {check}"));
    }
    Ok(())
}

/// Drops one extracted table, its exact R-tree shadow tables, and its GeoPackage metadata rows
/// inside a single transaction, propagating every error.
pub(super) fn remove_table_from_staged(conn: &mut Connection, table: &str) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| format!("{table}: 삭제 트랜잭션 실패: {e}"))?;
    let geom_col: Option<String> = tx
        .query_row("SELECT column_name FROM gpkg_geometry_columns WHERE table_name = ?1", [table], |r| r.get(0))
        .ok();
    let rtree_pattern = match geom_col {
        Some(col) => format!("rtree_{}_{}%", escape_like(table), escape_like(&col)),
        None => format!("rtree_{}_%", escape_like(table)),
    };
    let rtree_names: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE ?1 ESCAPE '\\'")
            .map_err(|e| format!("{table}: R-tree 조회 실패: {e}"))?;
        let names = stmt
            .query_map([&rtree_pattern], |r| r.get::<_, String>(0))
            .map_err(|e| format!("{table}: R-tree 순회 실패: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("{table}: R-tree 이름 오류: {e}"))?;
        names
    };
    for rt in rtree_names {
        tx.execute(&format!("DROP TABLE IF EXISTS {}", quote_ident(&rt)), [])
            .map_err(|e| format!("{table}: R-tree 삭제 실패 ({rt}): {e}"))?;
    }
    tx.execute(&format!("DROP TABLE IF EXISTS {}", quote_ident(table)), [])
        .map_err(|e| format!("{table}: 표 삭제 실패: {e}"))?;
    tx.execute("DELETE FROM gpkg_geometry_columns WHERE table_name = ?1", [table])
        .map_err(|e| format!("{table}: gpkg_geometry_columns 정리 실패: {e}"))?;
    let has_ogr: i64 = tx
        .query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'gpkg_ogr_contents'", [], |r| r.get(0))
        .map_err(|e| format!("{table}: gpkg_ogr_contents 확인 실패: {e}"))?;
    if has_ogr > 0 {
        tx.execute("DELETE FROM gpkg_ogr_contents WHERE table_name = ?1", [table])
            .map_err(|e| format!("{table}: gpkg_ogr_contents 정리 실패: {e}"))?;
    }
    let has_ext: i64 = tx
        .query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'gpkg_extensions'", [], |r| r.get(0))
        .map_err(|e| format!("{table}: gpkg_extensions 확인 실패: {e}"))?;
    if has_ext > 0 {
        tx.execute("DELETE FROM gpkg_extensions WHERE table_name = ?1", [table])
            .map_err(|e| format!("{table}: gpkg_extensions 정리 실패: {e}"))?;
    }
    tx.execute("DELETE FROM gpkg_contents WHERE table_name = ?1", [table])
        .map_err(|e| format!("{table}: gpkg_contents 정리 실패: {e}"))?;
    tx.commit().map_err(|e| format!("{table}: 삭제 커밋 실패: {e}"))?;
    Ok(())
}
