//! Tests for reading lines, points/texts, and polygons from DXF drawings including Korean names.

use super::*;

fn mixed_dxf_utf8() -> String {
    let groups: &[(&str, &str)] = &[
        ("0", "SECTION"),
        ("2", "HEADER"),
        ("9", "$ACADVER"),
        ("1", "AC1021"),
        ("9", "$DWGCODEPAGE"),
        ("3", "UTF-8"),
        ("0", "ENDSEC"),
        ("0", "SECTION"),
        ("2", "ENTITIES"),
        ("0", "LWPOLYLINE"),
        ("8", "경계선"),
        ("90", "2"),
        ("70", "0"),
        ("10", "219800.0"),
        ("20", "360300.0"),
        ("10", "219900.0"),
        ("20", "360350.0"),
        ("0", "LWPOLYLINE"),
        ("8", "유구면"),
        ("90", "4"),
        ("70", "1"),
        ("10", "219810.0"),
        ("20", "360310.0"),
        ("10", "219850.0"),
        ("20", "360310.0"),
        ("10", "219850.0"),
        ("20", "360340.0"),
        ("10", "219810.0"),
        ("20", "360340.0"),
        ("0", "POINT"),
        ("8", "측점"),
        ("10", "219820.0"),
        ("20", "360320.0"),
        ("0", "TEXT"),
        ("8", "주기"),
        ("10", "219825.0"),
        ("20", "360325.0"),
        ("40", "2.0"),
        ("1", "1호 주거지"),
        ("0", "ENDSEC"),
        ("0", "EOF"),
    ];
    groups.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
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
