//! The rules of the heritage data received from the intranet, and its import near the survey area. The test
//! shapefiles are made here (made-up sites); no received data is used.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use gdal::spatial_ref::SpatialRef;
use gdal::vector::{Feature, FieldDefn, Geometry, LayerAccess, LayerOptions, OGRFieldType, OGRwkbGeometryType};
use gdal::DriverManager;
use strata_engine::{read_table, Cell, ColumnKind, Scope, ShapeKind, Transformer};

use super::*;

fn dataset(name: &str) -> &'static HeritageDataset {
    DATASETS.iter().find(|d| d.name == name).unwrap()
}

/// The six kinds with their colours (`HeritageStyle.cpp:26-33`) and their keys (`HeritageLayoutNumbers.cpp:81-88`);
/// a received archive is named `<kind>_<time>.zip` by the site.
#[test]
fn the_six_kinds_of_heritage_data() {
    let listed: Vec<(&str, &str, [u8; 3])> = DATASETS.iter().map(|d| (d.name, d.key, d.colour)).collect();
    assert_eq!(
        listed,
        [
            ("지정유산", "designated_heritage", [0x8E, 0x44, 0xAD]),
            ("현상변경허용기준", "alteration_standard", [0xE6, 0x7E, 0x22]),
            ("매장유산유존지역", "buried_heritage_area", [0x2E, 0x86, 0xC1]),
            ("문화유적분포지도", "heritage_distribution_map", [0x27, 0xAE, 0x60]),
            ("지표조사구역", "surface_survey_area", [0xD4, 0xAA, 0x00]),
            ("발굴조사구역", "excavation_survey_area", [0xC2, 0x18, 0x7D]),
        ]
    );
    assert_eq!(dataset_of_archive("지정유산_261025084854389.zip").map(|d| d.name), Some("지정유산"));
    assert_eq!(dataset_of_archive("발굴조사구역_261025085158906.ZIP").map(|d| d.name), Some("발굴조사구역"));
    assert_eq!(dataset_of_archive("현상변경허용기준.zip").map(|d| d.name), Some("현상변경허용기준"));
    assert!(dataset_of_archive("수치지도_359012.zip").is_none());
}

/// `LayerOps::prepareShapefileEncoding` (`LayerOps.cpp:359-450`): a `.cpg` decides (UTF-8, the Korean code
/// page under its many names, or whatever else it says); without one the first 32 KB of the `.dbf` decide:
/// UTF-8 only with at least four whole multi-byte characters and no broken one, else CP949.
#[test]
fn the_encoding_of_a_received_shapefile() {
    let dir = tempfile::tempdir().unwrap();
    let shp = dir.path().join("유적.shp");
    let with = |cpg: Option<&str>, dbf: &[u8]| {
        std::fs::write(dir.path().join("유적.dbf"), dbf).unwrap();
        match cpg {
            Some(text) => std::fs::write(dir.path().join("유적.cpg"), text).unwrap(),
            None => drop(std::fs::remove_file(dir.path().join("유적.cpg"))),
        }
        shapefile_encoding(&shp)
    };
    let cp949 = [0xC0, 0xAF, 0xC0, 0xFB, 0xB8, 0xED, 0x20, 0xB0, 0xED, 0xBA, 0xD0, 0xB1, 0xBA];
    assert_eq!(with(Some("UTF-8\n"), &cp949), "UTF-8");
    assert_eq!(with(Some("utf8"), b""), "UTF-8");
    for korean in ["CP949", "949", "EUC-KR", "ANSI 1252", "system"] {
        assert_eq!(with(Some(korean), b""), "CP949", "{korean}");
    }
    assert_eq!(with(Some(" ISO-8859-1 "), b""), "ISO-8859-1");
    assert_eq!(with(None, &cp949), "CP949");
    assert_eq!(with(None, b"NAME      C plain ascii only"), "CP949", "nothing but ASCII: the Korean habit");
    assert_eq!(with(None, "유적명 고분군".as_bytes()), "UTF-8");
    assert_eq!(with(None, "유적".as_bytes()), "CP949", "two characters are too few to be sure");
    assert_eq!(with(Some(""), "유적명 고분군".as_bytes()), "UTF-8", "an empty .cpg says nothing");
}

