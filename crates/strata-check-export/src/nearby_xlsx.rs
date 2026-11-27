//! Standard minimal OOXML `.xlsx` writer for nearby heritage export
//! (`target/cpp-ref/src/core/NearbyHeritageExport.cpp:13-72`).
//! Uses the existing workspace `zip` crate with the 5 mandatory OOXML parts (no `xl/styles.xml`).

use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use strata_types::error::{StrataError, StrataResult};
use zip::write::SimpleFileOptions;

use crate::nearby_collect::NearbyHeritageItem;

/// Worksheet name matching C++ `NearbyHeritageExport.cpp:24`.
pub const NEARBY_XLSX_SHEET_NAME: &str = "주변유적_현황";

/// Exact 17 column headers matching C++ `NearbyHeritageExport.cpp:31-37`.
pub const NEARBY_XLSX_HEADERS: [&str; 17] = [
    "연번",
    "자료구분",
    "레이어명",
    "유적명",
    "유산코드",
    "보고서명(서지)",
    "사업명",
    "소재지",
    "조사기관",
    "시대",
    "유적유무",
    "허가번호",
    "반경구분",
    "방향",
    "거리(m)",
    "방위각(도)",
    "위치설명",
];

const CONTENT_TYPES_XML: &str = "\
<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
</Types>";

const ROOT_RELS_XML: &str = "\
<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>";

const WORKBOOK_XML: &str = "\
<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"주변유적_현황\" sheetId=\"1\" r:id=\"rId1\"/></sheets>\
</workbook>";

