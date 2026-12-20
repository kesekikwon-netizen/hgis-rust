//! Bounded ZIP pre-scan and `.qgs` extraction for `.qgz` archives (`ORDER.yaml` S3-8-FIX1).
//!
//! Pre-scans EOCD, optional ZIP64 EOCD, and Central Directory headers (PKWARE APPNOTE 6.3.10)
//! before calling `zip::ZipArchive::new`, preventing ZIP64 `Vec::with_capacity` OOM and
//! `IndexMap` duplicate-entry bypasses.

use std::collections::HashSet;
use std::io::{Cursor, Read, Seek, SeekFrom};

use super::{MAX_QGZ_ARCHIVE_BYTES, MAX_UNCOMPRESSED_QGS_BYTES, MAX_ZIP_ENTRIES};

const MAX_CENTRAL_DIR_BYTES: u64 = 2 * 1024 * 1024;
const EOCD_MIN_LEN: u64 = 22;
const EOCD_MAX_SEARCH: u64 = 22 + 65_535;
const ZIP64_LOCATOR_LEN: u64 = 20;
const ZIP64_EOCD_FIXED_LEN: u64 = 56;
const CDFH_FIXED_LEN: usize = 46;

/// Extracts the `.qgs` entry from a `.qgz` ZIP reader with strict archive, Central Directory,
/// entry-count, path-safety, and uncompressed-size caps.
///
/// # Errors
/// Returns a static ASCII English reason on corrupt, missing, ambiguous, unsafe, or oversized input.
pub fn extract_qgs_from_zip<R: Read + Seek>(
    mut reader: R,
    preferred_stem: Option<&str>,
) -> Result<Vec<u8>, String> {
    prescan_zip_central_directory(&mut reader)?;
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| map_zip_err("corrupt workspace zip", &e))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(format!("workspace zip has too many entries ({} > {MAX_ZIP_ENTRIES})", archive.len()));
    }
    let chosen_idx = select_qgs_entry(&archive, preferred_stem)?;
    let entry = archive
        .by_index(chosen_idx)
        .map_err(|e| map_zip_err("corrupt workspace zip entry", &e))?;
    if entry.is_dir() {
        return Err("workspace zip .qgs entry is a directory".to_owned());
    }
    if entry.size() > MAX_UNCOMPRESSED_QGS_BYTES {
        return Err(format!(
            "workspace .qgs entry exceeds maximum allowed size ({MAX_UNCOMPRESSED_QGS_BYTES} bytes)"
        ));
    }
    let init_cap = usize::try_from(entry.size().min(256 * 1024)).unwrap_or(0);
    let mut buf = Vec::with_capacity(init_cap);
    entry
        .take(MAX_UNCOMPRESSED_QGS_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("corrupt .qgs entry in workspace zip ({:?})", e.kind()))?;
    if (buf.len() as u64) > MAX_UNCOMPRESSED_QGS_BYTES {
        return Err(format!(
            "workspace .qgs entry exceeds maximum allowed size ({MAX_UNCOMPRESSED_QGS_BYTES} bytes)"
        ));
    }
    Ok(buf)
}

/// Extracts the `.qgs` entry from in-memory `.qgz` ZIP bytes with strict bounds.
///
/// # Errors
/// Returns a static ASCII English reason on corrupt, missing, ambiguous, unsafe, or oversized input.
pub fn extract_qgs_from_zip_bytes(
    bytes: &[u8],
    preferred_stem: Option<&str>,
) -> Result<Vec<u8>, String> {
    extract_qgs_from_zip(Cursor::new(bytes), preferred_stem)
}

fn read_exact_at<R: Read + Seek>(r: &mut R, offset: u64, dst: &mut [u8]) -> Result<(), String> {
    r.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("corrupt workspace zip (seek {:?})", e.kind()))?;
    r.read_exact(dst)
        .map_err(|e| format!("corrupt workspace zip (read {:?})", e.kind()))
}

fn prescan_zip_central_directory<R: Read + Seek>(reader: &mut R) -> Result<(), String> {
    let file_len = reader
        .seek(SeekFrom::End(0))
        .map_err(|e| format!("corrupt workspace zip (seek {:?})", e.kind()))?;
    if file_len < EOCD_MIN_LEN {
        return Err("corrupt workspace zip: archive too small".to_owned());
    }
    if file_len > MAX_QGZ_ARCHIVE_BYTES {
        return Err(format!(
            "workspace zip exceeds maximum allowed archive size ({MAX_QGZ_ARCHIVE_BYTES} bytes)"
        ));
    }
    let tail_len = file_len.min(EOCD_MAX_SEARCH) as usize;
    let tail_start = file_len - tail_len as u64;
    let mut tail = vec![0_u8; tail_len];
    read_exact_at(reader, tail_start, &mut tail)?;

    let eocd_rel = find_eocd(&tail)
        .ok_or_else(|| "corrupt workspace zip: missing end of central directory".to_owned())?;
    let (total_entries, cd_size, cd_offset, cd_boundary) =
        parse_cd_bounds(reader, &tail[eocd_rel..], tail_start + eocd_rel as u64)?;
    if total_entries > MAX_ZIP_ENTRIES as u64 {
        return Err(format!("workspace zip has too many entries ({total_entries} > {MAX_ZIP_ENTRIES})"));
    }
    if cd_size > MAX_CENTRAL_DIR_BYTES {
        return Err("workspace zip central directory exceeds maximum allowed size".to_owned());
    }
    if cd_offset.checked_add(cd_size).is_none_or(|end| end > cd_boundary) {
        return Err("corrupt workspace zip: central directory out of bounds".to_owned());
    }
    let mut cd_buf = vec![0_u8; cd_size as usize];
    read_exact_at(reader, cd_offset, &mut cd_buf)?;
    validate_cd_entries(&cd_buf, total_entries as usize)?;
    reader
        .rewind()
        .map_err(|e| format!("corrupt workspace zip (rewind {:?})", e.kind()))
}

