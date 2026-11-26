//! Pure-Rust GeoPackage `gpkg_contents` reader (OGC GeoPackage 1.2 §1.1.3.1.1).

use std::path::Path;

use super::topo_sqlite::{SqlCell, SqliteReader};
use super::topo_types::Extent;

/// One feature table entry read from a GeoPackage's `gpkg_contents` table.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct GpkgLayerInfo {
    pub table_name: String,
    pub extent: Option<Extent>,
    pub srs_id: Option<u32>,
}

fn parse_column_indices(create_sql: &str) -> [usize; 7] {
    const DEFAULTS: [usize; 7] = [0, 1, 5, 6, 7, 8, 9];
    const NAMES: [&str; 7] = ["table_name", "data_type", "min_x", "min_y", "max_x", "max_y", "srs_id"];
    let (Some(open), Some(close)) = (create_sql.find('('), create_sql.rfind(')')) else {
        return DEFAULTS;
    };
    if close <= open {
        return DEFAULTS;
    }
    let body = &create_sql[open + 1..close];
    let mut cols = Vec::new();
    let (mut depth, mut start) = (0_usize, 0_usize);
    for (idx, ch) in body.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                cols.push(body[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    cols.push(body[start..].trim());
    let mut found = [None; 7];
    let mut col_idx = 0_usize;
    for raw in cols {
        let token = raw.split_whitespace().next().unwrap_or_default();
        let clean = token.trim_matches(|c| matches!(c, '"' | '\'' | '`' | '[' | ']'));
        let upper = clean.to_ascii_uppercase();
        if matches!(upper.as_str(), "CONSTRAINT" | "PRIMARY" | "UNIQUE" | "FOREIGN" | "CHECK" | "") {
            continue;
        }
        for (slot, wanted) in NAMES.iter().enumerate() {
            if clean.eq_ignore_ascii_case(wanted) {
                found[slot] = Some(col_idx);
            }
        }
        col_idx += 1;
    }
    [0, 1, 2, 3, 4, 5, 6].map(|i| found[i].unwrap_or(DEFAULTS[i]))
}

/// Reads feature layer metadata (`table_name`, extent, EPSG `srs_id`) from a `.gpkg` file.
pub(super) fn read_gpkg_layers(path: &Path) -> Vec<GpkgLayerInfo> {
    let Some(mut reader) = SqliteReader::open(path) else {
        return Vec::new();
    };
    let mut master_rows = Vec::new();
    reader.walk_table(1, &mut master_rows);
    let Some(entry) = master_rows.iter().find(|row| {
        row.first().and_then(SqlCell::as_str) == Some("table")
            && row
                .get(2)
                .and_then(SqlCell::as_str)
                .is_some_and(|t| t.eq_ignore_ascii_case("gpkg_contents"))
    }) else {
        return Vec::new();
    };
    let Some(root_page) = entry.get(3).and_then(SqlCell::as_i64).and_then(|v| u32::try_from(v).ok()) else {
        return Vec::new();
    };
    let idx = parse_column_indices(entry.get(4).and_then(SqlCell::as_str).unwrap_or_default());
    let mut rows = Vec::new();
    reader.walk_table(root_page, &mut rows);
    let mut layers = Vec::new();
    for row in rows {
        let Some(table_name) = row.get(idx[0]).and_then(SqlCell::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        if !row.get(idx[1]).and_then(SqlCell::as_str).is_some_and(|t| t.eq_ignore_ascii_case("features")) {
            continue;
        }
        let extent = match (
            row.get(idx[2]).and_then(SqlCell::as_f64),
            row.get(idx[3]).and_then(SqlCell::as_f64),
            row.get(idx[4]).and_then(SqlCell::as_f64),
            row.get(idx[5]).and_then(SqlCell::as_f64),
        ) {
            (Some(min_x), Some(min_y), Some(max_x), Some(max_y)) => {
                let candidate = Extent { min_x, min_y, max_x, max_y };
                candidate.is_finite().then_some(candidate)
            }
            _ => None,
        };
        let srs_id = row
            .get(idx[6])
            .and_then(SqlCell::as_i64)
            .filter(|&id| id > 0)
            .and_then(|id| u32::try_from(id).ok());
        layers.push(GpkgLayerInfo { table_name: table_name.to_owned(), extent, srs_id });
    }
    layers
}