/// H-03: DBF header bytes (record count, field flags) can contain non-UTF-8 bytes such as `0xFF`,
/// and a 32 KiB sample boundary can bisect a 3-byte Korean UTF-8 character. Both must still detect UTF-8.
#[test]
fn shapefile_encoding_skips_dbf_header_and_preserves_utf8_tail_at_32kb() {
    let dir = tempfile::tempdir().unwrap();
    let shp = dir.path().join("hdr_tail.shp");

    // Case 1: valid 33-byte dBASE III+ header (32-byte fixed header + 0x0D terminator at byte 32)
    // containing non-UTF-8 bytes in record count (bytes 4..8 = 0xFF, 0xFE, 0x00, 0x00),
    // followed by UTF-8 Korean record bytes.
    let mut dbf_hdr = vec![0u8; 33];
    dbf_hdr[0] = 0x03; // dBASE III
    dbf_hdr[4] = 0xFF;
    dbf_hdr[5] = 0xFE;
    dbf_hdr[8] = 33; // header_len low byte
    dbf_hdr[9] = 0; // header_len high byte
    dbf_hdr[32] = 0x0D; // header terminator
    dbf_hdr.extend_from_slice(" 유적명 고분군 문화재".as_bytes());
    std::fs::write(dir.path().join("hdr_tail.dbf"), &dbf_hdr).unwrap();
    assert_eq!(shapefile_encoding(&shp), "UTF-8", "DBF header non-UTF-8 bytes must be skipped");

    // Case 2: 32 KiB boundary splits a 3-byte UTF-8 Hangul char ('가' = EAB080) after its lead byte.
    let mut dbf_tail = vec![0u8; 33];
    dbf_tail[0] = 0x03;
    dbf_tail[8] = 33;
    dbf_tail[32] = 0x0D;
    let body_prefix = "유적명 고분군 ".as_bytes();
    dbf_tail.extend_from_slice(body_prefix);
    let pad_len = 32_767 - body_prefix.len();
    dbf_tail.extend(std::iter::repeat_n(b' ', pad_len));
    // Byte 32_767 of body is lead byte 0xEA, bytes 32_768..32_770 are continuation bytes 0xB0, 0x80.
    dbf_tail.extend_from_slice("가나다라".as_bytes());
    std::fs::write(dir.path().join("hdr_tail.dbf"), &dbf_tail).unwrap();
    assert_eq!(
        shapefile_encoding(&shp),
        "UTF-8",
        "trailing truncated UTF-8 multi-byte sequence at 32 KiB boundary must not force CP949"
    );
}

/// `HeritageImport::chooseNameField` (`HeritageImport.cpp:31-37, 131-157`) with the two kinds that show
/// another column first (`:268-271`): the known names in their order, then the same loosely (case, blanks),
/// then a text column whose name holds 「명」, then the first text column.
#[test]
fn the_column_that_names_a_site() {
    let columns = |names: &[(&str, ColumnKind)]| names.iter().map(|(name, kind)| ((*name).to_owned(), *kind)).collect::<Vec<_>>();
    let text = ColumnKind::Text;
    let designated = columns(&[("유산코드", text), ("지정종목", text), ("국가유산명", text), ("면적", ColumnKind::Integer)]);
    assert_eq!(name_column(&designated, dataset("지정유산")).as_deref(), Some("국가유산명"));
    assert_eq!(name_column(&designated, dataset("현상변경허용기준")).as_deref(), Some("지정종목"), "this kind shows 지정종목 first");
    let project = columns(&[("유산코드", text), ("사업명", text), ("유적명", text)]);
    assert_eq!(name_column(&project, dataset("지표조사구역")).as_deref(), Some("유적명"), "유적명 comes before 사업명 in the list");
    assert_eq!(name_column(&project, dataset("발굴조사구역")).as_deref(), Some("사업명"), "this kind shows 사업명 first");
    assert_eq!(name_column(&columns(&[("유산코드", text), ("명칭", text)]), dataset("문화유적분포지도")).as_deref(), Some("명칭"));
    assert_eq!(name_column(&columns(&[("CODE", text), (" Name ", text)]), dataset("지정유산")).as_deref(), Some(" Name "), "loosely");
    assert_eq!(name_column(&columns(&[("CODE", text), ("구역명", text)]), dataset("지정유산")).as_deref(), Some("구역명"), "holds 명");
    assert_eq!(name_column(&columns(&[("면적", ColumnKind::Real), ("CODE", text)]), dataset("지정유산")).as_deref(), Some("CODE"), "the first text column");
    assert_eq!(name_column(&columns(&[("유적명", ColumnKind::Integer)]), dataset("지정유산")), None, "a number names no site");
}