fn find_eocd(tail: &[u8]) -> Option<usize> {
    let mut i = tail.len().checked_sub(EOCD_MIN_LEN as usize)?;
    loop {
        if &tail[i..i + 4] == b"PK\x05\x06"
            && i + (EOCD_MIN_LEN as usize) + (read_u16(tail, i + 20) as usize) == tail.len()
        {
            return Some(i);
        }
        if i == 0 {
            return None;
        }
        i -= 1;
    }
}

fn parse_cd_bounds<R: Read + Seek>(
    reader: &mut R,
    eocd: &[u8],
    eocd_pos: u64,
) -> Result<(u64, u64, u64, u64), String> {
    let (disk_no, cd_disk) = (read_u16(eocd, 4), read_u16(eocd, 6));
    let (disk_entries, total_entries) = (read_u16(eocd, 8), read_u16(eocd, 10));
    let (cd_size, cd_offset) = (read_u32(eocd, 12), read_u32(eocd, 16));
    let sentinel = disk_no == u16::MAX || cd_disk == u16::MAX
        || disk_entries == u16::MAX || total_entries == u16::MAX
        || cd_size == u32::MAX || cd_offset == u32::MAX;

    if eocd_pos >= ZIP64_LOCATOR_LEN {
        let loc_pos = eocd_pos - ZIP64_LOCATOR_LEN;
        let mut loc = [0_u8; ZIP64_LOCATOR_LEN as usize];
        read_exact_at(reader, loc_pos, &mut loc)?;
        if &loc[0..4] == b"PK\x06\x07" {
            let (loc_cd_disk, eocd64_off, total_disks) = (read_u32(&loc, 4), read_u64(&loc, 8), read_u32(&loc, 16));
            if loc_cd_disk != 0 || total_disks > 1 {
                return Err("corrupt workspace zip: multi-disk ZIP64 archive unsupported".to_owned());
            }
            if eocd64_off.checked_add(ZIP64_EOCD_FIXED_LEN).is_none_or(|end| end > loc_pos) {
                return Err("corrupt workspace zip: ZIP64 EOCD out of bounds".to_owned());
            }
            let mut hdr = [0_u8; ZIP64_EOCD_FIXED_LEN as usize];
            read_exact_at(reader, eocd64_off, &mut hdr)?;
            if &hdr[0..4] != b"PK\x06\x06" {
                return Err("corrupt workspace zip: invalid ZIP64 EOCD signature".to_owned());
            }
            let rec_size = read_u64(&hdr, 4);
            if rec_size < 44 || eocd64_off.checked_add(12).and_then(|v| v.checked_add(rec_size)).is_none_or(|end| end > loc_pos) {
                return Err("corrupt workspace zip: invalid ZIP64 EOCD size".to_owned());
            }
            let (disk64, cd_disk64, disk_ent64, total_ent64) = (read_u32(&hdr, 16), read_u32(&hdr, 20), read_u64(&hdr, 24), read_u64(&hdr, 32));
            if disk64 != 0 || cd_disk64 != 0 || disk_ent64 != total_ent64 {
                return Err("corrupt workspace zip: inconsistent ZIP64 EOCD".to_owned());
            }
            return Ok((total_ent64, read_u64(&hdr, 40), read_u64(&hdr, 48), eocd64_off));
        }
    }
    if sentinel {
        return Err("corrupt workspace zip: missing ZIP64 locator".to_owned());
    }
    if disk_no != 0 || cd_disk != 0 || disk_entries != total_entries {
        return Err("corrupt workspace zip: multi-disk or inconsistent EOCD".to_owned());
    }
    Ok((u64::from(total_entries), u64::from(cd_size), u64::from(cd_offset), eocd_pos))
}

