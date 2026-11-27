//! Regression tests for `spatial_ref_epsg` (`P2-1`):
//! `EPSG:0` filtering and strict `inv_flattening`, `linear_units`, `prime_meridian`, `TOWGS84` matching.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use gdal::spatial_ref::SpatialRef;

use crate::spatial_ref_epsg;

#[test]
fn epsg_zero_authority_is_rejected() {
    let wkt = r#"PROJCS["Custom_Zero",GEOGCS["GCS_Korea_2000",DATUM["D_Korea_2000",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",200000.0],PARAMETER["False_Northing",600000.0],PARAMETER["Central_Meridian",129.0],PARAMETER["Scale_Factor",1.0],PARAMETER["Latitude_Of_Origin",38.0],UNIT["Meter",1.0],AUTHORITY["EPSG","0"]]"#;
    let srs = SpatialRef::from_wkt(wkt).unwrap();
    assert_ne!(spatial_ref_epsg(&srs), Some(0), "EPSG:0 must never be returned");
}

#[test]
fn custom_wkt_with_mismatched_ellipsoid_units_pm_or_towgs84_is_rejected() {
    let base_5187 = SpatialRef::from_epsg(5187).unwrap();
    let name = base_5187.name().unwrap();

    // Mismatched inverse flattening (295.0 instead of GRS80 298.257222101).
    let bad_flat = format!(
        r#"PROJCS["{name}",GEOGCS["Korea 2000",DATUM["Geocentric_datum_of_Korea",SPHEROID["Bad",6378137.0,295.0]],PRIMEM["Greenwich",0.0],UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",38],PARAMETER["central_meridian",129],PARAMETER["scale_factor",1],PARAMETER["false_easting",200000],PARAMETER["false_northing",600000],UNIT["metre",1]]"#
    );
    assert_eq!(spatial_ref_epsg(&SpatialRef::from_wkt(&bad_flat).unwrap()), None, "mismatched inv_flattening");

    // Mismatched linear units (foot 0.3048 instead of metre 1.0).
    let bad_unit = format!(
        r#"PROJCS["{name}",GEOGCS["Korea 2000",DATUM["Geocentric_datum_of_Korea",SPHEROID["GRS 1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",38],PARAMETER["central_meridian",129],PARAMETER["scale_factor",1],PARAMETER["false_easting",200000],PARAMETER["false_northing",600000],UNIT["foot",0.3048]]"#
    );
    assert_eq!(spatial_ref_epsg(&SpatialRef::from_wkt(&bad_unit).unwrap()), None, "mismatched linear_units");

    // Mismatched prime meridian (Paris 2.33722917 instead of Greenwich 0.0).
    let bad_pm = format!(
        r#"PROJCS["{name}",GEOGCS["Korea 2000",DATUM["Geocentric_datum_of_Korea",SPHEROID["GRS 1980",6378137.0,298.257222101]],PRIMEM["Paris",2.33722917],UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",38],PARAMETER["central_meridian",129],PARAMETER["scale_factor",1],PARAMETER["false_easting",200000],PARAMETER["false_northing",600000],UNIT["metre",1]]"#
    );
    assert_eq!(spatial_ref_epsg(&SpatialRef::from_wkt(&bad_pm).unwrap()), None, "mismatched prime_meridian");

    // Mismatched non-zero TOWGS84 datum shift.
    let bad_towgs = format!(
        r#"PROJCS["{name}",GEOGCS["Korea 2000",DATUM["Geocentric_datum_of_Korea",SPHEROID["GRS 1980",6378137.0,298.257222101],TOWGS84[120,240,360,0,0,0,0]],PRIMEM["Greenwich",0.0],UNIT["degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",38],PARAMETER["central_meridian",129],PARAMETER["scale_factor",1],PARAMETER["false_easting",200000],PARAMETER["false_northing",600000],UNIT["metre",1]]"#
    );
    assert_eq!(spatial_ref_epsg(&SpatialRef::from_wkt(&bad_towgs).unwrap()), None, "mismatched TOWGS84");

    // Valid ESRI Korea 2000 East Belt 2010 still resolves to 5187.
    let valid_esri = r#"PROJCS["Korea_2000_Korea_East_Belt_2010",GEOGCS["GCS_Korea_2000",DATUM["D_Korea_2000",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",200000.0],PARAMETER["False_Northing",600000.0],PARAMETER["Central_Meridian",129.0],PARAMETER["Scale_Factor",1.0],PARAMETER["Latitude_Of_Origin",38.0],UNIT["Meter",1.0]]"#;
    assert_eq!(spatial_ref_epsg(&SpatialRef::from_esri(valid_esri).unwrap()), Some(5187));
}