const WORKBOOK_RELS_XML: &str = "\
<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
</Relationships>";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Writes `items` into a standard 5-entry OOXML `.xlsx` at `path` using atomic temp-file replacement.
///
/// # Errors
/// Returns `StrataError::Export` if the path is empty, parent creation fails, ZIP serialization fails,
/// or atomic rename fails.
pub fn export_nearby_heritage_xlsx(path: &Path, items: &[NearbyHeritageItem]) -> StrataResult<()> {
    if path.as_os_str().is_empty() {
        return Err(StrataError::Export(
            "엑셀 저장 경로가 비어 있습니다.".to_owned(),
        ));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = unique_temp_path(path);
    let write_res = write_ooxml_zip(&tmp, items);
    if let Err(err) = write_res {
        cleanup_file(&tmp);
        return Err(err);
    }
    replace_atomically(&tmp, path)
}

fn unique_temp_path(target: &Path) -> PathBuf {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let stem = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("nearby");
    let pid = std::process::id();
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{stem}.{pid}.{seq}.tmp"))
}

fn write_ooxml_zip(tmp: &Path, items: &[NearbyHeritageItem]) -> StrataResult<()> {
    let file = std::fs::File::create(tmp)?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let write_entry = |z: &mut zip::ZipWriter<std::fs::File>, name: &str, body: &[u8]| -> StrataResult<()> {
        z.start_file(name, opts)
            .map_err(|e| StrataError::Export(e.to_string()))?;
        z.write_all(body)?;
        Ok(())
    };

    write_entry(&mut zip, "[Content_Types].xml", CONTENT_TYPES_XML.as_bytes())?;
    write_entry(&mut zip, "_rels/.rels", ROOT_RELS_XML.as_bytes())?;
    write_entry(&mut zip, "xl/workbook.xml", WORKBOOK_XML.as_bytes())?;
    write_entry(&mut zip, "xl/_rels/workbook.xml.rels", WORKBOOK_RELS_XML.as_bytes())?;
    let sheet_xml = build_sheet_xml(items);
    write_entry(&mut zip, "xl/worksheets/sheet1.xml", sheet_xml.as_bytes())?;

    let file = zip
        .finish()
        .map_err(|e| StrataError::Export(e.to_string()))?;
    file.sync_all()?;
    Ok(())
}

fn replace_atomically(tmp: &Path, target: &Path) -> StrataResult<()> {
    if target.is_dir() {
        cleanup_file(tmp);
        return Err(StrataError::Export(format!(
            "엑셀 저장 대상이 폴더입니다: {}",
            target.display()
        )));
    }
    if std::fs::rename(tmp, target).is_ok() {
        return Ok(());
    }
    // Windows fallback when target already exists and direct rename is rejected: backup -> move -> remove backup.
    let backup = unique_temp_path(target);
    let had_target = target.exists();
    if had_target {
        if let Err(err) = std::fs::rename(target, &backup) {
            cleanup_file(tmp);
            return Err(StrataError::Export(format!(
                "엑셀 파일을 저장하지 못했습니다: {} ({err})",
                target.display()
            )));
        }
    }
    if let Err(err) = std::fs::rename(tmp, target) {
        cleanup_file(tmp);
        if had_target && std::fs::rename(&backup, target).is_err() {
            return Err(StrataError::Export(format!(
                "엑셀 파일 교체 및 원본 복구에 실패했습니다: {} ({err})",
                target.display()
            )));
        }
        return Err(StrataError::Export(format!(
            "엑셀 파일을 저장하지 못했습니다: {} ({err})",
            target.display()
        )));
    }
    if had_target {
        cleanup_file(&backup);
    }
    Ok(())
}

fn cleanup_file(path: &Path) {
    drop(std::fs::remove_file(path));
}

fn build_sheet_xml(items: &[NearbyHeritageItem]) -> String {
    let mut xml = String::with_capacity(512 + items.len() * 384);
    xml.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <sheetData>",
    );
    xml.push_str("<row r=\"1\">");
    for (col_idx, header) in NEARBY_XLSX_HEADERS.iter().enumerate() {
        push_inline_str_cell(&mut xml, col_idx, 1, header);
    }
    xml.push_str("</row>");

    for (idx, it) in items.iter().enumerate() {
        let row_num = idx + 2;
        let _ = write!(xml, "<row r=\"{row_num}\">");
        push_number_cell(&mut xml, 0, row_num, i64::try_from(idx + 1).unwrap_or(i64::MAX));
        let texts = [
            it.dataset_name.as_str(),
            it.layer_name.as_str(),
            it.site_name.as_str(),
            it.heritage_code.as_str(),
            it.report_name.as_str(),
            it.project_name.as_str(),
            it.site_address.as_str(),
            it.institution.as_str(),
            it.era.as_str(),
            it.heritage_presence.as_str(),
            it.permit_number.as_str(),
            it.radius_label.as_str(),
            it.direction.as_str(),
        ];
        for (offset, val) in texts.iter().enumerate() {
            push_inline_str_cell(&mut xml, offset + 1, row_num, val);
        }
        push_number_cell(&mut xml, 14, row_num, i64::from(it.distance_meters));
        let az = if it.azimuth_deg < 0.0 || !it.azimuth_deg.is_finite() {
            "-".to_owned()
        } else {
            format!("{:.1}", it.azimuth_deg)
        };
        push_inline_str_cell(&mut xml, 15, row_num, &az);
        push_inline_str_cell(&mut xml, 16, row_num, &it.description);
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

fn col_letter(col_idx: usize) -> char {
    char::from(b'A'.saturating_add(u8::try_from(col_idx).unwrap_or(0)))
}

fn push_number_cell(xml: &mut String, col_idx: usize, row_num: usize, value: i64) {
    let col = col_letter(col_idx);
    let _ = write!(xml, "<c r=\"{col}{row_num}\"><v>{value}</v></c>");
}

fn push_inline_str_cell(xml: &mut String, col_idx: usize, row_num: usize, value: &str) {
    let col = col_letter(col_idx);
    let _ = write!(xml, "<c r=\"{col}{row_num}\" t=\"inlineStr\"><is><t>");
    push_xml_escaped(xml, value);
    xml.push_str("</t></is></c>");
}

/// Escapes all 5 XML predefined entities and strips illegal XML 1.0 characters
/// (C0/C1 control characters except TAB/LF/CR, plus U+FFFE and U+FFFF).
fn push_xml_escaped(out: &mut String, input: &str) {
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\u{FFFE}' | '\u{FFFF}' => {}
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
}

#[cfg(test)]
#[path = "nearby_xlsx_tests.rs"]
mod tests;
