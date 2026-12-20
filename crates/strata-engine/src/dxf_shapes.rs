//! Single-pass DXF drawing reader through GDAL's DXF driver (`KaCadImport.cpp`, `CadDrawingReader.cpp`).
//!
//! Reads lines (with uniform elevation), points/texts, polygons, curves, and nested blocks in one pass,
//! applies `$INSUNITS` scaling, flattens 3D Z cleanly, and decodes AutoCAD `\M+5` / `\U+` / MTEXT escapes.

use std::path::Path;

use gdal::config::{clear_thread_local_config_option, get_thread_local_config_option, set_thread_local_config_option};
use gdal::vector::{geometry_type_flatten, FieldValue, Geometry, LayerAccess, OGRwkbGeometryType};
use gdal::{Dataset, DatasetOptions, GdalOpenFlags, Metadata};

use crate::dxf_lines::DxfLine;
use crate::EngineError;

#[cfg(test)]
#[path = "dxf_shapes_tests.rs"]
mod tests;

/// One point or text entity of a DXF drawing, in metres (after `$INSUNITS` scaling).
#[derive(Debug, Clone, PartialEq)]
pub struct DxfPoint { pub layer: String, pub point: [f64; 2], pub text: Option<String> }

/// One polygon entity of a DXF drawing, in metres (after `$INSUNITS` scaling).
#[derive(Debug, Clone, PartialEq)]
pub struct DxfPolygon { pub layer: String, pub rings: Vec<Vec<[f64; 2]>> }

/// All supported entities read from a DXF drawing in a single pass.
#[derive(Debug, Clone, PartialEq)]
pub struct DxfFeatures {
    pub lines: Vec<DxfLine>,
    pub points: Vec<DxfPoint>,
    pub polygons: Vec<DxfPolygon>,
    pub others: u64,
    /// Scale factor applied from DXF HEADER `$INSUNITS` (`1.0` for metres or unitless).
    pub unit_scale: f64,
}

impl Default for DxfFeatures {
    fn default() -> Self { Self { lines: Vec::new(), points: Vec::new(), polygons: Vec::new(), others: 0, unit_scale: 1.0 } }
}

impl DxfFeatures {
    /// Scales all XY coordinates and uniform line elevations by `factor`.
    pub fn scale_coords(&mut self, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 || (factor - 1.0).abs() <= 1e-12 { return; }
        for l in &mut self.lines {
            for p in &mut l.points { *p = [p[0] * factor, p[1] * factor]; }
            if let Some(z) = &mut l.elevation { *z *= factor; }
        }
        for p in &mut self.points { p.point = [p.point[0] * factor, p.point[1] * factor]; }
        for g in &mut self.polygons { for r in &mut g.rings { for p in r { *p = [p[0] * factor, p[1] * factor]; } } }
        self.unit_scale *= factor;
    }
}

/// Maps DXF HEADER `$INSUNITS` code to a metre multiplier (mm=4, cm=5, m=6, km=7; ignore unitless=0).
#[must_use]
pub fn insunits_scale(code: i32) -> f64 {
    match code { 4 => 0.001, 5 => 0.01, 6 => 1.0, 7 => 1000.0, _ => 1.0 }
}

