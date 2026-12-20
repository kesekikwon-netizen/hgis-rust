//! Non-survey GeoPackage vector table ingestion (`MainWindow.cpp:2995-3033`).
//!
//! Opens the GeoPackage read-only through GDAL (never writes beside the user's file) and adds each
//! usable non-empty vector table as a `user:<name>` layer converted to the work CRS via PROJ.

use std::path::Path;

use strata_engine::{list_gpkg_layers, Transformer};
use strata_types::crs::CrsCode;

use crate::app_state::user_files::{user_look, Added, Refused, USER_PREFIX};
use crate::app_state::StrataAppState;
use crate::ref_vector::data::LoadSpec;

#[cfg(test)]
#[path = "user_gpkg_tests.rs"]
mod tests;

impl StrataAppState {
    pub(super) fn add_user_gpkg(&mut self, path: &Path) -> Result<Added, Refused> {
        let layers = list_gpkg_layers(path).map_err(|_| Refused::Unreadable)?;
        if layers.is_empty() {
            return Err(Refused::Unreadable);
        }
        let work_epsg = CrsCode::from(self.work_crs).epsg_number();
        let mut added = 0_usize;
        let mut total_rows = 0_u64;
        let mut zoom_box: Option<[f64; 4]> = None;
        let mut first_title = String::new();
        let mut missing_crs = false;

        for info in layers {
            let Some(epsg) = info.epsg else {
                missing_crs = true;
                continue;
            };
            // Validate CRS unconditionally: unknown CRS is an error, never identity pass-through.
            let Ok(carry) = Transformer::new(epsg, work_epsg) else {
                missing_crs = true;
                continue;
            };
            let work_box = info.extent.and_then(|b| {
                if epsg == work_epsg {
                    Some(b)
                } else {
                    carry.transform_box(b).ok()
                }
            });
            let title = self.free_layer_title(&info.name, USER_PREFIX);
            let spec = LoadSpec {
                file: path.to_path_buf(),
                table: info.name,
                work_epsg,
                look: user_look(info.kind),
                label: None,
            };
            self.show_user_vector_layer(&format!("{USER_PREFIX}{title}"), &title, spec);
            if first_title.is_empty() {
                first_title = title;
            }
            if zoom_box.is_none() && info.rows > 0 {
                zoom_box = work_box;
            }
            total_rows += info.rows;
            added += 1;
        }
        if added == 0 {
            if missing_crs {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                return Err(Refused::NotYet(format!("좌표계 정보가 없거나 지원하지 않는 GPKG 파일입니다: {name}")));
            }
            return Err(Refused::Unreadable);
        }
        if let Some(b) = zoom_box.filter(|b| self.sits_on_work_map(*b)) {
            self.home_map.set_view_extent(b);
        }
        let words = format!("레이어 {added}개 추가 · 도형 {total_rows}개 · 화면 {}", self.work_crs.auth_id());
        Ok(Added { title: first_title, words })
    }
}