/// Three made-up sites of 200 m in EPSG:5179 around a survey area of the work CRS (EPSG:5187): one on it, one
/// across the 5 km line, one 9 km away.
fn shapefile_near(dir: &Path, centre_work: [f64; 2]) -> PathBuf {
    shapefile_of(dir, "국가지정유산", centre_work, &[("A-1", "가상 고분군", 0.0), ("B-2", "가상 산성", 5050.0), ("C-3", "가상 사지", 9000.0)], true)
}

/// A shapefile as the intranet sends it (EPSG:5179, CP949, no `.cpg`) of made-up sites: squares of 200 m,
/// each `east` metres from `centre_work` (EPSG:5187), with its code and name; `named: false` leaves the
/// text columns out (one number column instead).
pub(crate) fn shapefile_of(dir: &Path, stem: &str, centre_work: [f64; 2], sites: &[(&str, &str, f64)], named: bool) -> PathBuf {
    let to = Transformer::new(5187, 5179).unwrap();
    let path = dir.join(format!("{stem}.shp"));
    let mut file = DriverManager::get_driver_by_name("ESRI Shapefile").unwrap().create_vector_only(&path).unwrap();
    let crs = SpatialRef::from_epsg(5179).unwrap();
    let layer = file.create_layer(LayerOptions { name: stem, srs: Some(&crs), ty: OGRwkbGeometryType::wkbMultiPolygon, options: Some(&["ENCODING=CP949"]) }).unwrap();
    if named {
        for name in ["유산코드", "국가유산명"] {
            FieldDefn::new(name, OGRFieldType::OFTString).unwrap().add_to_layer(&layer).unwrap();
        }
    } else {
        FieldDefn::new("면적", OGRFieldType::OFTInteger).unwrap().add_to_layer(&layer).unwrap();
    }
    for (code, name, east) in sites {
        let [x, y] = to.transform([centre_work[0] + east, centre_work[1]]).unwrap();
        let mut feature = Feature::new(layer.defn()).unwrap();
        if named {
            feature.set_field_string(0, code).unwrap();
            feature.set_field_string(1, name).unwrap();
        }
        let wkt = format!("MULTIPOLYGON ((({} {}, {} {}, {} {}, {} {}, {} {})))", x - 100.0, y - 100.0, x + 100.0, y - 100.0, x + 100.0, y + 100.0, x - 100.0, y + 100.0, x - 100.0, y - 100.0);
        feature.set_geometry(Geometry::from_wkt(&wkt).unwrap()).unwrap();
        feature.create(&layer).unwrap();
    }
    drop(file);
    let _ = std::fs::remove_file(dir.join(format!("{stem}.cpg")));
    path
}

pub(crate) fn names_in(table: &Path) -> Vec<(String, String)> {
    let mut names = Vec::new();
    read_table(table, TABLE, &[NAME_COLUMN, CODE_COLUMN], &mut |row| {
        let text = |cell: &Cell| if let Cell::Text(text) = cell { text.clone() } else { String::new() };
        names.push((text(&row.cells[0]), text(&row.cells[1])));
        true
    })
    .unwrap();
    names
}

