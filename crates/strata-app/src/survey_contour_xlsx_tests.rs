//! Tests for `.xlsx` (W-29) and legacy `.xls` contour sheet reading.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::super::{contour_preview, contour_xyz};

fn make_xlsx(entries: &[(&str, &str)], method: CompressionMethod) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(method);
        for (name, body) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }
    buf.into_inner()
}

fn shared_strings_workbook(method: CompressionMethod) -> Vec<u8> {
    let workbook = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="측량점" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
</Relationships>"#;
    let shared = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="4" uniqueCount="4">
  <si><t>점번호</t></si>
  <si><t>X</t></si>
  <si><t>Y</t></si>
  <si><t>표고</t></si>
</sst>"#;
    let sheet = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1">
      <c r="A1" t="s"><v>0</v></c>
      <c r="B1" t="s"><v>1</v></c>
      <c r="C1" t="s"><v>2</v></c>
      <c r="D1" t="s"><v>3</v></c>
    </row>
    <row r="2"><c r="A2"><v>1</v></c><c r="B2"><v>200000</v></c><c r="C2"><v>500000</v></c><c r="D2"><v>10</v></c></row>
    <row r="3"><c r="A3"><v>2</v></c><c r="B3"><v>200010</v></c><c r="C3"><v>500000</v></c><c r="D3"><v>12.5</v></c></row>
    <row r="4"><c r="A4"><v>3</v></c><c r="B4"><v>200000</v></c><c r="C4"><v>500010</v></c><c r="D4"><v>11</v></c></row>
    <row r="5"><c r="A5"><v>4</v></c><c r="B5"><v>200010</v></c><c r="C5"><v>500010</v></c><c r="D5"><v>15.25</v></c></row>
  </sheetData>
</worksheet>"#;
    make_xlsx(
        &[
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/sharedStrings.xml", shared),
            ("xl/worksheets/sheet2.xml", sheet),
        ],
        method,
    )
}

#[test]
fn reads_deflated_xlsx_with_shared_strings_and_korean_headers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("survey.xlsx");
    std::fs::write(&path, shared_strings_workbook(CompressionMethod::Deflated)).unwrap();
    let p = path.display().to_string();
    assert_eq!(contour_preview(&p, 0.5, true), "점 4개, 표고 10.0–15.3 m. 등고선 약 10줄.");
    let pts = contour_xyz(&p, true).unwrap();
    assert_eq!(pts.len(), 4);
    assert!(pts.iter().any(|pt| (pt[0] - 200_010.0).abs() < 1e-6 && (pt[2] - 15.25).abs() < 1e-6));
}

#[test]
fn reads_stored_xlsx_with_inline_strings_and_sparse_columns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inline.xlsx");
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1">
      <c r="A1" t="inlineStr"><is><t>X</t></is></c>
      <c r="B1" t="inlineStr"><is><t>비고</t></is></c>
      <c r="C1" t="inlineStr"><is><t>Y</t></is></c>
      <c r="D1" t="inlineStr"><is><t>Z</t></is></c>
    </row>
    <row r="2">
      <c r="A2"><v>0</v></c>
      <c r="C2"><v>0</v></c>
      <c r="D2"><v>10</v></c>
    </row>
    <row r="3">
      <c r="A3"><v>10</v></c>
      <c r="C3"><v>0</v></c>
      <c r="D3"><v>14</v></c>
    </row>
    <row r="4">
      <c r="A4"><v>0</v></c>
      <c r="C4"><v>10</v></c>
      <c r="D4"><v>12</v></c>
    </row>
  </sheetData>
</worksheet>"#;
    std::fs::write(&path, make_xlsx(&[("xl/worksheets/sheet1.xml", sheet)], CompressionMethod::Stored)).unwrap();
    let p = path.display().to_string();
    assert_eq!(contour_preview(&p, 1.0, false), "점 3개, 표고 10.0–14.0 m. 등고선 약 4줄.");
}

#[test]
fn rejects_corrupt_xlsx_and_guides_legacy_xls_users() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.xlsx");
    std::fs::write(&bad, b"not a zip archive").unwrap();
    let bad_text = contour_preview(&bad.display().to_string(), 0.5, true);
    assert!(!bad_text.contains("W-29"), "must not defer: {bad_text}");
    assert!(!bad_text.contains("점 "), "must not invent counts: {bad_text}");

    let xls = dir.path().join("old.xls");
    std::fs::write(&xls, b"\xD0\xCF\x11\xE0legacy").unwrap();
    let xls_text = contour_preview(&xls.display().to_string(), 0.5, true);
    assert!(xls_text.contains(".xlsx") && xls_text.contains(".csv"), "{xls_text}");
    assert!(!xls_text.contains("W-29"), "must not show DEFERRED_BINARY: {xls_text}");
}

#[test]
fn rejects_oversized_column_ref_without_oom_or_panic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bomb_col.xlsx");
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="ZZZZZZZ1"><v>1</v></c></row>
  </sheetData>
</worksheet>"#;
    std::fs::write(&path, make_xlsx(&[("xl/worksheets/sheet1.xml", sheet)], CompressionMethod::Deflated)).unwrap();
    let text = contour_preview(&path.display().to_string(), 0.5, true);
    assert!(text.contains("읽지 못했습니다"), "expected clean error for ZZZZZZZ1: {text}");
}

#[test]
fn skips_phonetic_rph_and_normalizes_dot_slash_target() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rph.xlsx");
    let wb = r#"<?xml version="1.0" encoding="UTF-8"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
          xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="s" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="./worksheets/sheet1.xml"/>
</Relationships>"#;
    let shared = r#"<?xml version="1.0" encoding="UTF-8"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <si><t>X</t><rPh sb="0" eb="1"><t>엑스</t></rPh></si>
  <si><t>Y</t><rPh sb="0" eb="1"><t>와이</t></rPh></si>
  <si><t>표고</t><rPh sb="0" eb="2"><t>표고읽기</t></rPh></si>
</sst>"#;
    let sheet = r#"<?xml version="1.0" encoding="UTF-8"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>
    <row r="2"><c r="A2"><v>0</v></c><c r="B2"><v>0</v></c><c r="C2"><v>10</v></c></row>
    <row r="3"><c r="A3"><v>10</v></c><c r="B3"><v>0</v></c><c r="C3"><v>12</v></c></row>
  </sheetData>
</worksheet>"#;
    std::fs::write(
        &path,
        make_xlsx(
            &[
                ("xl/workbook.xml", wb),
                ("xl/_rels/workbook.xml.rels", rels),
                ("xl/sharedStrings.xml", shared),
                ("xl/worksheets/sheet1.xml", sheet),
            ],
            CompressionMethod::Deflated,
        ),
    )
    .unwrap();
    assert_eq!(contour_preview(&path.display().to_string(), 1.0, false), "점 2개, 표고 10.0–12.0 m. 등고선 약 2줄.");
}