fn validate_cd_entries(cd: &[u8], expected_count: usize) -> Result<(), String> {
    let mut pos = 0usize;
    let mut seen_raw: HashSet<Vec<u8>> = HashSet::with_capacity(expected_count);
    let mut seen_qgs: HashSet<String> = HashSet::new();

    for _ in 0..expected_count {
        if pos + CDFH_FIXED_LEN > cd.len() || &cd[pos..pos + 4] != b"PK\x01\x02" {
            return Err("corrupt workspace zip: invalid central directory entry".to_owned());
        }
        let name_end = pos + CDFH_FIXED_LEN + (read_u16(cd, pos + 28) as usize);
        let extra_end = name_end + (read_u16(cd, pos + 30) as usize);
        let next_pos = extra_end + (read_u16(cd, pos + 32) as usize);
        if next_pos > cd.len() {
            return Err("corrupt workspace zip: truncated central directory entry".to_owned());
        }
        let raw_name = &cd[pos + CDFH_FIXED_LEN..name_end];
        if !seen_raw.insert(raw_name.to_vec()) {
            return Err("workspace zip has duplicate entry names".to_owned());
        }
        record_qgs_dup(raw_name, &mut seen_qgs)?;
        if let Some(uni) = unicode_path_extra(&cd[name_end..extra_end]).filter(|u| *u != raw_name) {
            if !seen_raw.insert(uni.to_vec()) {
                return Err("workspace zip has duplicate entry names".to_owned());
            }
            record_qgs_dup(uni, &mut seen_qgs)?;
        }
        pos = next_pos;
    }
    if pos != cd.len() {
        return Err("corrupt workspace zip: trailing bytes in central directory".to_owned());
    }
    Ok(())
}

fn unicode_path_extra(extra: &[u8]) -> Option<&[u8]> {
    let mut ep = 0usize;
    while ep + 4 <= extra.len() {
        let len = read_u16(extra, ep + 2) as usize;
        let end = ep + 4 + len;
        if end > extra.len() {
            break;
        }
        if read_u16(extra, ep) == 0x7075 && len > 5 {
            return Some(&extra[ep + 9..end]);
        }
        ep = end;
    }
    None
}

fn record_qgs_dup(raw_name: &[u8], seen: &mut HashSet<String>) -> Result<(), String> {
    if raw_name.ends_with(b"/") || raw_name.ends_with(b"\\") {
        return Ok(());
    }
    let stripped = raw_name.strip_prefix(b"./").or_else(|| raw_name.strip_prefix(b".\\")).unwrap_or(raw_name);
    if stripped.len() >= 4 && stripped[stripped.len() - 4..].eq_ignore_ascii_case(b".qgs")
        && !seen.insert(String::from_utf8_lossy(stripped).to_ascii_lowercase())
    {
        return Err("workspace zip has duplicate .qgs entries".to_owned());
    }
    Ok(())
}

fn select_qgs_entry<R: Read + Seek>(
    archive: &zip::ZipArchive<R>,
    preferred_stem: Option<&str>,
) -> Result<usize, String> {
    let mut qgs_entries = Vec::new();
    for i in 0..archive.len() {
        let Some(name) = archive.name_for_index(i) else { continue };
        if name.ends_with('/') || name.ends_with('\\') {
            continue;
        }
        let stripped = name.strip_prefix("./").or_else(|| name.strip_prefix(".\\")).unwrap_or(name);
        let b = stripped.as_bytes();
        if b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".qgs") {
            let stem = &stripped[..stripped.len() - 4];
            if stem.is_empty() || stripped.contains(['/', '\\', '\0']) || stripped.contains("..") {
                return Err("workspace zip has unsafe .qgs entry path".to_owned());
            }
            qgs_entries.push((i, stripped));
        }
    }
    if qgs_entries.is_empty() {
        return Err("workspace zip has no .qgs entry".to_owned());
    }
    if let Some(stem) = preferred_stem.filter(|s| !s.is_empty() && !s.contains(['/', '\\', '\0']) && !s.contains("..")) {
        let expected = format!("{stem}.qgs");
        let matched: Vec<usize> = qgs_entries.iter().filter(|(_, n)| n.eq_ignore_ascii_case(&expected)).map(|(idx, _)| *idx).collect();
        if matched.len() == 1 {
            return Ok(matched[0]);
        }
        if matched.len() > 1 {
            return Err("workspace zip has multiple matching .qgs entries".to_owned());
        }
    }
    if qgs_entries.len() == 1 { Ok(qgs_entries[0].0) } else { Err("workspace zip has multiple .qgs entries".to_owned()) }
}

fn map_zip_err(prefix: &str, err: &zip::result::ZipError) -> String {
    match err {
        zip::result::ZipError::Io(io_err) => format!("{prefix}: i/o error ({:?})", io_err.kind()),
        zip::result::ZipError::InvalidArchive(_) => format!("{prefix}: invalid zip archive"),
        zip::result::ZipError::UnsupportedArchive(_) => format!("{prefix}: unsupported zip archive"),
        zip::result::ZipError::FileNotFound => format!("{prefix}: entry not found"),
        zip::result::ZipError::InvalidPassword => format!("{prefix}: password required"),
        _ => format!("{prefix}: zip error"),
    }
}

fn read_u16(b: &[u8], off: usize) -> u16 { u16::from_le_bytes([b[off], b[off + 1]]) }
fn read_u32(b: &[u8], off: usize) -> u32 { u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }
fn read_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3], b[off + 4], b[off + 5], b[off + 6], b[off + 7]])
}
