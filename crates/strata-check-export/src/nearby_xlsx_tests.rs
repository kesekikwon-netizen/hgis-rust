//! TDD tests for standard 5-entry OOXML 17-column `.xlsx` export (`NearbyHeritageExport.cpp:13-72`).

use std::io::Read;

use crate::nearby_collect::NearbyHeritageItem;
use crate::nearby_xlsx::{export_nearby_heritage_xlsx, NEARBY_XLSX_HEADERS};

fn sample_item() -> NearbyHeritageItem {
    NearbyHeritageItem {
        dataset_name: "매장유산유존지역".to_owned(),
        layer_name: "매장유산유존지역 · 경주".to_owned(),
        site_name: "A&B <유적> \"1호\" '북'".to_owned(),
        heritage_code: "HC-001".to_owned(),
        report_name: "경주 보고서".to_owned(),
        project_name: "도로개설".to_owned(),
        site_address: "경주시 인왕동".to_owned(),
        institution: "문화재연구원".to_owned(),
        era: "삼국시대".to_owned(),
        heritage_presence: "유적확인".to_owned(),
        permit_number: "2025-123".to_owned(),
        radius_label: "500m 이내".to_owned(),
        direction: "북동".to_owned(),
        distance_meters: 125,
        azimuth_deg: 45.3,
        description: "조사구역에서 북동쪽으로 약 125m".to_owned(),
        feature_key: "code:HC-001".to_owned(),
    }
}

#[test]
fn nearby_xlsx_writes_five_ooxml_entries_sheet_name_and_17_headers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = dir.path().join("nearby.xlsx");
    export_nearby_heritage_xlsx(&out, &[sample_item()]).expect("export xlsx");

    let file = std::fs::File::open(&out).expect("open xlsx");
    let mut archive = zip::ZipArchive::new(file).expect("valid zip");

    let required = [
        "[Content_Types].xml",
        "_rels/.rels",
        "xl/workbook.xml",
        "xl/_rels/workbook.xml.rels",
        "xl/worksheets/sheet1.xml",
    ];
    for entry in required {
        assert!(
            archive.by_name(entry).is_ok(),
            "missing required OOXML entry: {entry}"
        );
    }

    let read_str = |arch: &mut zip::ZipArchive<std::fs::File>, name: &str| -> String {
        let mut s = String::new();
        arch.by_name(name)
            .expect(name)
            .read_to_string(&mut s)
            .expect("read xml");
        s
    };

    let ct = read_str(&mut archive, "[Content_Types].xml");
    assert!(ct.contains("Extension=\"rels\""), "missing rels default");
    assert!(ct.contains("/xl/workbook.xml"), "missing workbook override");
    assert!(ct.contains("/xl/worksheets/sheet1.xml"), "missing sheet1 override");

    let wb = read_str(&mut archive, "xl/workbook.xml");
    assert!(wb.contains("name=\"주변유적_현황\""), "sheet name mismatch: {wb}");

    let sheet = read_str(&mut archive, "xl/worksheets/sheet1.xml");
    assert_eq!(NEARBY_XLSX_HEADERS.len(), 17);
    for header in NEARBY_XLSX_HEADERS {
        assert!(
            sheet.contains(&format!("<is><t>{header}</t></is>")),
            "missing inlineStr header {header}"
        );
    }
    assert!(sheet.contains("t=\"inlineStr\""), "must use inlineStr cells");
}

