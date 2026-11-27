//! Nearby heritage collection and spatial classification (`target/cpp-ref/src/core/NearbyHeritageCollect.cpp`,
//! `NearbyHeritageExport.h`). Work coordinates are planar metres in the project's work CRS (EPSG:5187 or 5186).

use std::collections::BTreeMap;

#[path = "nearby_collect_geom.rs"]
mod geom;

/// Unnamed heritage fallback matching C++ `HeritageStyle::unnamedLabel()` (`NearbyHeritageCollect.cpp:223`).
pub const UNNAMED_SITE_KO: &str = "무명";

/// One nearby heritage record matching C++ `NearbyHeritageExport::Item` (`NearbyHeritageExport.h:11-31`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NearbyHeritageItem {
    pub dataset_name: String,
    pub layer_name: String,
    pub site_name: String,
    pub heritage_code: String,
    pub report_name: String,
    pub project_name: String,
    pub site_address: String,
    pub institution: String,
    pub era: String,
    pub heritage_presence: String,
    pub permit_number: String,
    pub radius_label: String,
    pub direction: String,
    pub distance_meters: i32,
    pub azimuth_deg: f64,
    pub description: String,
    pub feature_key: String,
}

/// Geometry of a candidate heritage feature in planar work CRS metres (`[x = Easting, y = Northing]`).
#[derive(Debug, Clone, PartialEq)]
pub enum NearbyShape {
    Points(Vec<[f64; 2]>),
    Lines(Vec<Vec<[f64; 2]>>),
    Polygons(Vec<Vec<Vec<[f64; 2]>>>),
}

/// Raw heritage feature input before distance/direction classification and code-based grouping.
#[derive(Debug, Clone, PartialEq)]
pub struct NearbyCandidate {
    pub feature_id: usize,
    pub dataset_name: String,
    pub layer_name: String,
    pub site_name: String,
    pub heritage_code: String,
    pub report_name: String,
    pub project_name: String,
    pub site_address: String,
    pub institution: String,
    pub era: String,
    pub heritage_presence: String,
    pub permit_number: String,
    pub shapes: NearbyShape,
}

/// Maps clockwise azimuth from North (0 deg) into 8 Korean cardinal directions (`NearbyHeritageCollect.cpp:160-164`).
#[must_use]
pub fn cardinal_direction_8(azimuth_deg: f64) -> &'static str {
    const DIRS: [&str; 8] = ["북", "북동", "동", "남동", "남", "남서", "서", "북서"];
    if !azimuth_deg.is_finite() {
        return DIRS[0];
    }
    let norm = azimuth_deg.rem_euclid(360.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let idx = (((norm + 22.5) / 45.0).floor() as usize) % 8;
    DIRS[idx]
}

/// Computes clockwise azimuth in degrees `[0, 360)` from `from` to `to` in planar work CRS (`x=E, y=N`).
/// Matches `QgsPointXY::azimuth` (`NearbyHeritageCollect.cpp:105-110`).
#[must_use]
pub fn azimuth_deg(from: [f64; 2], to: [f64; 2]) -> f64 {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return 0.0;
    }
    dx.atan2(dy).to_degrees().rem_euclid(360.0)
}

/// Collects, groups, classifies, and sorts nearby heritage items within `max_radius_m` of `site_polygons`.
#[must_use]
pub fn collect_nearby_items(
    site_polygons: &[Vec<Vec<[f64; 2]>>],
    candidates: &[NearbyCandidate],
    max_radius_m: f64,
) -> Vec<NearbyHeritageItem> {
    if site_polygons.is_empty() || !max_radius_m.is_finite() || max_radius_m <= 0.0 {
        return Vec::new();
    }
    let mut grouped: BTreeMap<(String, String, String), (NearbyHeritageItem, Vec<&NearbyShape>)> =
        BTreeMap::new();
    for c in candidates {
        let code = c.heritage_code.trim();
        let key = if code.is_empty() {
            format!("__fid_{}", c.feature_id)
        } else {
            format!("code:{code}")
        };
        let group_key = (c.dataset_name.clone(), c.layer_name.clone(), key.clone());
        let entry = grouped.entry(group_key).or_insert_with(|| {
            let trimmed_name = c.site_name.trim();
            let site_name = if trimmed_name.is_empty() {
                UNNAMED_SITE_KO.to_owned()
            } else {
                trimmed_name.to_owned()
            };
            (
                NearbyHeritageItem {
                    dataset_name: c.dataset_name.clone(),
                    layer_name: c.layer_name.clone(),
                    site_name,
                    heritage_code: code.to_owned(),
                    report_name: c.report_name.trim().to_owned(),
                    project_name: c.project_name.trim().to_owned(),
                    site_address: c.site_address.trim().to_owned(),
                    institution: c.institution.trim().to_owned(),
                    era: c.era.trim().to_owned(),
                    heritage_presence: c.heritage_presence.trim().to_owned(),
                    permit_number: c.permit_number.trim().to_owned(),
                    azimuth_deg: -1.0,
                    feature_key: key,
                    ..NearbyHeritageItem::default()
                },
                Vec::new(),
            )
        });
        entry.1.push(&c.shapes);
    }

    let mut out = Vec::new();
    for (_, (mut item, shapes)) in grouped {
        let Some((intersects, raw_dist, p_site, p_target)) =
            geom::closest_relation(site_polygons, &shapes)
        else {
            continue;
        };
        if !raw_dist.is_finite() || raw_dist < 0.0 || raw_dist > max_radius_m {
            continue;
        }
        // C++ NearbyHeritageCollect.cpp:237-249
        if intersects || raw_dist < 0.05 {
            item.direction = "조사구역 내".to_owned();
            item.radius_label = "조사구역 내".to_owned();
            item.distance_meters = 0;
            item.azimuth_deg = -1.0;
            item.description = "조사구역 내 (0m)".to_owned();
        } else {
            #[allow(clippy::cast_possible_truncation)]
            let dist_int = (raw_dist.round() as i32).max(1);
            #[allow(clippy::cast_possible_truncation)]
            let max_r_int = max_radius_m.round() as i32;
            item.distance_meters = dist_int;
            item.radius_label = if raw_dist <= 500.0 {
                "500m 이내".to_owned()
            } else {
                format!("{max_r_int}m 이내")
            };
            let az = azimuth_deg(p_site, p_target);
            let rounded_az = (az * 10.0).round() / 10.0;
            item.azimuth_deg = if rounded_az >= 360.0 { 0.0 } else { rounded_az };
            item.direction = cardinal_direction_8(az).to_owned();
            item.description = format!("조사구역에서 {}쪽으로 약 {}m", item.direction, dist_int);
        }
        out.push(item);
    }

    // Stable sort matching C++ NearbyHeritageCollect.cpp:253-256.
    out.sort_by(|a, b| {
        a.distance_meters
            .cmp(&b.distance_meters)
            .then_with(|| a.dataset_name.cmp(&b.dataset_name))
            .then_with(|| a.site_name.cmp(&b.site_name))
    });
    out
}

#[cfg(test)]
#[path = "nearby_collect_tests.rs"]
mod tests;