/// 11,172-bit mask of KS X 1001 Hangul syllables (`0xB0A1..=0xC8FE`, 2,350 bits) inside `U+AC00..=U+D7A3`;
/// its complement (8,822 bits) gives UHC extended Hangul (`0x8141..=0xC652`) in exact Unicode order.
const KS_HANGUL_MASK: [u64; 175] = [
    0x1303B0113EFF0793, 0x0593000011102801, 0x3B019703B0111E7B, 0x306B959300A01112, 0x113032011102B051, 0xB879300A011102B0, 0x0080001030011306, 0x93000011100B0113, 0x0593000000102B03, 0x3B011323B051746B, 0x7000000000001030, 0x111029001303B011,
    0xB015300000012180, 0x020000303001030E, 0x1300000010230111, 0x0113030010106B81, 0x0000010030111013, 0x3000000022B85530, 0x113AFB079702B011, 0x00000021011303B0, 0x03B011383B0D1B00, 0x1300000111330113, 0x00000100111C2B05, 0x2A011300B0111000,
    0x1010000102B01930, 0x1030030111000000, 0x0011146B07130230, 0x8FB8F9742B051300, 0x00000000103B0113, 0x01134AB0D9700000, 0x000011030011103B, 0x100001112AB15930, 0x00100B0111010000, 0x0000102B01130000, 0x02A0111020000101, 0x0102B05930210111,
    0x011307B019300000, 0x00000003B011383B, 0x383B0D1300000000, 0x000010000103B011, 0x0010102001130000, 0x0000011000000100, 0x0002181130000000, 0x0111000000100000, 0x0B01930000000023, 0x302B011100301110, 0x01303B0113C7B011, 0xB011300000000280,
    0x03B011302B011383, 0x1102B011300A0011, 0x0111010000002000, 0x2B011302A011102B, 0x3000000101000010, 0x11302B0113029011, 0xB0113000000066B0, 0x07B0113A6B07D302, 0x1300000000200103, 0x011303B011386B05, 0x2B051B00000010B8, 0x1000000003000110,
    0x79700A011102A011, 0x0000100A0111A2B0, 0x0090111000011100, 0x9300000000090111, 0x011322B0F9F2BB05, 0x000000002001323B, 0x303B019306B05930, 0x117000001123A011, 0x00001010001102B0, 0x0000011003011301, 0x01010010162B0793, 0x0111020011300000,
    0x00000000B0113029, 0x383B05130EB05130, 0x000001000303B011, 0x0000103901930000, 0x000000003B000302, 0x0000000000230113, 0x0001000000100000, 0x0000000290113020, 0x1000000000000000, 0x0000030111020000, 0xB079B02B01130000, 0x02B011303B011323,
    0x1343B0D9F0210111, 0x011103B011303B01, 0x20011322B0517020, 0x300B011101901110, 0x0016AB019302B011, 0xB011302101130100, 0x02B0313029010302, 0x1B42B81930000000, 0x0000033011383301, 0x3305130000000020, 0x0000000000001110, 0x0130230593000001,
    0x3011101000010100, 0x0230113000000100, 0x1100000010100001, 0x8513020000000000, 0x2B01130010111003, 0x303B011363B87730, 0x7B30020111A2B091, 0xF0D1702B011357F0, 0x0AB971301B0111E3, 0x13029001303B0113, 0x071302B011302B01, 0x230113033011302B,
    0x30AB011302B01130, 0x7130090111FEB411, 0xB011307B05D347B8, 0x0000111021015303, 0x1102B011306B0513, 0x0513000000103301, 0x30000102A01038EB, 0x3020001302B01110, 0x001010000102B071, 0x1011100B01130000, 0x000000002B011300, 0x1303B095366B0593,
    0x0000020001103B01, 0x20000103B0113000, 0x3000000001000010, 0x00101001030AB011, 0x0000000301110100, 0x0300001023011302, 0x0100000010000000, 0x0000029000100000, 0x7B01538630113000, 0x0021015103B01130, 0x11303B0113000000, 0x00011010001102B0,
    0x020011102B011302, 0x0102B01110000000, 0x000102B011300100, 0x2B01110000011010, 0x002B011302101110, 0x11302B0393000000, 0x0000303B011302B0, 0x03B0193000000002, 0x0103B011102B0113, 0x011302B011300000, 0x0001010200001021, 0x102B011300000010,
    0x1130200001020011, 0x30113001011102B0, 0x02B0113000000002, 0x0103B011303B0313, 0x0513000000002000, 0x10001102B011303B, 0x142B011300000110, 0x0110000001000001, 0xB011300000010280, 0x0000001010000102, 0x9302101110230113, 0x0113003011100B05,
    0x3B011323B051702B, 0x3000000000000030, 0x11102B011303B011, 0xB011300A01010330, 0x0000000020000102, 0x9300A01110000011, 0x0000020000102B05, 0x2901110090111000, 0x3000000000B01110, 0x11302B211302B011, 0x00000020000103B0, 0x02B011302B051300,
    0x13002011103B0113, 0x0013028011322B21, 0x0A011102A0113028, 0x3021011102921130, 0x11302B0113020011, 0x3011122B03D30290, 0x000000002B011302,
];

fn kth_hangul(mut rank: u32, want_ks: bool) -> Option<char> {
    for (wi, &word) in KS_HANGUL_MASK.iter().enumerate() {
        let valid = if wi == 174 { (1_u64 << 36) - 1 } else { u64::MAX };
        let bits = (if want_ks { word } else { !word }) & valid;
        let cnt = bits.count_ones();
        if rank < cnt {
            let mut rem = bits;
            for _ in 0..rank { rem &= rem - 1; }
            return char::from_u32(0xAC00 + u32::try_from(wi).ok()? * 64 + rem.trailing_zeros());
        }
        rank -= cnt;
    }
    None
}

fn uhc_col(b: u8, max: u8) -> Option<u32> {
    match b { 0x41..=0x5A => Some(u32::from(b - 0x41)), 0x61..=0x7A => Some(26 + u32::from(b - 0x61)), 0x81..=0xFE if b <= max => Some(52 + u32::from(b - 0x81)), _ => None }
}