/// `SurveyScopeClip::keepIntersectingIfSurvey` (`SurveyScopeClip.cpp:75-132`): the shapes that touch the
/// survey area grown by 5 km are kept whole, the others are left out; the copy that is written holds the
/// site's name and code under fixed column names, in the CRS of the file. Without a survey area nothing is
/// left out (`:89`). A file wholly outside writes no copy.
#[test]
fn the_sites_near_the_survey_area_are_kept_whole() {
    let dir = tempfile::tempdir().unwrap();
    let centre = [220_000.0, 370_000.0];
    let shp = shapefile_near(dir.path(), centre);
    let area = format!("POLYGON (({} {}, {} {}, {} {}, {} {}, {} {}))", centre[0] - 50.0, centre[1] - 50.0, centre[0] + 50.0, centre[1] - 50.0, centre[0] + 50.0, centre[1] + 50.0, centre[0] - 50.0, centre[1] + 50.0, centre[0] - 50.0, centre[1] - 50.0);
    let scope = Scope::around(&[area], NEAR_M).unwrap().unwrap();
    assert!((NEAR_M - 5000.0).abs() < f64::EPSILON);

    let near = dir.path().join("near.gpkg");
    let imported = import_shapefile(&shp, dataset("지정유산"), Some((&scope, 5187)), &near).unwrap();
    assert_eq!((imported.read, imported.kept, imported.kind, imported.epsg, imported.name_column.as_deref()), (3, 2, ShapeKind::Polygons, 5179, Some("국가유산명")));
    assert_eq!(names_in(&near), [("가상 고분군".to_owned(), "A-1".to_owned()), ("가상 산성".to_owned(), "B-2".to_owned())]);

    let all = dir.path().join("all.gpkg");
    assert_eq!(import_shapefile(&shp, dataset("지정유산"), None, &all).unwrap().kept, 3);
    assert_eq!(names_in(&all).len(), 3);

    let far_area = "POLYGON ((100000 100000, 100100 100000, 100100 100100, 100000 100100, 100000 100000))".to_owned();
    let far = Scope::around(&[far_area], NEAR_M).unwrap().unwrap();
    let none = dir.path().join("none.gpkg");
    assert_eq!(import_shapefile(&shp, dataset("지정유산"), Some((&far, 5187)), &none).unwrap().kept, 0);
    assert!(!none.exists(), "nothing near: no copy is written");
    assert!(import_shapefile(&dir.path().join("없음.shp"), dataset("지정유산"), None, &none).is_err());
}

#[test]
fn point_heritage_shapefile_is_clipped_to_5km_and_written() {
    let dir = tempfile::tempdir().unwrap();
    let centre = [220_000.0, 370_000.0];
    let to_5179 = strata_engine::Transformer::new(5187, 5179).unwrap();
    let near_pt = to_5179.transform([centre[0] + 500.0, centre[1]]).unwrap();
    let far_pt = to_5179.transform([centre[0] + 10_000.0, centre[1]]).unwrap();
    let shp = dir.path().join("유적점.shp");
    {
        let mut file = gdal::DriverManager::get_driver_by_name("ESRI Shapefile").unwrap().create_vector_only(&shp).unwrap();
        let crs = gdal::spatial_ref::SpatialRef::from_epsg(5179).unwrap();
        let layer = file.create_layer(gdal::vector::LayerOptions { name: "유적점", srs: Some(&crs), ty: gdal::vector::OGRwkbGeometryType::wkbPoint, options: Some(&["ENCODING=CP949"]) }).unwrap();
        gdal::vector::FieldDefn::new("유적명", gdal::vector::OGRFieldType::OFTString).unwrap().add_to_layer(&layer).unwrap();
        for (name, pt) in [("가까운 유적", near_pt), ("먼 유적", far_pt)] {
            let mut f = gdal::vector::Feature::new(layer.defn()).unwrap();
            f.set_field_string(0, name).unwrap();
            f.set_geometry(gdal::vector::Geometry::from_wkt(&format!("POINT ({} {})", pt[0], pt[1])).unwrap()).unwrap();
            f.create(&layer).unwrap();
        }
    }
    let area = format!("POLYGON (({} {}, {} {}, {} {}, {} {}, {} {}))", centre[0] - 50.0, centre[1] - 50.0, centre[0] + 50.0, centre[1] - 50.0, centre[0] + 50.0, centre[1] + 50.0, centre[0] - 50.0, centre[1] + 50.0, centre[0] - 50.0, centre[1] - 50.0);
    let scope = Scope::around(&[area], NEAR_M).unwrap().unwrap();
    let out = dir.path().join("points.gpkg");
    let imported = import_shapefile(&shp, dataset("지표조사구역"), Some((&scope, 5187)), &out).unwrap();
    assert_eq!((imported.read, imported.kept, imported.kind, imported.epsg), (2, 1, ShapeKind::Points, 5179));
    assert_eq!(names_in(&out), [("가까운 유적".to_owned(), String::new())]);
}
