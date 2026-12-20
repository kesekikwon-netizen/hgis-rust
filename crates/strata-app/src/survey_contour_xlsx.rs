//! Minimal pure-Rust reader for the first worksheet of an Excel `.xlsx` workbook.
//!
//! Avoids editing `Cargo.toml` (`zip`/`quick-xml` are not direct runtime dependencies of
//! `strata-app`) and avoids GDAL's XLSX driver (disabled in `gdal-src 0.3.0`).
//! Supports `sharedStrings.xml`, `inlineStr`, formula string results (`t="str"`), and numeric cells.

#[path = "survey_contour_xlsx_zip.rs"]
mod zip_io;

use super::parse::read_rows;
use super::Sheet;

#[cfg(test)]
#[path = "survey_contour_xlsx_tests.rs"]
mod tests;

const BAD_XLSX: &str = "엑셀(.xlsx) 파일을 읽지 못했습니다. 파일이 손상되었거나 지원하지 않는 형식입니다.";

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
    Ok(parse_worksheet(&sheet_xml, &shared))
}

fn first_sheet_path(entries: &[zip_io::ZipEntry<'_>]) -> Result<Option<String>, &'static str> {
    let (Some(wb), Some(rels)) = (find_entry(entries, "xl/workbook.xml")?, find_entry(entries, "xl/_rels/workbook.xml.rels")?) else {
        return Ok(None);
    };
    let rid = first_tag_attr(&wb, "sheet", "r:id");
    let Some(rid) = rid else { return Ok(None) };
    let mut pos = 0;
    while let Some((attrs, end)) = next_tag(&rels, pos, "Relationship") {
        pos = end;
        if attr_of(attrs, "Id").as_deref() == Some(rid.as_str()) {
            if let Some(target) = attr_of(attrs, "Target") {
                let norm = target.replace('\\', "/");
                if let Some(stripped) = norm.strip_prefix('/') {
                    return Ok(Some(stripped.to_owned()));
                }
                if norm.starts_with("xl/") {
                    return Ok(Some(norm));
                }
                return Ok(Some(format!("xl/{norm}")));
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
    let mut text = String::new();
    let mut pos = 0;
    while let Some((body, end)) = next_element_body(fragment, pos, "t") {
        pos = end;
        text.push_str(&unescape_xml(body));
    }
    text
}

fn parse_worksheet(xml: &str, shared: &[String]) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut pos = 0;
    while let Some((row_body, row_end)) = next_element_body(xml, pos, "row") {
        pos = row_end;
        let mut cells: Vec<String> = Vec::new();
        let mut cpos = 0;
        let mut next_col = 0_usize;
        while let Some((attrs, cell_body, cell_end)) = next_cell(row_body, cpos) {
            cpos = cell_end;
            let col = attr_of(attrs, "r").and_then(|r| col_index(&r)).unwrap_or(next_col);
            next_col = col + 1;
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
                cells.resize(col + 1, String::new());
            }
            cells[col] = val;
        }
        rows.push(cells);
    }
    rows
}

fn col_index(cell_ref: &str) -> Option<usize> {
    let mut idx = 0_usize;
    let mut any = false;
    for b in cell_ref.bytes() {
        if b.is_ascii_alphabetic() {
            any = true;
            idx = idx.checked_mul(26)?.checked_add(usize::from(b.to_ascii_uppercase() - b'A') + 1)?;
        } else {
            break;
        }
    }
    any.then(|| idx - 1)
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn next_tag<'a>(xml: &'a str, from: usize, want: &str) -> Option<(&'a str, usize)> {
    let mut pos = from;
    while let Some(rel) = xml[pos..].find('<') {
        let lt = pos + rel;
        let after = lt + 1;
        let gt_rel = xml[after..].find('>')?;
        let gt = after + gt_rel;
        let inner = xml[after..gt].trim_end_matches('/');
        if !inner.starts_with('/') && !inner.starts_with('!') && !inner.starts_with('?') {
            let name_end = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
            if local_name(&inner[..name_end]) == local_name(want) {
                return Some((&inner[name_end..], gt + 1));
            }
        }
        pos = gt + 1;
    }
    None
}

fn next_element_body<'a>(xml: &'a str, from: usize, want: &str) -> Option<(&'a str, usize)> {
    let (_, body, end) = next_element(xml, from, want)?;
    Some((body, end))
}

fn next_cell(xml: &str, from: usize) -> Option<(&str, &str, usize)> {
    next_element(xml, from, "c")
}

fn next_element<'a>(xml: &'a str, from: usize, want: &str) -> Option<(&'a str, &'a str, usize)> {
    let mut pos = from;
    while let Some(rel) = xml[pos..].find('<') {
        let lt = pos + rel;
        let after = lt + 1;
        let gt_rel = xml[after..].find('>')?;
        let gt = after + gt_rel;
        let raw = &xml[after..gt];
        if raw.starts_with('/') || raw.starts_with('!') || raw.starts_with('?') {
            pos = gt + 1;
            continue;
        }
        let self_close = raw.ends_with('/');
        let inner = raw.trim_end_matches('/');
        let name_end = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
        let name = &inner[..name_end];
        if local_name(name) != local_name(want) {
            pos = gt + 1;
            continue;
        }
        let attrs = &inner[name_end..];
        if self_close {
            return Some((attrs, "", gt + 1));
        }
        let close_start = find_closing_tag(xml, gt + 1, name)?;
        let close_end = xml[close_start..].find('>')? + close_start + 1;
        return Some((attrs, &xml[gt + 1..close_start], close_end));
    }
    None
}

fn find_closing_tag(xml: &str, from: usize, tag: &str) -> Option<usize> {
    let target = local_name(tag);
    let mut pos = from;
    let mut depth = 1_usize;
    while let Some(rel) = xml[pos..].find('<') {
        let lt = pos + rel;
        let after = lt + 1;
        let gt_rel = xml[after..].find('>')?;
        let gt = after + gt_rel;
        let raw = &xml[after..gt];
        if let Some(close_name) = raw.strip_prefix('/') {
            if local_name(close_name.trim()) == target {
                depth -= 1;
                if depth == 0 {
                    return Some(lt);
                }
            }
        } else if !raw.starts_with('!') && !raw.starts_with('?') && !raw.ends_with('/') {
            let name_end = raw.find(|c: char| c.is_ascii_whitespace()).unwrap_or(raw.len());
            if local_name(&raw[..name_end]) == target {
                depth += 1;
            }
        }
        pos = gt + 1;
    }
    None
}

fn first_tag_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let (attrs, _) = next_tag(xml, 0, tag)?;
    attr_of(attrs, attr)
}

fn attr_of(attrs: &str, want: &str) -> Option<String> {
    let mut rest = attrs;
    while !rest.is_empty() {
        rest = rest.trim_start();
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let after_eq = rest[eq + 1..].trim_start();
        let quote = after_eq.chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let val_start = 1;
        let end = after_eq[val_start..].find(quote)? + val_start;
        let val = &after_eq[val_start..end];
        if key == want || local_name(key) == want {
            return Some(unescape_xml(val));
        }
        rest = &after_eq[end + 1..];
    }
    None
}

fn unescape_xml(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp + 1..];
        let Some(semi) = tail.find(';') else {
            out.push_str(&rest[amp..]);
            return out;
        };
        let ent = &tail[..semi];
        match ent {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let ch = ent.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| ent.strip_prefix('#').and_then(|d| d.parse::<u32>().ok())).and_then(char::from_u32);
                match ch {
                    Some(c) => out.push(c),
                    None => {
                        out.push('&');
                        out.push_str(ent);
                        out.push(';');
                    }
                }
            }
        }
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
    out
}