fn cp949_pair_to_char(b0: u8, b1: u8) -> Option<char> {
    match (b0, b1) {
        (0xB0..=0xC8, 0xA1..=0xFE) => kth_hangul(u32::from(b0 - 0xB0) * 94 + u32::from(b1 - 0xA1), true),
        (0x81..=0xA0, _) => uhc_col(b1, 0xFE).and_then(|c| kth_hangul(u32::from(b0 - 0x81) * 178 + c, false)),
        (0xA1..=0xC5, 0x41..=0xA0) => uhc_col(b1, 0xA0).and_then(|c| kth_hangul(32 * 178 + u32::from(b0 - 0xA1) * 84 + c, false)),
        (0xC6, 0x41..=0x52) => kth_hangul(32 * 178 + 37 * 84 + u32::from(b1 - 0x41), false),
        (0xA4, 0xA1..=0xD3) => char::from_u32(0x3131 + u32::from(b1 - 0xA1)),
        (0xA4, 0xD4) => Some('\u{3164}'),
        (0xA3, 0xDC) => Some('\u{FFE6}'),
        (0xA3, 0xFE) => Some('\u{FFE3}'),
        (0xA3, 0xA1..=0xFD) => char::from_u32(0xFF01 + u32::from(b1 - 0xA1)),
        (0xA1, 0xA1) => Some(' '), (0xA1, 0xA4) => Some('·'), (0xA1, 0xBE) => Some('±'),
        (0xA1, 0xC6) => Some('°'), (0xA7, 0xB3) => Some('㎡'), (0xA7, 0xA9) => Some('㎥'), (0xA8, 0xAA) => Some('Ø'),
        _ => None,
    }
}

/// Decodes AutoCAD MIF (`\M+5xxxx` CP949/EUC-KR hex), Unicode (`\U+xxxx`), `%%d`/`%%p`/`%%c`, and
/// strips MTEXT formatting codes (`{\f...;text}`, `\P` -> space).
#[must_use]
pub fn decode_cad_text(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            if i + 8 <= bytes.len() && bytes[i + 1].eq_ignore_ascii_case(&b'M') && bytes[i + 2] == b'+' && bytes[i + 3] == b'5' && bytes[i + 4..i + 8].iter().all(u8::is_ascii_hexdigit) {
                if let (Ok(b0), Ok(b1)) = (u8::from_str_radix(&raw[i + 4..i + 6], 16), u8::from_str_radix(&raw[i + 6..i + 8], 16)) {
                    if let Some(ch) = cp949_pair_to_char(b0, b1) { out.push(ch); } else { out.push_str(&raw[i..i + 8]); }
                    i += 8; continue;
                }
            }
            if i + 7 <= bytes.len() && bytes[i + 1].eq_ignore_ascii_case(&b'U') && bytes[i + 2] == b'+' && bytes[i + 3..i + 7].iter().all(u8::is_ascii_hexdigit) {
                if let Some(ch) = u32::from_str_radix(&raw[i + 3..i + 7], 16).ok().and_then(char::from_u32) {
                    out.push(ch); i += 7; continue;
                }
            }
            if i + 1 < bytes.len() {
                match bytes[i + 1] {
                    b'P' => { if !out.is_empty() && !out.ends_with(' ') { out.push(' '); } i += 2; continue; }
                    b'~' => { out.push(' '); i += 2; continue; }
                    b'\\' | b'{' | b'}' => { out.push(char::from(bytes[i + 1])); i += 2; continue; }
                    b'L' | b'l' | b'O' | b'o' | b'K' | b'k' => { i += 2; continue; }
                    b'S' => {
                        if let Some(rel) = bytes[i + 2..].iter().position(|&b| b == b';') {
                            for ch in raw[i + 2..i + 2 + rel].chars() { out.push(if matches!(ch, '^' | '#' | '~') { '/' } else { ch }); }
                            i += 3 + rel;
                        } else { i += 2; }
                        continue;
                    }
                    b'f' | b'F' | b'H' | b'W' | b'T' | b'Q' | b'A' | b'C' | b'c' | b'p' => { i = bytes[i + 2..].iter().position(|&b| b == b';').map_or(i + 2, |rel| i + 3 + rel); continue; }
                    _ => {}
                }
            }
            out.push('\\'); i += 1;
        } else if matches!(bytes[i], b'{' | b'}') { i += 1; } else if bytes[i] == b'%' && i + 2 < bytes.len() && bytes[i + 1] == b'%' {
            match bytes[i + 2] {
                b'd' | b'D' => { out.push('°'); i += 3; }
                b'p' | b'P' => { out.push('±'); i += 3; }
                b'c' | b'C' => { out.push('Ø'); i += 3; }
                b'u' | b'U' | b'o' | b'O' | b'k' | b'K' => i += 3,
                _ => { out.push('%'); i += 1; }
            }
        } else if matches!(bytes[i], b'\r' | b'\n') { if !out.is_empty() && !out.ends_with(' ') { out.push(' '); } i += 1; } else if let Some(ch) = raw[i..].chars().next() { out.push(ch); i += ch.len_utf8(); } else { break; }
    }
    out.trim().to_owned()
}

