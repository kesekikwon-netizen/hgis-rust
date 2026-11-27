use super::{embed_face, embed_face_from_bytes, load_face_from_sources};

#[test]
fn the_subset_still_has_the_hangul_glyph() {
    let face = embed_face("유구배치도".chars()).expect("a Hangul face");
    let parsed = ttf_parser::Face::parse(&face.ttf, 0).expect("subset font");
    let gid = ttf_parser::GlyphId(*face.cid.get(&'유').expect("유 is in the subset"));
    assert!(gid.0 > 0);
    assert!(parsed.glyph_bounding_box(gid).is_some(), "유 has no outline");
}

#[test]
fn embedded_ibm_plex_fallback_works_without_system_or_exe_fonts() {
    let (family, bytes) = load_face_from_sources(None, None, true).expect("embedded IBM Plex Sans KR fallback");
    assert_eq!(family, "IBM Plex Sans KR");
    assert!(!bytes.is_empty());
    let face = embed_face_from_bytes(family, &bytes, "유구배치도".chars()).expect("subset embedded face");
    assert!(!face.ttf.is_empty());
    let parsed = ttf_parser::Face::parse(&face.ttf, 0).expect("valid subset TTF");
    let gid = ttf_parser::GlyphId(*face.cid.get(&'유').expect("유 glyph"));
    assert!(gid.0 > 0 && parsed.glyph_bounding_box(gid).is_some());
}

#[test]
fn corrupt_external_font_falls_back_to_embedded_ibm_plex() {
    let dir = std::env::temp_dir().join(format!("strata_layout_c07_test_{}", std::process::id()));
    let font_dir = dir.join("data").join("fonts");
    std::fs::create_dir_all(&font_dir).expect("mkdir");
    let bad_path = font_dir.join("IBMPlexSansKR-Regular.ttf");
    std::fs::write(&bad_path, b"not a real ttf font payload 123456").expect("write corrupt");
    let loaded = load_face_from_sources(Some(&dir), None, true);
    let _ = std::fs::remove_dir_all(&dir);
    let (family, bytes) = loaded.expect("fallback after corrupt file");
    assert_eq!(family, "IBM Plex Sans KR");
    assert!(ttf_parser::Face::parse(&bytes, 0).is_ok());
}
