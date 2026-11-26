//! `topographic_catalog` 시험 공용 도우미 (임시 폴더·가짜 SHP/DXF·PRJ 문자열).

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::path::PathBuf;

use super::*;

/// 테스트용 임시 폴더. 끝나면 스스로 지운다(C++ `QTemporaryDir` 자리).
pub(crate) struct TempFolder {
    pub(crate) path: PathBuf,
}

impl TempFolder {
    pub(crate) fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let path = std::env::temp_dir()
            .join(format!("ka_hgis_{tag}_{}_{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("임시 폴더를 만들지 못했습니다");
        Self { path }
    }

    pub(crate) fn write(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let target = self.path.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).expect("상위 폴더를 만들지 못했습니다");
        }
        std::fs::write(&target, bytes).expect("가짜 자료를 쓰지 못했습니다");
        target
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// `.shp` 머리말 100바이트(매직 9994 + 경계 상자)를 만든다.
pub(crate) fn shp_bytes(extent: Extent) -> Vec<u8> {
    let mut header = vec![0_u8; 100];
    header[..4].copy_from_slice(&9994_u32.to_be_bytes());
    for (offset, value) in [
        (36, extent.min_x),
        (44, extent.min_y),
        (52, extent.max_x),
        (60, extent.max_y),
    ] {
        header[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }
    header
}

/// CAD 레이어 `layer` 에 선 두 개를 둔 최소 DXF.
pub(crate) fn dxf_bytes(layer: &str) -> Vec<u8> {
    format!(
        "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n{layer}\n10\n1000.0\n20\n2000.0\n\
         0\nLINE\n8\n{layer}\n10\n1500.0\n20\n2500.0\n0\nENDSEC\n0\nEOF\n"
    )
    .into_bytes()
}

pub(crate) const PRJ_5186: &str = "PROJCS[\"Korea 2000 / Central Belt\",GEOGCS[\"Korea 2000\",\
    DATUM[\"Korea_2000\",SPHEROID[\"GRS_1980\",6378137,298.257222101]],\
    PRIMEM[\"Greenwich\",0],UNIT[\"degree\",0.0174532925199433]],\
    PROJECTION[\"Transverse_Mercator\"],UNIT[\"metre\",1],AUTHORITY[\"EPSG\",\"5186\"]]";

pub(crate) const PRJ_5187_NAMED: &str = "PROJCS[\"Korea_2000_Korea_East_Belt\",GEOGCS[\"Korea 2000\",\
    DATUM[\"Korea_2000\",SPHEROID[\"GRS_1980\",6378137,298.257222101]],\
    PRIMEM[\"Greenwich\",0],UNIT[\"degree\",0.0174532925199433]],\
    PROJECTION[\"Transverse_Mercator\"],UNIT[\"metre\",1]]";

fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    let mut buf = [0_u8; 9];
    let mut n = 0;
    loop {
        buf[n] = (v & 0x7F) as u8;
        v >>= 7;
        n += 1;
        if v == 0 || n == 9 {
            break;
        }
    }
    for i in (0..n).rev() {
        out.push(if i > 0 { buf[i] | 0x80 } else { buf[i] });
    }
}

enum SqlVal<'a> {
    Text(&'a str),
    Int(i64),
    Real(f64),
}

fn encode_record(vals: &[SqlVal<'_>]) -> Vec<u8> {
    let mut stypes = Vec::new();
    let mut body = Vec::new();
    for v in vals {
        match *v {
            SqlVal::Text(s) => {
                encode_varint((s.len() as u64) * 2 + 13, &mut stypes);
                body.extend_from_slice(s.as_bytes());
            }
            SqlVal::Int(i) => {
                encode_varint(4, &mut stypes);
                body.extend_from_slice(&(i as i32).to_be_bytes());
            }
            SqlVal::Real(f) => {
                encode_varint(7, &mut stypes);
                body.extend_from_slice(&f.to_be_bytes());
            }
        }
    }
    let mut hdr_len_bytes = Vec::new();
    let mut hlen = stypes.len() + 1;
    encode_varint(hlen as u64, &mut hdr_len_bytes);
    if hdr_len_bytes.len() > 1 {
        hdr_len_bytes.clear();
        hlen = stypes.len() + 2;
        encode_varint(hlen as u64, &mut hdr_len_bytes);
    }
    let mut rec = Vec::with_capacity(hdr_len_bytes.len() + stypes.len() + body.len());
    rec.extend_from_slice(&hdr_len_bytes);
    rec.extend_from_slice(&stypes);
    rec.extend_from_slice(&body);
    rec
}

fn put_leaf_cell(page: &mut [u8], hdr_off: usize, rowid: u64, payload: &[u8]) {
    let mut cell = Vec::new();
    encode_varint(payload.len() as u64, &mut cell);
    encode_varint(rowid, &mut cell);
    cell.extend_from_slice(payload);
    let cell_off = page.len() - cell.len();
    page[cell_off..].copy_from_slice(&cell);
    page[hdr_off] = 0x0d; // leaf table B-tree
    page[hdr_off + 3..hdr_off + 5].copy_from_slice(&1_u16.to_be_bytes());
    page[hdr_off + 5..hdr_off + 7].copy_from_slice(&(cell_off as u16).to_be_bytes());
    page[hdr_off + 8..hdr_off + 10].copy_from_slice(&(cell_off as u16).to_be_bytes());
}

/// Builds a valid 2-page SQLite 3 GeoPackage with one `gpkg_contents` feature row.
pub(crate) fn gpkg_bytes(table_name: &str, ext: Extent, srs_id: i64) -> Vec<u8> {
    let mut db = vec![0_u8; 8192];
    db[..16].copy_from_slice(b"SQLite format 3\0");
    db[16..18].copy_from_slice(&4096_u16.to_be_bytes());
    db[18] = 1;
    db[19] = 1;
    db[21] = 64;
    db[22] = 32;
    db[23] = 32;
    db[28..32].copy_from_slice(&2_u32.to_be_bytes());
    db[44..48].copy_from_slice(&4_u32.to_be_bytes());
    db[56..60].copy_from_slice(&1_u32.to_be_bytes());
    let sql = "CREATE TABLE gpkg_contents (table_name TEXT, data_type TEXT, identifier TEXT, description TEXT, last_change TEXT, min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE, srs_id INTEGER)";
    let master_rec = encode_record(&[
        SqlVal::Text("table"),
        SqlVal::Text("gpkg_contents"),
        SqlVal::Text("gpkg_contents"),
        SqlVal::Int(2),
        SqlVal::Text(sql),
    ]);
    put_leaf_cell(&mut db[..4096], 100, 1, &master_rec);
    let row_rec = encode_record(&[
        SqlVal::Text(table_name),
        SqlVal::Text("features"),
        SqlVal::Text(table_name),
        SqlVal::Text(""),
        SqlVal::Text(""),
        SqlVal::Real(ext.min_x),
        SqlVal::Real(ext.min_y),
        SqlVal::Real(ext.max_x),
        SqlVal::Real(ext.max_y),
        SqlVal::Int(srs_id),
    ]);
    put_leaf_cell(&mut db[4096..8192], 0, 1, &row_rec);
    db
}

// C++ `TopographicCatalog.cpp:41-45,50-52` — 확장자 세 가지(SHP·DXF·GPKG), NGI 정직 거부.
