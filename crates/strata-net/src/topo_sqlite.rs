//! Pure-Rust read-only SQLite 3 table B-tree reader (SQLite File Format §1.3, §1.6, §2.1).

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAX_PAGES_VISITED: usize = 4096;

#[derive(Debug, Clone)]
pub(super) enum SqlCell {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob,
}

impl SqlCell {
    pub(super) fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }
    pub(super) fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            _ => None,
        }
    }
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Real(f) if f.is_finite() => Some(*f),
            Self::Int(i) => Some(*i as f64),
            _ => None,
        }
    }
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0_u64;
    for i in 0..9 {
        let byte = *buf.get(*pos)?;
        *pos += 1;
        if i == 8 {
            return Some((val << 8) | u64::from(byte));
        }
        val = (val << 7) | u64::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Some(val);
        }
    }
    Some(val)
}

fn read_be_signed(bytes: &[u8]) -> i64 {
    let mut v = if bytes.first().is_some_and(|&b| b & 0x80 != 0) { -1_i64 } else { 0_i64 };
    for &b in bytes {
        v = (v << 8) | i64::from(b);
    }
    v
}

fn decode_record(payload: &[u8]) -> Option<Vec<SqlCell>> {
    let mut hdr_pos = 0_usize;
    let hdr_len = usize::try_from(read_varint(payload, &mut hdr_pos)?).ok()?;
    if hdr_len > payload.len() || hdr_len < hdr_pos {
        return None;
    }
    let mut serial_types = Vec::new();
    while hdr_pos < hdr_len {
        serial_types.push(read_varint(payload, &mut hdr_pos)?);
    }
    let mut data_pos = hdr_len;
    let mut cells = Vec::with_capacity(serial_types.len());
    for st in serial_types {
        let cell = match st {
            0 => SqlCell::Null,
            1..=4 => {
                let len = usize::try_from(st).ok()?;
                let s = payload.get(data_pos..data_pos + len)?;
                data_pos += len;
                SqlCell::Int(read_be_signed(s))
            }
            5 => {
                let s = payload.get(data_pos..data_pos + 6)?;
                data_pos += 6;
                SqlCell::Int(read_be_signed(s))
            }
            6 => {
                let s = payload.get(data_pos..data_pos + 8)?;
                data_pos += 8;
                SqlCell::Int(read_be_signed(s))
            }
            7 => {
                let s: [u8; 8] = payload.get(data_pos..data_pos + 8)?.try_into().ok()?;
                data_pos += 8;
                SqlCell::Real(f64::from_be_bytes(s))
            }
            8 => SqlCell::Int(0),
            9 => SqlCell::Int(1),
            10 | 11 => return None,
            n if n % 2 == 0 => {
                let len = usize::try_from((n - 12) / 2).ok()?;
                data_pos = data_pos.checked_add(len)?;
                if data_pos > payload.len() {
                    return None;
                }
                SqlCell::Blob
            }
            n => {
                let len = usize::try_from((n - 13) / 2).ok()?;
                let end = data_pos.checked_add(len)?;
                let s = payload.get(data_pos..end)?;
                data_pos = end;
                SqlCell::Text(String::from_utf8_lossy(s).into_owned())
            }
        };
        cells.push(cell);
    }
    Some(cells)
}

pub(super) struct SqliteReader {
    file: File,
    page_size: usize,
    usable: usize,
}

