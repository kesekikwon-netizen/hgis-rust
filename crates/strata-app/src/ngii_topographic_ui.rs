//! Re-export facade for NGII topographic sheet-number candidates and CRS conversion (`ngii_topographic_geo`).
//!
//! Keeps `crate::ngii_topographic_ui::{portal_center, center_wgs84, nearby_sheet_numbers}` intact.

#[path = "ngii_topographic_geo.rs"]
mod ngii_topographic_geo;

pub use ngii_topographic_geo::*;

#[cfg(test)]
#[path = "ngii_topographic_ui_tests.rs"]
mod tests;
