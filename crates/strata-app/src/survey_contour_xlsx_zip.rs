//! Minimal pure-Rust ZIP reader (PKZIP APPNOTE §4.3) for `.xlsx`.
//!
//! Avoids editing `Cargo.toml` (`zip` is a dev-dependency of `strata-app`, not a runtime dependency).
//! Caps decompressed entry size to prevent zip-bomb allocation.

#[path = "survey_contour_xlsx_inflate.rs"]
mod inflate;

const MAX_ENTRY_BYTES: usize = 64 * 1024 * 1024;

pub(super) struct ZipEntry<'a> {
    pub(super) name: String,
    method: u16,
    data: &'a [u8],
}

fn u16_le(bytes: &[u8], at: usize) -> Result<u16, &'static str> {
    let slice = bytes.get(at..at + 2).ok_or("zip truncated")?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32_le(bytes: &[u8], at: usize) -> Result<u32, &'static str> {
    let slice = bytes.get(at..at + 4).ok_or("zip truncated")?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Lists entries in a standard (non-ZIP64) archive.
pub(super) fn list_entries(bytes: &[u8]) -> Result<Vec<ZipEntry<'_>>, &'static str> {
    if bytes.len() < 22 {
        return Err("not a zip archive");
    }
    let min_eocd = bytes.len().saturating_sub(22 + 65_535);
    let mut eocd = None;
    let mut i = bytes.len() - 22;
    loop {
        if u32_le(bytes, i)? == 0x0605_4b50 {
            eocd = Some(i);
            break;
        }
        if i == min_eocd {
            break;
        }
        i -= 1;
    }
    let eocd = eocd.ok_or("zip end record missing")?;
    let count = usize::from(u16_le(bytes, eocd + 10)?);
    let cd_offset = u32_le(bytes, eocd + 16)?;
    if count == 0xffff || cd_offset == 0xffff_ffff {
        return Err("zip64 not supported");
    }
    let mut pos = cd_offset as usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        if u32_le(bytes, pos)? != 0x0201_4b50 {
            return Err("bad zip central header");
        }
        let flags = u16_le(bytes, pos + 8)?;
        if flags & 1 != 0 {
            return Err("encrypted zip not supported");
        }
        let method = u16_le(bytes, pos + 10)?;
        let comp_size = u32_le(bytes, pos + 20)? as usize;
        let name_len = usize::from(u16_le(bytes, pos + 28)?);
        let extra_len = usize::from(u16_le(bytes, pos + 30)?);
        let comment_len = usize::from(u16_le(bytes, pos + 32)?);
        let local_off = u32_le(bytes, pos + 42)? as usize;
        let name_bytes = bytes.get(pos + 46..pos + 46 + name_len).ok_or("zip name truncated")?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        if u32_le(bytes, local_off)? != 0x0403_4b50 {
            return Err("bad zip local header");
        }
        let l_name = usize::from(u16_le(bytes, local_off + 26)?);
        let l_extra = usize::from(u16_le(bytes, local_off + 28)?);
        let data_start = local_off.checked_add(30).and_then(|v| v.checked_add(l_name)).and_then(|v| v.checked_add(l_extra)).ok_or("zip offset overflow")?;
        let data_end = data_start.checked_add(comp_size).ok_or("zip size overflow")?;
        let data = bytes.get(data_start..data_end).ok_or("zip data truncated")?;
        entries.push(ZipEntry { name, method, data });
        pos = pos.checked_add(46).and_then(|v| v.checked_add(name_len)).and_then(|v| v.checked_add(extra_len)).and_then(|v| v.checked_add(comment_len)).ok_or("zip header overflow")?;
    }
    Ok(entries)
}

/// Decompresses a stored or DEFLATE ZIP entry.
pub(super) fn read_entry(entry: &ZipEntry<'_>) -> Result<Vec<u8>, &'static str> {
    match entry.method {
        0 => {
            if entry.data.len() > MAX_ENTRY_BYTES {
                return Err("zip entry too large");
            }
            Ok(entry.data.to_vec())
        }
        8 => inflate::inflate(entry.data, MAX_ENTRY_BYTES),
        _ => Err("unsupported zip compression"),
    }
}
