//! Tests for single-pass DXF reading: lines, points/texts, curves, polygons, `$INSUNITS`, and escapes.

use super::*;

fn dxf_from_groups(groups: &[(&str, &str)]) -> String {
    groups.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
}

fn mixed_dxf_utf8() -> String {
    dxf_from_groups(&[
        ("0", "SECTION"), ("2", "HEADER"),
        ("9", "$ACADVER"), ("1", "AC1021"),
        ("9", "$DWGCODEPAGE"), ("3", "UTF-8"),
        ("0", "ENDSEC"),
        ("0", "SECTION"), ("2", "ENTITIES"),
        ("0", "LWPOLYLINE"), ("8", "경계선"), ("90", "2"), ("70", "0"),
        ("10", "219800.0"), ("20", "360300.0"),
        ("10", "219900.0"), ("20", "360350.0"),
        ("0", "LWPOLYLINE"), ("8", "유구면"), ("90", "4"), ("70", "1"),
        ("10", "219810.0"), ("20", "360310.0"),
        ("10", "219850.0"), ("20", "360310.0"),
        ("10", "219850.0"), ("20", "360340.0"),
        ("10", "219810.0"), ("20", "360340.0"),
        ("0", "POINT"), ("8", "측점"), ("10", "219820.0"), ("20", "360320.0"),
        ("0", "TEXT"), ("8", "주기"), ("10", "219825.0"), ("20", "360325.0"), ("40", "2.0"), ("1", "1호 주거지"),
        ("0", "ENDSEC"), ("0", "EOF"),
    ])
}

#[test]
fn reads_lines_points_and_texts_preserving_korean_utf8() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("mixed.dxf");
    std::fs::write(&path, mixed_dxf_utf8()).expect("write");

    let got = read_dxf_features(&path).expect("read");
    assert_eq!(got.lines.len(), 2, "open and closed lwpolylines: {:?}", got.lines);
    assert!(got.lines.iter().any(|l| l.layer == "경계선"), "lines: {:?}", got.lines);
    assert_eq!(got.points.len(), 2, "point and text: {:?}", got.points);
    assert!(got.points.iter().any(|p| p.layer == "측점" && p.text.is_none()), "points: {:?}", got.points);
    assert!(got.points.iter().any(|p| p.layer == "주기" && p.text.as_deref() == Some("1호 주거지")), "points: {:?}", got.points);
}

#[test]
fn rejects_invalid_dxf() {
    let dir = tempfile::tempdir().expect("tempdir");
    let bad = dir.path().join("bad.dxf");
    std::fs::write(&bad, b"not a drawing").expect("write");
    assert!(read_dxf_features(&bad).is_err());
    assert!(read_dxf_features(&dir.path().join("missing.dxf")).is_err());
}

#[test]
fn insunits_header_scales_coordinates_and_flattens_3d_z() {
    assert!((insunits_scale(4) - 0.001).abs() < 1e-12);
    assert!((insunits_scale(5) - 0.01).abs() < 1e-12);
    assert!((insunits_scale(6) - 1.0).abs() < 1e-12);
    assert!((insunits_scale(7) - 1000.0).abs() < 1e-12);
    assert!((insunits_scale(0) - 1.0).abs() < 1e-12);

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("units_mm.dxf");
    let dxf = dxf_from_groups(&[
        ("0", "SECTION"), ("2", "HEADER"),
        ("9", "$ACADVER"), ("1", "AC1021"),
        ("9", "$INSUNITS"), ("70", "4"),
        ("0", "ENDSEC"),
        ("0", "SECTION"), ("2", "ENTITIES"),
        ("0", "LINE"), ("8", "등고선"),
        ("10", "219800000.0"), ("20", "360300000.0"), ("30", "120000.0"),
        ("11", "219900000.0"), ("21", "360350000.0"), ("31", "120000.0"),
        ("0", "LINE"), ("8", "경사선"),
        ("10", "219800000.0"), ("20", "360300000.0"), ("30", "10000.0"),
        ("11", "219900000.0"), ("21", "360350000.0"), ("31", "15000.0"),
        ("0", "POINT"), ("8", "측점"), ("10", "219850000.0"), ("20", "360325000.0"), ("30", "50000.0"),
        ("0", "ENDSEC"), ("0", "EOF"),
    ]);
    std::fs::write(&path, dxf).expect("write");

    let got = read_dxf_features(&path).expect("read");
    assert!((got.unit_scale - 0.001).abs() < 1e-12);
    let contour = got.lines.iter().find(|l| l.layer == "등고선").expect("contour");
    // Tolerance: 1e-6 m (exact f64 scale multiplication).
    assert!((contour.points[0][0] - 219_800.0).abs() < 1e-6);
    assert!((contour.points[0][1] - 360_300.0).abs() < 1e-6);
    assert!(contour.elevation.is_some_and(|z| (z - 120.0).abs() < 1e-6), "elevation: {:?}", contour.elevation);
    let slope = got.lines.iter().find(|l| l.layer == "경사선").expect("slope");
    assert_eq!(slope.elevation, None, "varying Z must flatten without uniform elevation");
    assert!((got.points[0].point[0] - 219_850.0).abs() < 1e-6);
    assert!((got.points[0].point[1] - 360_325.0).abs() < 1e-6);
}

