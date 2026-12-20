//! Grid affine transform (`GridTransform`) and float NoData sentinel (`HGIS_NODATA_FLOAT`).
//!
//! Relocated from `crates/strata-paleo/src/grid_transform.rs` (Order S3-1) so `strata-app`
//! trench slope sampling keeps DEM grid coordinates without depending on `strata-paleo`.

use serde::{Deserialize, Serialize};

pub const HGIS_NODATA_FLOAT: f64 = -9999.0;

/// CRS-agnostic north-up affine grid transform anchored at the northwest outer corner
/// (`origin_x` = west edge, `origin_y` = north edge, positive `cell_size` in CRS units).
/// Columns increase eastward (`+x`) and rows increase southward (`-y`); callers own the CRS
/// (e.g. work CRS EPSG:5187 or EPSG:5186, `f64` coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GridTransform {
    pub origin_x: f64,
    pub origin_y: f64,
    pub cell_size: f64,
    pub width: usize,
    pub height: usize,
}

impl GridTransform {
    /// Returns the world coordinate at the center of cell `(r, c)`.
    #[must_use]
    pub const fn pixel_to_world(&self, r: usize, c: usize) -> [f64; 2] {
        [
            self.origin_x + (c as f64 + 0.5) * self.cell_size,
            self.origin_y - (r as f64 + 0.5) * self.cell_size,
        ]
    }

    /// Maps a world coordinate `(wx, wy)` to `(row, col)` if finite and strictly within grid bounds.
    #[must_use]
    pub fn world_to_cell(&self, wx: f64, wy: f64) -> Option<(usize, usize)> {
        if !self.cell_size.is_finite()
            || self.cell_size <= 0.0
            || !self.origin_x.is_finite()
            || !self.origin_y.is_finite()
            || !wx.is_finite()
            || !wy.is_finite()
        {
            return None;
        }
        let col_f = ((wx - self.origin_x) / self.cell_size).floor();
        let row_f = ((self.origin_y - wy) / self.cell_size).floor();
        if !col_f.is_finite()
            || !row_f.is_finite()
            || col_f < 0.0
            || row_f < 0.0
            || col_f >= self.width as f64
            || row_f >= self.height as f64
        {
            return None;
        }
        let c = col_f as usize;
        let r = row_f as usize;
        if r < self.height && c < self.width {
            Some((r, c))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GridTransform, HGIS_NODATA_FLOAT};

    #[test]
    fn pixel_to_world_returns_cell_center() {
        // EPSG:5187 work-CRS grid; cell center is offset by +0.5 cell east and -0.5 cell north.
        // Tolerance 1e-12 m (~10 ulp of 5e5 m EPSG:5187 coordinates in IEEE-754 f64; exact binary arithmetic here yields 0 error).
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

    #[test]
    fn world_to_cell_roundtrips_and_rejects_non_finite_or_out_of_bounds() {
        let tf = GridTransform {
            origin_x: 220_000.0,
            origin_y: 460_100.0,
            cell_size: 10.0,
            width: 10,
            height: 10,
        };
        let [wx, wy] = tf.pixel_to_world(2, 3);
        assert_eq!(tf.world_to_cell(wx, wy), Some((2, 3)));
        assert_eq!(tf.world_to_cell(219_999.9, 460_095.0), None);
        assert_eq!(tf.world_to_cell(220_100.0, 460_095.0), None);
        assert_eq!(tf.world_to_cell(220_005.0, 460_100.1), None);
        assert_eq!(tf.world_to_cell(220_005.0, 460_000.0), None);
        assert_eq!(tf.world_to_cell(f64::NAN, wy), None);
        assert_eq!(tf.world_to_cell(wx, f64::INFINITY), None);
        let bad_cell = GridTransform { cell_size: 0.0, ..tf };
        assert_eq!(bad_cell.world_to_cell(wx, wy), None);
        let nan_origin = GridTransform { origin_x: f64::NAN, ..tf };
        assert_eq!(nan_origin.world_to_cell(wx, wy), None);
    }
}