impl SqliteReader {
    pub(super) fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let mut hdr = [0_u8; 100];
        file.read_exact(&mut hdr).ok()?;
        if &hdr[..16] != b"SQLite format 3\0" {
            return None;
        }
        let raw_ps = u16::from_be_bytes([hdr[16], hdr[17]]);
        let page_size = if raw_ps == 1 { 65_536 } else { usize::from(raw_ps) };
        if page_size < 512 || !page_size.is_power_of_two() {
            return None;
        }
        let usable = page_size.checked_sub(usize::from(hdr[20]))?;
        (usable >= 480).then_some(Self { file, page_size, usable })
    }

    fn read_page(&mut self, page_no: u32) -> Option<Vec<u8>> {
        if page_no == 0 {
            return None;
        }
        let offset = u64::from(page_no - 1).checked_mul(self.page_size as u64)?;
        self.file.seek(SeekFrom::Start(offset)).ok()?;
        let mut buf = vec![0_u8; self.page_size];
        self.file.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    fn assemble_payload(&mut self, page: &[u8], start: usize, total_len: usize) -> Option<Vec<u8>> {
        let max_local = self.usable.checked_sub(35)?;
        if total_len <= max_local {
            return page.get(start..start + total_len).map(<[u8]>::to_vec);
        }
        let min_local = ((self.usable - 12) * 32 / 255).saturating_sub(23);
        let k = min_local + ((total_len - min_local) % (self.usable - 4));
        let local_len = if k <= max_local { k } else { min_local };
        let mut out = Vec::with_capacity(total_len.min(1024 * 1024));
        out.extend_from_slice(page.get(start..start + local_len)?);
        let ov_off = start + local_len;
        let mut next_pg = u32::from_be_bytes(page.get(ov_off..ov_off + 4)?.try_into().ok()?);
        let mut hops = 0_usize;
        while out.len() < total_len && next_pg != 0 && hops < 256 {
            hops += 1;
            let ov = self.read_page(next_pg)?;
            next_pg = u32::from_be_bytes(ov.get(0..4)?.try_into().ok()?);
            let take = (total_len - out.len()).min(self.usable - 4);
            out.extend_from_slice(ov.get(4..4 + take)?);
        }
        (out.len() == total_len).then_some(out)
    }

    pub(super) fn walk_table(&mut self, root_page: u32, out: &mut Vec<Vec<SqlCell>>) {
        let mut visited = HashSet::new();
        let mut stack = vec![root_page];
        while let Some(pg) = stack.pop() {
            if visited.len() >= MAX_PAGES_VISITED || !visited.insert(pg) {
                continue;
            }
            let Some(page) = self.read_page(pg) else { continue };
            let hdr = if pg == 1 { 100 } else { 0 };
            let Some(&ptype) = page.get(hdr) else { continue };
            let cell_count = page.get(hdr + 3..hdr + 5).and_then(|b| b.try_into().ok()).map_or(0, u16::from_be_bytes);
            if ptype == 0x05 {
                if let Some(rm) = page.get(hdr + 8..hdr + 12).and_then(|b| b.try_into().ok()) {
                    stack.push(u32::from_be_bytes(rm));
                }
                for i in (0..usize::from(cell_count)).rev() {
                    let Some(cell_off) = page.get(hdr + 12 + i * 2..hdr + 14 + i * 2).and_then(|b| b.try_into().ok()).map(|b| usize::from(u16::from_be_bytes(b))) else {
                        continue;
                    };
                    if let Some(child) = page.get(cell_off..cell_off + 4).and_then(|b| b.try_into().ok()) {
                        stack.push(u32::from_be_bytes(child));
                    }
                }
            } else if ptype == 0x0d {
                for i in 0..usize::from(cell_count) {
                    let Some(mut pos) = page.get(hdr + 8 + i * 2..hdr + 10 + i * 2).and_then(|b| b.try_into().ok()).map(|b| usize::from(u16::from_be_bytes(b))) else {
                        continue;
                    };
                    let Some(plen) = read_varint(&page, &mut pos).and_then(|v| usize::try_from(v).ok()) else { continue };
                    if read_varint(&page, &mut pos).is_none() { continue }
                    if let Some(payload) = self.assemble_payload(&page, pos, plen) {
                        if let Some(row) = decode_record(&payload) {
                            out.push(row);
                        }
                    }
                }
            }
        }
    }
}