#[test]
fn decodes_mif5_unicode_and_mtext_escapes_in_dxf() {
    assert_eq!(decode_cad_text(r"\M+5B0A1\M+5B3AA"), "가나");
    assert_eq!(decode_cad_text(r"\M+58141\M+5C652"), "갂힣");
    assert_eq!(decode_cad_text(r"\M+5A4A1 \M+5A7B3"), "ㄱ ㎡");
    assert_eq!(decode_cad_text(r"\U+AC00\U+B098"), "가나");
    assert_eq!(decode_cad_text(r"{\fMalgun Gothic|b0|i0;1호\P주거지}"), "1호 주거지");
    assert_eq!(decode_cad_text(r"45%%d %%p0.5 %%c100"), "45° ±0.5 Ø100");
    assert_eq!(KS_HANGUL_MASK.iter().map(|w| w.count_ones()).sum::<u32>(), 2350);

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("escapes.dxf");
    let dxf = dxf_from_groups(&[
        ("0", "SECTION"), ("2", "HEADER"),
        ("9", "$ACADVER"), ("1", "AC1021"),
        ("0", "ENDSEC"),
        ("0", "SECTION"), ("2", "ENTITIES"),
        ("0", "TEXT"), ("8", r"\M+5C1D6\M+5B1E2"),
        ("10", "219820.0"), ("20", "360320.0"), ("40", "2.0"),
        ("1", r"1\U+D638 \M+5C1D6\M+5B0C5\M+5C1F6"),
        ("0", "MTEXT"), ("8", "주기"),
        ("10", "219830.0"), ("20", "360330.0"), ("40", "2.0"),
        ("1", r"{\fGulim|b0|i0;\M+5B0A1\M+5B3AA\P2호}"),
        ("0", "ENDSEC"), ("0", "EOF"),
    ]);
    std::fs::write(&path, dxf).expect("write");

    let got = read_dxf_features(&path).expect("read");
    assert!(got.points.iter().any(|p| p.layer == "주기" && p.text.as_deref() == Some("1호 주거지")), "{:?}", got.points);
    assert!(got.points.iter().any(|p| p.layer == "주기" && p.text.as_deref() == Some("가나 2호")), "{:?}", got.points);
}

#[test]
fn single_pass_handles_curves_polygons_and_skips_paperspace() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shapes.dxf");
    let dxf = dxf_from_groups(&[
        ("0", "SECTION"), ("2", "HEADER"),
        ("9", "$ACADVER"), ("1", "AC1021"),
        ("0", "ENDSEC"),
        ("0", "SECTION"), ("2", "ENTITIES"),
        ("0", "CIRCLE"), ("8", "원호"), ("10", "219800.0"), ("20", "360300.0"), ("40", "10.0"),
        ("0", "3DFACE"), ("8", "면도형"),
        ("10", "219810.0"), ("20", "360310.0"), ("30", "5.0"),
        ("11", "219830.0"), ("21", "360310.0"), ("31", "5.0"),
        ("12", "219830.0"), ("22", "360330.0"), ("32", "5.0"),
        ("13", "219810.0"), ("23", "360330.0"), ("33", "5.0"),
        ("0", "LINE"), ("8", "종이공간"), ("67", "1"),
        ("10", "0.0"), ("20", "0.0"), ("11", "420.0"), ("21", "297.0"),
        ("0", "ENDSEC"), ("0", "EOF"),
    ]);
    std::fs::write(&path, dxf).expect("write");

    let got = read_dxf_features(&path).expect("read");
    assert!(got.lines.iter().any(|l| l.layer == "원호" && l.points.len() >= 8), "circle tessellated: {:?}", got.lines);
    assert!(got.lines.iter().all(|l| l.layer != "종이공간"), "paperspace skipped: {:?}", got.lines);
    assert!(!got.polygons.is_empty(), "3DFACE polygon read: {:?}", got.polygons);
}