#[test]
fn nearby_xlsx_escapes_all_five_xml_entities_and_parses_cleanly() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = dir.path().join("escape.xlsx");
    let mut inside = sample_item();
    inside.azimuth_deg = -1.0;
    inside.distance_meters = 0;
    inside.direction = "조사구역 내".to_owned();
    inside.radius_label = "조사구역 내".to_owned();
    inside.description = "조사구역 내 (0m)".to_owned();
    export_nearby_heritage_xlsx(&out, &[sample_item(), inside]).expect("export xlsx");

    let file = std::fs::File::open(&out).expect("open xlsx");
    let mut archive = zip::ZipArchive::new(file).expect("valid zip");
    let mut xml = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .expect("sheet1")
        .read_to_string(&mut xml)
        .expect("read");

    assert!(
        xml.contains("A&amp;B &lt;유적&gt; &quot;1호&quot; &apos;북&apos;"),
        "XML escaping incomplete: {xml}"
    );
    assert!(xml.contains("<is><t>-</t></is>"), "negative azimuth should render as '-'");
    assert!(xml.contains("<is><t>45.3</t></is>"), "azimuth should render with 1 decimal");

    // Verify well-formed XML via quick-xml parser.
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(quick_xml::events::Event::Eof) => break,
            Ok(_) => {}
            Err(e) => panic!("invalid XML in sheet1.xml: {e}"),
        }
        buf.clear();
    }
}

#[test]
fn nearby_xlsx_atomically_overwrites_existing_file_without_leaving_temp() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = dir.path().join("overwrite.xlsx");
    std::fs::write(&out, b"old-corrupt-bytes").expect("seed old file");

    export_nearby_heritage_xlsx(&out, &[sample_item()]).expect("overwrite xlsx");
    let file = std::fs::File::open(&out).expect("open overwritten");
    let mut archive = zip::ZipArchive::new(file).expect("valid zip after overwrite");
    assert!(archive.by_name("xl/worksheets/sheet1.xml").is_ok());

    let leftover: Vec<_> = std::fs::read_dir(dir.path())
        .expect("read dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_name() != "overwrite.xlsx")
        .collect();
    assert!(leftover.is_empty(), "temp files left behind: {leftover:?}");
}

#[test]
fn nearby_xlsx_strips_c0_controls_and_xml_noncharacters_while_preserving_whitespace() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = dir.path().join("controls.xlsx");
    let mut item = sample_item();
    let mut dirty = String::from("시작");
    for code in (0x00u32..=0x08)
        .chain([0x0B, 0x0C])
        .chain(0x0E..=0x1F)
        .chain([0xFFFE, 0xFFFF])
    {
        if let Some(ch) = char::from_u32(code) {
            dirty.push(ch);
        }
    }
    dirty.push_str("\t탭\n줄바꿈\r끝");
    item.site_name = dirty;

    export_nearby_heritage_xlsx(&out, &[item]).expect("export sanitized xlsx");
    let file = std::fs::File::open(&out).expect("open xlsx");
    let mut archive = zip::ZipArchive::new(file).expect("valid zip");
    let mut xml = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .expect("sheet1")
        .read_to_string(&mut xml)
        .expect("read xml");

    assert!(
        xml.contains("시작\t탭\n줄바꿈\r끝"),
        "expected valid whitespace preserved and controls/nonchars stripped: {xml}"
    );
    assert!(!xml.contains('\u{FFFE}'), "U+FFFE must be stripped");
    assert!(!xml.contains('\u{FFFF}'), "U+FFFF must be stripped");
    for code in (0x00u32..=0x08).chain([0x0B, 0x0C]).chain(0x0E..=0x1F) {
        let ch = char::from_u32(code).expect("valid char");
        assert!(!xml.contains(ch), "illegal C0 control U+{code:04X} must be stripped");
    }

    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(quick_xml::events::Event::Eof) => break,
            Ok(_) => {}
            Err(e) => panic!("invalid XML after control/nonchar sanitization: {e}"),
        }
        buf.clear();
    }
}

#[test]
fn nearby_xlsx_rejects_directory_target_without_leaving_temp_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target_dir = dir.path().join("output_folder");
    std::fs::create_dir(&target_dir).expect("create target dir");

    let res = export_nearby_heritage_xlsx(&target_dir, &[sample_item()]);
    assert!(res.is_err(), "exporting onto a directory path must return Err");
    assert!(target_dir.is_dir(), "target directory must remain intact");

    let leftover: Vec<_> = std::fs::read_dir(dir.path())
        .expect("read parent dir")
        .filter_map(Result::ok)
        .filter(|e| e.file_name() != "output_folder")
        .collect();
    assert!(leftover.is_empty(), "temp files left behind on directory error: {leftover:?}");
}