fn finite_xy(p: [f64; 2]) -> bool { p[0].is_finite() && p[1].is_finite() }

fn tessellate_arc(a: [f64; 2], b: [f64; 2], c: [f64; 2], out: &mut Vec<[f64; 2]>) {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if !d.is_finite() || d.abs() < 1e-12 { out.push(b); out.push(c); return; }
    let (a2, b2, c2) = (a[0] * a[0] + a[1] * a[1], b[0] * b[0] + b[1] * b[1], c[0] * c[0] + c[1] * c[1]);
    let ux = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
    let uy = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
    let r = (a[0] - ux).hypot(a[1] - uy);
    let (ta, tb, tc) = ((a[1] - uy).atan2(a[0] - ux), (b[1] - uy).atan2(b[0] - ux), (c[1] - uy).atan2(c[0] - ux));
    let tau = std::f64::consts::TAU;
    let (ab, ac) = ((tb - ta).rem_euclid(tau), (tc - ta).rem_euclid(tau));
    let sweep = if ab <= ac { ac } else { ac - tau };
    for step in 1..=16_u32 {
        let ang = ta + sweep * (f64::from(step) / 16.0);
        out.push([ux + r * ang.cos(), uy + r * ang.sin()]);
    }
}

fn curve_points(geom: &Geometry, scale: f64) -> Vec<[f64; 2]> {
    let mut xyz = Vec::new();
    match geometry_type_flatten(geom.geometry_type()) {
        OGRwkbGeometryType::wkbCircularString => {
            geom.get_points(&mut xyz);
            let pts: Vec<[f64; 2]> = xyz.into_iter().map(|(x, y, _)| [x * scale, y * scale]).collect();
            if pts.len() < 3 { return pts; }
            let mut out = vec![pts[0]];
            let mut idx = 0;
            while idx + 2 < pts.len() { tessellate_arc(pts[idx], pts[idx + 1], pts[idx + 2], &mut out); idx += 2; }
            out
        }
        OGRwkbGeometryType::wkbCompoundCurve => {
            let mut out = Vec::new();
            for i in 0..geom.geometry_count() {
                let seg = curve_points(&geom.get_geometry(i), scale);
                let skip = usize::from(out.last().is_some() && out.last() == seg.first());
                out.extend(seg.into_iter().skip(skip));
            }
            out
        }
        _ => { geom.get_points(&mut xyz); xyz.into_iter().map(|(x, y, _)| [x * scale, y * scale]).collect() }
    }
}

