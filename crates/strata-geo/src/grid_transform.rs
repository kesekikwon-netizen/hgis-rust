//! Grid affine transform (`GridTransform`) and float NoData sentinel (`HGIS_NODATA_FLOAT`).
//!
//! Relocated from `crates/strata-paleo/src/grid_transform.rs` (Order S3-1) so `strata-app`
//! trench slope sampling keeps DEM grid coordinates without depending on `strata-paleo`.

use serde::{Deserialize, Serialize};

pub const HGIS_NODATA_FLOAT: f64 = -9999.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GridTransform {
    pub origin_x: f64,
    pub origin_y: f64,
    pub cell_size: f64,
    pub width: usize,
    pub height: usize,
}

impl GridTransform {
    #[must_use]
    pub const fn pixel_to_world(&self, r: usize, c: usize) -> [f64; 2] {
        [
            self.origin_x + (c as f64 + 0.5) * self.cell_size,
            self.origin_y - (r as f64 + 0.5) * self.cell_size,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::{GridTransform, HGIS_NODATA_FLOAT};

    #[test]
    fn pixel_to_world_returns_cell_center() {
        // EPSG:5187 work-CRS grid; cell center is offset by +0.5 cell east and -0.5 cell north.
        let tf = GridTransform {
            origin_x: 220_000.0,
            origin_y: 460_100.0,
            cell_size: 10.0,
            width: 10,
            height: 10,
        };
        let [wx, wy] = tf.pixel_to_world(2, 3);
        assert!((wx - 220_035.0).abs() < 1e-12, "wx={wx}");
        assert!((wy - 460_075.0).abs() < 1e-12, "wy={wy}");
        assert!((HGIS_NODATA_FLOAT - (-9999.0)).abs() < 1e-12);
    }
}
