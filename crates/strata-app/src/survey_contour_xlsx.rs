//! Minimal pure-Rust reader for the first worksheet of an Excel `.xlsx` workbook.
//!
//! Avoids editing `Cargo.toml` (`zip`/`quick-xml` are not direct runtime dependencies of
//! `strata-app`) and avoids GDAL's XLSX driver (disabled in `gdal-src 0.3.0`).
//! Supports `sharedStrings.xml`, `inlineStr`, formula string results (`t="str"`), and numeric cells.
//! Enforces Excel's 16,384-column (`XFD`) limit and a total cell budget across all rows.

#[path = "survey_contour_xlsx_xml.rs"]
mod xml;
#[path = "survey_contour_xlsx_zip.rs"]
mod zip_io;

use super::parse::read_rows;
use super::Sheet;
use xml::{attr_of, first_tag_attr, next_element, next_element_body, next_tag, strip_phonetic_runs, unescape_xml};

#[cfg(test)]
#[path = "survey_contour_xlsx_tests.rs"]
mod tests;

const BAD_XLSX: &str = "엑셀(.xlsx) 파일을 읽지 못했습니다. 파일이 손상되었거나 지원하지 않는 형식입니다.";
const MAX_COLS: usize = 16_384;
const MAX_TOTAL_CELLS: usize = 2_000_000;

/// Reads elevation points from the first worksheet of an `.xlsx` file.
pub(super) fn read_xlsx_sheet(bytes: &[u8]) -> Sheet {
    match parse_xlsx(bytes) {
        Ok(rows) => match read_rows(&rows) {
            Ok(points) => Sheet { fatal: None, points },
            Err(text) => Sheet { fatal: Some(text.to_owned()), points: Vec::new() },
        },
        Err(_) => Sheet { fatal: Some(BAD_XLSX.to_owned()), points: Vec::new() },
    }
}

fn find_entry(entries: &[zip_io::ZipEntry<'_>], target: &str) -> Result<Option<String>, &'static str> {
    let want = target.trim_start_matches('/');
    let Some(entry) = entries.iter().find(|e| e.name.eq_ignore_ascii_case(want)) else {
        return Ok(None);
    };
    let raw = zip_io::read_entry(entry)?;
    Ok(Some(String::from_utf8_lossy(&raw).into_owned()))
}

fn parse_xlsx(bytes: &[u8]) -> Result<Vec<Vec<String>>, &'static str> {
    let entries = zip_io::list_entries(bytes)?;
    let sheet_path = first_sheet_path(&entries)?.unwrap_or_else(|| "xl/worksheets/sheet1.xml".to_owned());
    let shared = find_entry(&entries, "xl/sharedStrings.xml")?
        .map(|xml| parse_shared_strings(&xml))
        .unwrap_or_default();
    let sheet_xml = find_entry(&entries, &sheet_path)?.ok_or("first worksheet missing")?;
    parse_worksheet(&sheet_xml, &shared)
}

fn normalize_target(raw: &str) -> String {
    let mut norm = raw.replace('\\', "/");
    while let Some(stripped) = norm.strip_prefix("./") {
        norm = stripped.to_owned();
    }
    if let Some(stripped) = norm.strip_prefix('/') {
        return stripped.to_owned();
    }
    if norm.starts_with("xl/") {
        return norm;
    }
    format!("xl/{norm}")
}

fn first_sheet_path(entries: &[zip_io::ZipEntry<'_>]) -> Result<Option<String>, &'static str> {
    let (Some(wb), Some(rels)) = (find_entry(entries, "xl/workbook.xml")?, find_entry(entries, "xl/_rels/workbook.xml.rels")?) else {
        return Ok(None);
    };
    let Some(rid) = first_tag_attr(&wb, "sheet", "r:id") else {
        return Ok(None);
    };
    let mut pos = 0;
    while let Some((attrs, end)) = next_tag(&rels, pos, "Relationship") {
        pos = end;
        if attr_of(attrs, "Id").as_deref() == Some(rid.as_str()) {
            if let Some(target) = attr_of(attrs, "Target") {
                return Ok(Some(normalize_target(&target)));
            }
        }
    }
    Ok(None)
}

fn parse_shared_strings(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some((body, end)) = next_element_body(xml, pos, "si") {
        pos = end;
        out.push(collect_t_runs(body));
    }
    out
}

fn collect_t_runs(fragment: &str) -> String {
    let cleaned = if fragment.contains("rPh") { strip_phonetic_runs(fragment) } else { fragment.to_owned() };
    let mut text = String::new();
    let mut pos = 0;
    while let Some((body, end)) = next_element_body(&cleaned, pos, "t") {
        pos = end;
        text.push_str(&unescape_xml(body));
    }
    text
}

fn parse_worksheet(xml: &str, shared: &[String]) -> Result<Vec<Vec<String>>, &'static str> {
    let mut rows = Vec::new();
    let mut total_cells = 0_usize;
    let mut pos = 0;
    while let Some((row_body, row_end)) = next_element_body(xml, pos, "row") {
        pos = row_end;
        let mut cells: Vec<String> = Vec::new();
        let mut cpos = 0;
        let mut next_col = 0_usize;
        while let Some((attrs, cell_body, cell_end)) = next_element(row_body, cpos, "c") {
            cpos = cell_end;
            let col = match attr_of(attrs, "r") {
                Some(r) => col_index(&r)?,
                None => next_col,
            };
            if col >= MAX_COLS {
                return Err("column exceeds Excel limit");
            }
            next_col = col.checked_add(1).ok_or("column overflow")?;
            let ctype = attr_of(attrs, "t").unwrap_or_default();
            let val = match ctype.as_str() {
                "s" => next_element_body(cell_body, 0, "v")
                    .and_then(|(v, _)| v.trim().parse::<usize>().ok())
                    .and_then(|i| shared.get(i))
                    .cloned()
                    .unwrap_or_default(),
                "inlineStr" => next_element_body(cell_body, 0, "is")
                    .map(|(is, _)| collect_t_runs(is))
                    .unwrap_or_default(),
                "str" | "n" | "" => next_element_body(cell_body, 0, "v")
                    .map(|(v, _)| unescape_xml(v.trim()))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            if col >= cells.len() {
                let added = (col + 1).saturating_sub(cells.len());
                total_cells = total_cells.checked_add(added).ok_or("cell count overflow")?;
                if total_cells > MAX_TOTAL_CELLS {
                    return Err("worksheet exceeds cell limit");
                }
                cells.resize(col + 1, String::new());
            }
            cells[col] = val;
        }
        rows.push(cells);
    }
    Ok(rows)
}

fn col_index(cell_ref: &str) -> Result<usize, &'static str> {
    let mut idx = 0_usize;
    let mut any = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            any = true;
            let digit = usize::from(b.to_ascii_uppercase() - b'A') + 1;
            idx = idx.checked_mul(26).and_then(|v| v.checked_add(digit)).ok_or("column overflow")?;
            if idx > MAX_COLS {
                return Err("column exceeds Excel limit");
            }
        } else {
            break;
        }
    }
    if !any {
        return Err("missing column letters");
    }
    Ok(idx - 1)
}