fn collect_geom(geom: &Geometry, cad_layer: &str, text: Option<&str>, scale: f64, out: &mut DxfFeatures) {
    if geom.is_empty() { return; }
    let raw_ty = geom.geometry_type();
    let flat_ty = geometry_type_flatten(raw_ty);
    let has_z = flat_ty != raw_ty;
    match flat_ty {
        OGRwkbGeometryType::wkbPoint => {
            let mut xyz = Vec::new(); geom.get_points(&mut xyz);
            if let Some((x, y, _)) = xyz.into_iter().next() {
                let pt = [x * scale, y * scale];
                if finite_xy(pt) { out.points.push(DxfPoint { layer: cad_layer.to_owned(), point: pt, text: text.map(str::to_owned) }); }
            }
        }
        OGRwkbGeometryType::wkbLineString | OGRwkbGeometryType::wkbLinearRing => {
            let mut xyz = Vec::new(); geom.get_points(&mut xyz);
            let pts: Vec<[f64; 2]> = xyz.iter().map(|&(x, y, _)| [x * scale, y * scale]).collect();
            if pts.len() >= 2 && pts.iter().copied().all(finite_xy) {
                let elevation = xyz.first().map(|p| p.2 * scale).filter(|z| has_z && z.is_finite() && xyz.iter().all(|p| p.2.is_finite() && (p.2 * scale - z).abs() < 0.001));
                out.lines.push(DxfLine { layer: cad_layer.to_owned(), points: pts, elevation });
            }
        }
        OGRwkbGeometryType::wkbCircularString | OGRwkbGeometryType::wkbCompoundCurve => {
            let pts = curve_points(geom, scale);
            if pts.len() >= 2 && pts.iter().copied().all(finite_xy) { out.lines.push(DxfLine { layer: cad_layer.to_owned(), points: pts, elevation: None }); }
        }
        OGRwkbGeometryType::wkbPolygon | OGRwkbGeometryType::wkbTriangle | OGRwkbGeometryType::wkbCurvePolygon => {
            let mut rings = Vec::with_capacity(geom.geometry_count());
            for i in 0..geom.geometry_count() {
                let mut ring = curve_points(&geom.get_geometry(i), scale);
                if ring.len() >= 3 && ring.first() != ring.last() { ring.push(ring[0]); }
                if ring.len() >= 4 && ring.iter().copied().all(finite_xy) { rings.push(ring); }
            }
            if !rings.is_empty() { out.polygons.push(DxfPolygon { layer: cad_layer.to_owned(), rings }); }
        }
        OGRwkbGeometryType::wkbMultiPoint | OGRwkbGeometryType::wkbMultiLineString | OGRwkbGeometryType::wkbMultiCurve | OGRwkbGeometryType::wkbMultiPolygon | OGRwkbGeometryType::wkbMultiSurface | OGRwkbGeometryType::wkbPolyhedralSurface | OGRwkbGeometryType::wkbTIN | OGRwkbGeometryType::wkbGeometryCollection => {
            for i in 0..geom.geometry_count() { collect_geom(&geom.get_geometry(i), cad_layer, text, scale, out); }
        }
        _ => out.others += 1,
    }
}

struct DxfEncodingGuard { prev: Option<String> }
impl DxfEncodingGuard {
    fn utf8() -> Self {
        let prev = get_thread_local_config_option("DXF_ENCODING", "").ok().filter(|s| !s.is_empty());
        let _ = set_thread_local_config_option("DXF_ENCODING", "UTF-8");
        Self { prev }
    }
}
impl Drop for DxfEncodingGuard {
    fn drop(&mut self) {
        if let Some(val) = &self.prev { let _ = set_thread_local_config_option("DXF_ENCODING", val); } else { let _ = clear_thread_local_config_option("DXF_ENCODING"); }
    }
}

/// Reads lines, points/texts, curves, and polygons from `path` in a single GDAL pass.
///
/// # Errors
/// The file is missing, unreadable, or not a valid DXF drawing.
pub fn read_dxf_features(path: &Path) -> Result<DxfFeatures, EngineError> {
    let _enc = DxfEncodingGuard::utf8();
    let named = |e: &dyn std::fmt::Display| EngineError(format!("{}: {e}", path.display()));
    let options = DatasetOptions { open_flags: GdalOpenFlags::GDAL_OF_VECTOR | GdalOpenFlags::GDAL_OF_READONLY, allowed_drivers: Some(&["DXF"]), open_options: None, sibling_files: None };
    let dataset = Dataset::open_ex(path, options).map_err(|e| named(&e))?;
    let unit_scale = dataset.metadata_item("$INSUNITS", "DXF_HEADER_VARIABLES").and_then(|s| s.trim().parse::<i32>().ok()).map_or(1.0, insunits_scale);
    let mut layer = dataset.layer_by_name("entities").or_else(|_| dataset.layer(0)).map_err(|e| named(&e))?;
    let (layer_field, text_field, paper_field) = (layer.defn().fields().position(|f| f.name() == "Layer"), layer.defn().fields().position(|f| f.name() == "Text"), layer.defn().fields().position(|f| f.name() == "PaperSpace"));
    let mut out = DxfFeatures { unit_scale, ..DxfFeatures::default() };
    for feature in layer.features() {
        if matches!(paper_field.and_then(|i| feature.field(i).ok().flatten()), Some(FieldValue::IntegerValue(1) | FieldValue::Integer64Value(1))) { continue; }
        let Some(geometry) = feature.geometry() else { out.others += 1; continue; };
        let cad_layer = match layer_field.and_then(|i| feature.field(i).ok().flatten()) { Some(FieldValue::StringValue(s)) => decode_cad_text(&s), _ => String::new() };
        let text = match text_field.and_then(|i| feature.field(i).ok().flatten()) {
            Some(FieldValue::StringValue(s)) => { let clean = decode_cad_text(&s); (!clean.is_empty()).then_some(clean) }
            _ => None,
        };
        collect_geom(geometry, &cad_layer, text.as_deref(), unit_scale, &mut out);
    }
    Ok(out)
}
